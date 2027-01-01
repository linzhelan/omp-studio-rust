//! Local, bounded staged-patch preparation for explicit model requests.
//! No working-tree reads, no Git mutations, no provider calls in this module.
use super::*;
use std::{
    io::Read,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const MAX_PATCH: usize = 32 * 1024;
const MAX_LINES: usize = 600;
const MAX_LINE: usize = 512;
const MAX_FILES: usize = 80;

#[derive(PartialEq, Eq)]
struct Staged {
    raw: Vec<u8>,
    patch: String,
    files: usize,
}

/// The preview is memory-only. Cancelling, leaving the project, or refreshing
/// discards it; do not write model inputs or suggestions into Studio history.
#[derive(Default)]
pub struct Panel {
    phase: Phase,
}
#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Preparing(uuid::Uuid),
    Ready {
        staged: Staged,
        model: String,
        runtime: String,
    },
    Sending {
        id: uuid::Uuid,
        cancel: Arc<AtomicBool>,
    },
    Suggested {
        staged: Staged,
        message: String,
        model: String,
    },
    Checking(uuid::Uuid),
    Validated(String),
}
impl Drop for Phase {
    fn drop(&mut self) {
        if let Self::Sending { cancel, .. } = self {
            cancel.store(true, Ordering::Release);
        }
    }
}
impl Panel {
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
    }
}

