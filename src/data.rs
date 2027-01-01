use anyhow::{Result, ensure};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Store {
    pub checkpoints: bool,
    pub projects: Vec<PathBuf>,
    pub sessions: Vec<Session>,
    pub runtime: String,
    pub model: String,
    pub thinking: String,
    pub readonly: bool,
    pub hosts: Vec<String>,
    pub bookmarks: Vec<String>,
}

#[derive(Default, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct Session {
    pub id: String,
    pub project: PathBuf,
    pub title: String,
    pub created: String,
    pub messages: Vec<Message>,
    pub draft: String,
    pub archived: bool,
    pub readonly: bool,
    pub model: String,
    pub thinking: String,
    pub tokens: u64,
    pub cost: f64,
    pub scheduled: Option<(i64, String)>,
}
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(default)]
pub struct Message {
    pub snapshot: Option<String>,
    pub role: String,
    pub text: String,
    pub time: String,
    pub tokens: u64,
}

pub fn now() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}
pub fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into()
}
impl Session {
    pub fn add(&mut self, role: &str, text: impl Into<String>) {
        let mut text = text.into();
        if text.len() > 200000 {
            text.truncate(text.floor_char_boundary(200000));
            text.push_str("\n… 已截短");
        }
        self.messages.push(Message {
            snapshot: None,
            role: role.into(),
            text,
            time: now(),
            tokens: 0,
        });
    }
    pub fn export(&self) -> String {
        self.messages
            .iter()
            .map(|m| format!("### {} · {}\n\n{}\n\n", m.role, m.time, m.text))
            .collect()
    }
}
pub fn home() -> PathBuf {
    std::env::var_os("OMP_STUDIO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_local_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("omp-studio-rust")
        })
}
pub fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    file.write_all(data)?;
    if let Ok(meta) = path.metadata() {
        file.as_file().set_permissions(meta.permissions())?;
    }
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
impl Store {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("studio.json");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        atomic(&dir.join("studio.json"), &serde_json::to_vec(self)?)
    }
    pub fn visit(&mut self, p: PathBuf) {
        self.projects.retain(|old| *old != p);
        self.projects.insert(0, p);
    }
    pub fn create(&mut self, path: &Path) -> usize {
        self.sessions.push(Session {
            id: Uuid::new_v4().to_string(),
            project: path.to_owned(),
            title: "新对话".into(),
            created: now(),
            readonly: self.readonly,
            model: self.model.clone(),
            thinking: self.thinking.clone(),
            ..Default::default()
        });
        self.sessions.len() - 1
    }
}

pub struct Document {
    pub path: PathBuf,
    pub original: String,
}
impl Document {
    pub fn open(root: &Path, path: &Path) -> Result<Self> {
        let path = root.join(path).canonicalize()?;
        ensure!(
            path.starts_with(root.canonicalize()?) && path.is_file(),
            "只能打开项目内的文件"
        );
        ensure!(path.metadata()?.len() <= 2_000_000, "文件超过 2 MB");
        let original = fs::read_to_string(&path)?;
        ensure!(!original.contains('\0'), "无法编辑二进制文件");
        Ok(Self { path, original })
    }
    pub fn save(&mut self, text: String, backup: &Path) -> Result<()> {
        ensure!(
            self.path.canonicalize()? == self.path
                && fs::read_to_string(&self.path)? == self.original,
            "文件已被其他程序修改，请先重新打开"
        );
        fs::create_dir_all(backup)?;
        atomic(
            &backup.join(Uuid::new_v4().to_string()),
            &serde_json::to_vec(&(&self.path, &self.original))?,
        )?;
        atomic(&self.path, text.as_bytes())?;
        self.original = text;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::default();
        let p = dir.path();
        s.visit(p.into());
        s.visit(p.into());
        let i = s.create(p);
        s.sessions[i].add("你", "你好");
        s.save(p).unwrap();
        let s = Store::load(p).unwrap();
        assert_eq!(s.projects.len(), 1);
        assert_eq!(s.sessions[0].messages[0].text, "你好");
    }
    #[test]
    fn conflicts() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("file");
        fs::write(&p, "one").unwrap();
        let mut doc = Document::open(d.path(), &p).unwrap();
        doc.save("two".into(), &d.path().join("backup")).unwrap();
        fs::write(&p, "three").unwrap();
        assert!(doc.save("four".into(), d.path()).is_err());
        assert_eq!(fs::read_to_string(p).unwrap(), "three");
    }
}
