use crate::rpc::command;
use anyhow::{Result, ensure};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, sync_channel},
    thread,
};

pub fn files(root: &Path, query: &str) -> Vec<PathBuf> {
    let q = query.to_lowercase();
    let mut list: Vec<_> = ignore::WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .filter_entry(|e| {
            e.depth() == 0
                || !matches!(
                    e.file_name().to_str(),
                    Some(".git" | "target" | "node_modules" | ".venv")
                )
        })
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .filter_map(|e| e.path().strip_prefix(root).ok().map(Path::to_owned))
        .filter(|p| p.to_string_lossy().to_lowercase().contains(&q))
        .take(500)
        .collect();
    list.sort();
    list
}
pub fn search(root: &Path, q: &str) -> Vec<(PathBuf, usize, String)> {
    let mut hits = vec![];
    if q.is_empty() {
        return hits;
    }
    let query = q.to_lowercase();
    for path in files(root, "") {
        let full = root.join(&path);
        if !full.metadata().is_ok_and(|m| m.len() < 1_000_000) {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(full) {
            for (n, l) in text.lines().enumerate() {
                if l.to_lowercase().contains(&query) {
                    hits.push((path.clone(), n + 1, l.trim().chars().take(120).collect()));
                    if hits.len() == 150 {
                        return hits;
                    }
                }
            }
        }
    }
    hits
}
pub fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = command("git")
        .current_dir(root)
        .args(["--no-pager", "--literal-pathspecs", "-c", "color.ui=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
#[derive(Default)]
pub struct Repo {
    pub branch: String,
    pub changes: Vec<(String, String)>,
    pub log: String,
    pub trees: String,
}
impl Repo {
    pub fn read(root: &Path) -> Result<Self> {
        ensure!(
            git(root, &["rev-parse", "--show-prefix"])?
                .trim()
                .is_empty(),
            "请打开 Git 仓库根目录以查看变更"
        );
        let raw = git(
            root,
            &[
                "status",
                "-z",
                "-b",
                "--no-renames",
                "--untracked-files=all",
            ],
        )?;
        let mut lines = raw.split('\0');
        let branch = lines
            .next()
            .unwrap_or("")
            .trim_start_matches("## ")
            .to_owned();
        let changes = lines
            .filter_map(|line| Some((line.get(..2)?.into(), line.get(3..)?.into())))
            .collect();
        let log = git(
            root,
            &[
                "log",
                "-30",
                "--format=%h   %ad    %s  ·  %an",
                "--date=short",
            ],
        )
        .unwrap_or_default();
        let trees = git(root, &["worktree", "list"]).unwrap_or_default();
        Ok(Self {
            branch,
            changes,
            log,
            trees,
        })
    }
}
pub fn diff(root: &Path, file: &str, status: &str) -> Result<String> {
    if status == "??" {
        return Ok(crate::data::Document::open(root, Path::new(file))?.original);
    }
    let mut body = String::new();
    for (i, title) in ["已暂存", "工作区"].iter().enumerate() {
        let mut args = vec!["diff", "--no-ext-diff", "--no-textconv"];
        if i == 0 {
            args.push("--cached");
        }
        args.extend(["--", file]);
        let patch = git(root, &args)?;
        if !patch.is_empty() {
            body.push_str(&format!("── {title} ──\n{patch}\n"));
        }
    }
    Ok(body)
}

pub struct Terminal {
    pub project: PathBuf,
    pub label: String,
    _master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    writer: Box<dyn Write + Send>,
    rx: Receiver<Vec<u8>>,
    parser: vt100::Parser,
    pub closed: bool,
}
impl Terminal {
    pub fn start(project: &Path, host: &str) -> Result<Self> {
        let mut c = if host == "WSL" {
            CommandBuilder::new("wsl.exe")
        } else if !host.is_empty() {
            ensure!(
                !host.starts_with('-') && !host.contains(char::is_whitespace),
                "请填写 SSH 主机名，例如 me@example.org"
            );
            let mut c = CommandBuilder::new("ssh");
            c.arg(host);
            c
        } else if cfg!(windows) {
            CommandBuilder::new("powershell.exe")
        } else {
            CommandBuilder::new(std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into()))
        };
        c.cwd(project);
        Self::spawn(project, host, c)
    }
    pub fn omp(project: &Path, runtime: &str, label: &str, args: &[&str]) -> Result<Self> {
        let mut c = CommandBuilder::new(crate::rpc::binary(runtime));
        c.args(args);
        c.cwd(if project.is_dir() && args != ["login"] {
            project.to_owned()
        } else {
            dirs::home_dir().unwrap_or_else(std::env::temp_dir)
        });
        Self::spawn(project, label, c)
    }
    fn spawn(project: &Path, host: &str, mut c: CommandBuilder) -> Result<Self> {
        let pair = native_pty_system().openpty(PtySize {
            rows: 28,
            cols: 90,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        c.env("TERM", "xterm-256color");
        let child = pair.slave.spawn_command(c)?;
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let (tx, rx) = sync_channel(100);
        thread::spawn(move || {
            let mut buf = [0; 8192];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            project: project.into(),
            label: if host.is_empty() {
                "本地".into()
            } else {
                host.into()
            },
            _master: pair.master,
            child,
            writer,
            rx,
            parser: vt100::Parser::new(28, 90, 3000),
            closed: false,
        })
    }
    pub fn poll(&mut self) -> bool {
        let mut dirty = false;
        for bytes in self.rx.try_iter().take(50) {
            self.parser.process(&bytes);
            dirty = true;
        }
        if !self.closed && matches!(self.child.try_wait(), Ok(Some(_))) {
            self.closed = true;
            dirty = true;
        }
        dirty
    }
    pub fn input(&mut self, text: &str) -> Result<()> {
        self.parser.screen_mut().set_scrollback(0);
        self.writer.write_all(text.as_bytes())?;
        self.writer.flush()?;
        Ok(())
    }
    pub fn scroll(&mut self, delta: isize) {
        let n = self
            .parser
            .screen()
            .scrollback()
            .saturating_add_signed(delta);
        self.parser.screen_mut().set_scrollback(n);
    }
    pub fn contents(&self) -> String {
        let screen = self.parser.screen();
        let (r, c) = screen.cursor_position();
        screen
            .rows(0, 90)
            .enumerate()
            .map(|(i, mut line)| {
                if i == r as usize
                    && !screen.hide_cursor()
                    && screen.scrollback() == 0
                    && c as usize >= line.chars().count()
                {
                    line.push('▎');
                }
                line
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn git_review() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        git(p, &["init"]).unwrap();
        std::fs::write(p.join("a b"), "hello").unwrap();
        assert_eq!(Repo::read(p).unwrap().changes[0].1, "a b");
        git(p, &["add", "--", "a b"]).unwrap();
        assert!(diff(p, "a b", "A ").unwrap().contains("+hello"));
    }
    #[test]
    fn lookup() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        std::fs::write(p.join("b.rs"), "hello\nWorld").unwrap();
        assert_eq!(search(p, "world")[0].1, 2);
    }
}