fn read_git(root: &Path, args: &[&str], limit: usize) -> Result<Vec<u8>> {
    let mut cmd = rpc::command("git");
    cmd.current_dir(root)
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "color.ui=false",
            "-c",
            "core.quotePath=true",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        // Do not silently read a different repository or alternate index.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_PREFIX")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = cmd.spawn().context("无法启动 Git")?;
    let output = child.stdout.take().context("Git 输出不可用")?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut data = Vec::new();
        let result = output
            .take((limit + 1) as u64)
            .read_to_end(&mut data)
            .map(|_| data);
        let _ = tx.send(result);
    });
    let start = Instant::now();
    let result = (|| {
        let mut bytes = None;
        let mut status = None;
        loop {
            ensure!(start.elapsed() < Duration::from_secs(10), "读取暂存区超时");
            if status.is_none() {
                status = child.try_wait()?;
            }
            if let Some(exit) = status {
                ensure!(exit.success(), "读取暂存区失败，请检查 Git 状态");
            }
            if bytes.is_none() {
                match rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(data) => {
                        let data = data?;
                        ensure!(data.len() <= limit, "暂存内容超过 AI 说明安全上限");
                        bytes = Some(data);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => anyhow::bail!("Git 输出未完成"),
                }
            } else {
                thread::sleep(Duration::from_millis(20));
            }
            if status.is_some() && bytes.is_some() {
                return Ok(bytes.take().unwrap());
            }
        }
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}
fn sensitive_path(path: &str) -> bool {
    let parts: Vec<_> = path.split('/').map(str::to_ascii_lowercase).collect();
    let name = parts.last().map(String::as_str).unwrap_or_default();
    // For an external transfer, stricter than local snapshots: even sample
    // environment files are excluded. Refuse aliases and unusual path bytes.
    if path.chars().any(char::is_control)
        || parts.iter().any(|p| {
            p.is_empty()
                || matches!(
                    p.as_str(),
                    "." | ".."
                        | ".git"
                        | ".ssh"
                        | ".aws"
                        | ".gnupg"
                        | ".kube"
                        | ".credentials"
                        | ".secrets"
                        | ".tokens"
                        | ".omp"
                        | ".config"
                        | ".docker"
                        | ".azure"
                        | ".gcloud"
                        | "secrets"
                        | "credentials"
                )
                || p.contains(['\\', ':'])
                || p.ends_with(['.', ' '])
        })
    {
        return true;
    }
    name == ".env"
        || name.starts_with(".env.")
        || name.ends_with(".env")
        || name == ".envrc"
        || matches!(
            name,
            ".npmrc"
                | ".pypirc"
                | ".netrc"
                | ".git-credentials"
                | ".auth"
                | ".credentials"
                | ".token"
                | "auth"
                | "credentials"
                | "secrets"
                | "token"
                | "tokens"
                | "id_rsa"
                | "id_ed25519"
                | "id_dsa"
                | "id_ecdsa"
                | "kubeconfig"
                | ".bash_history"
                | ".zsh_history"
                | ".python_history"
        )
        || name.rsplit_once('.').is_some_and(|(stem, ext)| {
            matches!(
                ext,
                "pem" | "key" | "pfx" | "p12" | "jks" | "keystore" | "kdbx"
            ) || (matches!(
                ext,
                "json" | "yaml" | "yml" | "toml" | "ini" | "conf" | "txt" | "xml"
            ) && ([
                "credential",
                "secret",
                "auth",
                "token",
                "password",
                "kubeconfig",
                "service-account",
                "serviceaccount",
                "private-key",
                "apikey",
                "api_key",
            ]
            .iter()
            .any(|w| stem.contains(w))))
        })
}
fn validate_raw(raw: &[u8]) -> Result<usize> {
    // --no-renames gives one raw metadata record and exactly one literal path
    // per entry; never pass a path parsed from potentially ambiguous output.
    ensure!(!raw.is_empty(), "请先暂存需要生成说明的改动");
    ensure!(raw.ends_with(&[0]), "Git 暂存记录不完整");
    let fields: Vec<&[u8]> = raw[..raw.len() - 1].split(|b| *b == 0).collect();
    ensure!(
        fields.len() % 2 == 0 && fields.len() / 2 <= MAX_FILES,
        "暂存文件数量超过上限或记录不完整"
    );
    for pair in fields.chunks_exact(2) {
        let header = std::str::from_utf8(pair[0]).context("暂存记录格式不支持")?;
        let fields: Vec<_> = header
            .strip_prefix(':')
            .context("暂存记录格式不支持")?
            .split_whitespace()
            .collect();
        ensure!(
            fields.len() == 5 && matches!(fields[4], "A" | "M" | "D"),
            "暂存区含冲突或特殊类型，请先处理"
        );
        for mode in &fields[..2] {
            ensure!(
                matches!(*mode, "000000" | "100644" | "100755"),
                "暂存区含符号链接、子模块或特殊对象；不会发送"
            );
        }
        ensure!(
            fields[2..4]
                .iter()
                .all(|oid| matches!(oid.len(), 40 | 64)
                    && oid.bytes().all(|b| b.is_ascii_hexdigit())),
            "Git 对象 ID 无效"
        );
        let path = std::str::from_utf8(pair[1]).context("暂存区含非 UTF-8 路径；不会发送")?;
        ensure!(
            !sensitive_path(path),
            "暂存区含疑似凭据、私钥或敏感路径；请先撤出这些文件（不会发送任何内容）"
        );
    }
    Ok(fields.len() / 2)
}
fn validate_patch(patch: &str) -> Result<()> {
    ensure!(!patch.is_empty(), "暂存区没有可用差异");
    ensure!(
        patch.len() <= MAX_PATCH
            && patch.lines().count() <= MAX_LINES
            && patch.lines().all(|l| l.chars().count() <= MAX_LINE),
        "暂存差异过大；请按小批暂存后重试"
    );
    ensure!(
        !patch
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
        "差异含二进制或控制字符；不会发送"
    );
    ensure!(
        !patch
            .lines()
            .any(|l| l.starts_with("Binary files ") || l == "GIT binary patch"),
        "暂存区含二进制文件；不会发送"
    );
    // Defense in depth, not a secret scanner or confidentiality guarantee.
    // Inspect deletions too: sending the old value would still leak a secret.
    let patterns = regex::RegexSet::new([
        r"(?i)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----",
        r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b",
        r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9_-]{20,}|xox[baprs]-[A-Za-z0-9-]{12,}|AIza[A-Za-z0-9_-]{30,})\b",
        r"(?i)\b(?:authorization|proxy-authorization)[\s\x22\x27]*[:=][\s\x22\x27]*(?:bearer|basic)\s+[a-z0-9+/_.=-]{6,}",
        r"(?i)\b(?:api[_-]?key|client[_-]?secret|access[_-]?token|refresh[_-]?token|password|passwd|private[_-]?key|secret[_-]?key|token)[\s\x22\x27]*[:=][\s\x22\x27]*[^\s\x22\x27,;)}]{8,}",
        r"(?i)\b(?:https?|postgres(?:ql)?|mysql|mongodb(?:\+srv)?|redis)://[^/\s:@]+:[^/\s@]+@",
        r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b",
    ])?;
    ensure!(
        !patterns.is_match(patch),
        "差异含疑似凭据内容（含删除行）；不会发送，请手动填写说明"
    );
    Ok(())
}

/// Raw object identities and literal paths are emitted by the SAME invocation
/// as its patch. The external request later re-reads and checks the exact
/// reviewed bytes, rather than sending live index contents.
fn prepare(root: &Path) -> Result<Staged> {
    let prefix = read_git(root, &["rev-parse", "--show-prefix"], 4096)?;
    ensure!(
        prefix == b"\n" || prefix == b"\r\n",
        "请打开 Git 仓库根目录"
    );
    let bytes = read_git(
        root,
        &[
            "diff",
            "--cached",
            "--raw",
            "-z",
            "--patch",
            "--no-abbrev",
            "--no-renames",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-relative",
            "--ignore-submodules=none",
            "--ita-invisible-in-index",
            "--unified=0",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--",
        ],
        MAX_PATCH * 2,
    )?;
    ensure!(!bytes.is_empty(), "请先暂存需要生成说明的改动");
    // Git emits NUL-delimited header/path pairs, NUL separator, then patch.
    let sep = bytes
        .windows(2)
        .position(|w| w == [0, 0])
        .context("Git 暂存记录格式不支持")?;
    ensure!(sep < MAX_PATCH, "暂存文件元数据超过安全上限");
    let raw = bytes[..=sep].to_vec();
    let files = validate_raw(&raw)?;
    let patch = std::str::from_utf8(&bytes[sep + 2..])
        .context("暂存区含非 UTF-8 差异；不会发送")?
        .to_owned();
    validate_patch(&patch)?;
    Ok(Staged { raw, patch, files })
}
fn verify(root: &Path, expected: &Staged) -> Result<()> {
    ensure!(&prepare(root)? == expected, "暂存区已变化，需重新预览");
    Ok(())
}

impl Studio {
    fn git_ai_model(&self) -> String {
        self.session
            .and_then(|i| self.store.sessions.get(i))
            .filter(|s| !s.deleted && s.project == self.project && !s.model.trim().is_empty())
            .map(|s| s.model.trim().to_owned())
            .unwrap_or_else(|| self.store.model.trim().to_owned())
    }
    pub fn start_git_ai_preview(&mut self) -> Result<()> {
        ensure!(
            !self.git_busy && !self.project_io_busy(&self.project),
            "请等待项目操作完成"
        );
        let model = self.git_ai_model();
        settings::probe::validate_selector(&model)?;
        let runtime = self.store.runtime.clone();
        let root = self.project.clone();
        let id = uuid::Uuid::new_v4();
        self.git_ai.phase = Phase::Preparing(id);
        self.job(
            move || {
                let result = std::panic::catch_unwind(|| prepare(&root))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("暂存区预览异常终止")));
                Ok((root, model, runtime, id, result))
            },
            |s, (root, model, runtime, id, result)| {
                if s.project != root
                    || !matches!(s.git_ai.phase, Phase::Preparing(token) if token == id)
                {
                    return;
                }
                s.git_ai.phase = Phase::Idle;
                match result {
                    Ok(staged) => {
                        s.git_ai.phase = Phase::Ready {
                            staged,
                            model,
                            runtime,
                        }
                    }
                    Err(e) => s.report(Err(e)),
                }
            },
        );
        Ok(())
    }
    fn send_git_ai(&mut self) -> Result<()> {
        ensure!(
            !self.git_busy && !self.project_io_busy(&self.project),
            "请等待项目操作完成"
        );
        let phase = std::mem::take(&mut self.git_ai.phase);
        // Phase implements Drop for the active request; borrow and take instead
        // of moving individual fields out of an enum with Drop.
        let Phase::Ready {
            staged,
            model,
            runtime,
        } = &phase
        else {
            anyhow::bail!("请先预览暂存差异");
        };
        ensure!(
            self.git_ai_model() == *model && self.store.runtime == *runtime,
            "模型或运行时已改变，请重新预览"
        );
        let staged = Staged {
            raw: staged.raw.clone(),
            patch: staged.patch.clone(),
            files: staged.files,
        };
        let model = model.clone();
        let runtime = runtime.clone();
        let root = self.project.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let id = uuid::Uuid::new_v4();
        self.git_ai.phase = Phase::Sending {
            id,
            cancel: cancel.clone(),
        };
        self.job(
            move || {
                let result = std::panic::catch_unwind(|| {
                    verify(&root, &staged)?;
                    settings::probe::suggest_commit(&runtime, &model, &staged.patch, &cancel)
                })
                .unwrap_or_else(|_| Err(anyhow::anyhow!("AI 说明请求异常终止")));
                Ok((root, id, model, runtime, staged, result))
            },
            |s, (root, id, model, runtime, staged, result)| {
                if s.project != root
                    || !matches!(&s.git_ai.phase, Phase::Sending{id: token,..} if *token == id)
                {
                    return;
                }
                s.git_ai.phase = Phase::Idle;
                if s.store.runtime != runtime || s.git_ai_model() != model {
                    return;
                }
                match result {
                    Ok(message) => {
                        s.git_ai.phase = Phase::Suggested {
                            staged,
                            message,
                            model,
                        }
                    }
                    Err(e) => s.report(Err(e)),
                }
            },
        );
        Ok(())
    }
    fn check_git_ai_suggestion(&mut self) -> Result<()> {
        ensure!(
            !self.git_busy && !self.project_io_busy(&self.project),
            "请等待项目操作完成"
        );
        let phase = std::mem::take(&mut self.git_ai.phase);
        let Phase::Suggested {
            staged, message, ..
        } = &phase
        else {
            anyhow::bail!("暂无建议");
        };
        let staged = Staged {
            raw: staged.raw.clone(),
            patch: staged.patch.clone(),
            files: staged.files,
        };
        let message = message.clone();
        let root = self.project.clone();
        let id = uuid::Uuid::new_v4();
        self.git_ai.phase = Phase::Checking(id);
        self.job(
            move || {
                let result = std::panic::catch_unwind(|| verify(&root, &staged))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("校验暂存区异常终止")));
                Ok((root, id, message, result))
            },
            |s, (root, id, message, result)| {
                if s.project != root
                    || !matches!(s.git_ai.phase, Phase::Checking(token) if token == id)
                {
                    return;
                }
                s.git_ai.phase = Phase::Idle;
                match result {
                    Ok(()) => s.git_ai.phase = Phase::Validated(message),
                    Err(e) => s.report(Err(e)),
                }
            },
        );
        Ok(())
    }
    pub fn git_ai_active(&self) -> bool {
        !matches!(self.git_ai.phase, Phase::Idle)
    }
    pub fn git_ai_view(&self, cx: &C) -> Div {
        let base = col().flex_1().min_h_0().gap_2().child(
            row()
                .flex_wrap()
                .child(title("AI 提交说明"))
                .child(spacer())
                .child(btn(cx, "关闭", I::Close, |s, _, _| {
                    s.git_ai.reset();
                    s.info("AI 面板已关闭。已发送的请求可能仍计费。");
                    Ok(())
                })),
        );
        match &self.git_ai.phase {
            Phase::Idle => base,
            Phase::Preparing(_) => base.child(hint("正在读取本地暂存差异，尚未联网…")),
            Phase::Ready { staged, model, .. } => base
                .child(hint(format!("仅发送以下 {} 个已暂存文件、{} 字节的差异；目标模型：{model}", staged.files, staged.patch.len())))
                .child(hint("删除行也会发送。已拒绝已知敏感路径、疑似凭据、二进制和超限差异，但无法保证识别所有秘密；请逐行检查。不会发送未暂存/未跟踪文件，不使用工具，不提交或推送。模型服务及用户配置的 OMP 可能记录请求或计费。"))
                .child(scroll_list("git-ai-exact-preview").gap_1().children(staged.patch.lines().map(|line| mono(line).px_1().whitespace_normal())))
                .child(primary_btn(cx, "确认将以上差异发送到模型", I::Check, |s,_,_| s.send_git_ai())),
            Phase::Sending { .. } => base.child(hint("正在通过独立、无工具 OMP 请求生成建议…")),
            Phase::Suggested { message, model, .. } => base
                .child(hint(format!("模型 {model} 的建议；请审核。不会提交或推送。")))
                .child(scroll_list("git-ai-suggestion").child(text(message).whitespace_normal()))
                .child(btn(cx, "核对目前暂存区", I::Check, |s,_,_| s.check_git_ai_suggestion())),
            Phase::Checking(_) => base.child(hint("正在核对暂存区与原始预览…")),
            Phase::Validated(message) => base
                .child(hint("暂存区已核对。使用建议只填入提交说明，仍需手动确认提交。"))
                .child(scroll_list("git-ai-validated").child(text(message).whitespace_normal()))
                .child(primary_btn(cx, "填入提交说明（替换当前文字）", I::Check, |s,w,cx| {
                    let Phase::Validated(value) = &s.git_ai.phase else { anyhow::bail!("建议已失效"); };
                    s.set("commit", value.clone(), w, cx);
                    s.git_ai.reset();
                    s.info("已填入 AI 建议；请审核并自行提交");
                    Ok(())
                })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_PATCH, prepare, sensitive_path, validate_patch, validate_raw, verify};
    use crate::{rpc, settings};
    use std::{path::Path, process::Stdio, sync::atomic::AtomicBool};
    fn git(root: &Path, args: &[&str]) {
        let status = rpc::command("git")
            .current_dir(root)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    }
    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]);
        git(
            dir.path(),
            &["config", "user.email", "fixture@example.invalid"],
        );
        git(dir.path(), &["config", "user.name", "fixture"]);
        dir
    }
    #[test]
    fn staged_only_and_stale_checks() {
        let dir = repo();
        let p = dir.path();
        std::fs::write(p.join("code.txt"), "first\n").unwrap();
        git(p, &["add", "--", "code.txt"]);
        let staged = prepare(p).unwrap();
        assert!(staged.patch.contains("+first"));
        std::fs::write(p.join("code.txt"), "unstaged secret\n").unwrap();
        std::fs::write(p.join(".env"), "untracked secret\n").unwrap();
        assert!(verify(p, &staged).is_ok());
        assert!(!staged.patch.contains("secret"));
        git(p, &["add", "--", "code.txt"]);
        assert!(verify(p, &staged).is_err());
        git(p, &["add", "--", ".env"]);
        assert!(prepare(p).is_err());
    }
    #[test]
    fn sensitive_deletion_and_binary_are_rejected() {
        let dir = repo();
        let p = dir.path();
        std::fs::write(
            p.join("config.txt"),
            "api_key = \"sensitive-example-key\"\n",
        )
        .unwrap();
        git(p, &["add", "--", "config.txt"]);
        git(p, &["commit", "-qm", "fixture"]);
        std::fs::write(p.join("config.txt"), "safe\n").unwrap();
        git(p, &["add", "--", "config.txt"]);
        assert!(prepare(p).is_err());
        assert!(validate_patch("Binary files a/a and b/a differ\n").is_err());
        assert!(validate_patch(&"x".repeat(MAX_PATCH + 1)).is_err());
    }
    #[test]
    fn aliases_and_credential_paths_are_rejected() {
        for path in [
            ".env.sample",
            "src/.SSH/id_rsa",
            "keys/cert.pem",
            "service-account.json",
            "dir/a:stream",
            "dir/.env ",
            "auth_tokens.json",
        ] {
            assert!(sensitive_path(path), "{path}");
        }
        assert!(!sensitive_path("src/auth.rs"));
        assert!(!sensitive_path("notes/docs.md"));
        assert!(validate_raw(b":000000 120000 0000000000000000000000000000000000000000 1111111111111111111111111111111111111111 A\0link\0").is_err());
    }
    /// Run manually only with a disposable official OMP profile pointing to the
    /// repo's localhost RPC fixture; never use a production runtime profile.
    #[test]
    #[ignore = "requires verified OMP + disposable localhost fixture"]
    fn official_omp_commit_loopback() {
        let runtime = std::env::var("OMP_STUDIO_LOCAL_TEST_RUNTIME").unwrap();
        assert!(std::env::var_os("PI_CODING_AGENT_DIR").is_some());
        let dir = repo();
        let p = dir.path();
        std::fs::write(p.join("fixture.txt"), "change only staged content\n").unwrap();
        git(p, &["add", "--", "fixture.txt"]);
        let staged = prepare(p).unwrap();
        std::fs::write(p.join("fixture.txt"), "UNSTAGED_DO_NOT_SEND_OMP_FIXTURE").unwrap();
        std::fs::write(p.join(".env"), "UNTRACKED_DO_NOT_SEND_OMP_FIXTURE").unwrap();
        let answer = settings::probe::suggest_commit(
            &runtime,
            "studio/test",
            &staged.patch,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(answer, "Studio connected.");
        verify(p, &staged).unwrap();
    }
}
