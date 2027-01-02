//! Receipts and staged updates for Studio-owned GitHub skills. No auto downloads.
//! A receipt is local provenance, not a signature or proof that upstream content is safe.
use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const RECEIPT_VERSION: u32 = 1;
const MAX_RECEIPT: u64 = 64 * 1024;
const HISTORY_DEPTH: &str = "256";
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillProvenance {
    version: u32,
    identity: String,
    name: String,
    pub source: String,
    pub commit: String,
    pub directory: String,
    digest: String,
    pub files: usize,
    pub bytes: u64,
    pub executable_files: usize,
    pub backup: Option<String>,
    pub previously_enabled: Option<bool>,
}
#[derive(Default, Clone, Debug)]
pub struct Stats {
    pub files: usize,
    pub bytes: u64,
    pub executable_files: usize,
}
pub struct Checkout {
    pub path: PathBuf,
    source: String,
    commit: String,
    stats: Stats,
}
pub struct PreparedSkillUpdate {
    // Temporary directory is held until explicit apply/cancel, including across UI frames.
    _temp: tempfile::TempDir,
    staging: PathBuf,
    old_row: SkillRow,
    old_receipt: SkillProvenance,
    new_receipt: SkillProvenance,
    restore_from: Option<PathBuf>,
    pub preview: String,
    pub manifest: Vec<String>,
}
impl PreparedSkillUpdate {
    pub fn source(&self) -> &str {
        &self.new_receipt.source
    }
    pub fn old_commit(&self) -> &str {
        &self.old_receipt.commit
    }
    pub fn new_commit(&self) -> &str {
        &self.new_receipt.commit
    }
    pub fn original(&self) -> &Path {
        self.old_row.file.parent().unwrap_or(&self.old_row.file)
    }
    pub fn staged_dir(&self) -> &Path {
        &self.staging
    }
    pub fn stats(&self) -> (usize, u64, usize) {
        (
            self.new_receipt.files,
            self.new_receipt.bytes,
            self.new_receipt.executable_files,
        )
    }
    pub fn was_enabled(&self) -> bool {
        self.old_row.enabled
    }
    pub fn is_restore(&self) -> bool {
        self.restore_from.is_some()
    }
    pub fn restore_from(&self) -> Option<&Path> {
        self.restore_from.as_deref()
    }
    pub fn restored_was_enabled(&self) -> Option<bool> {
        if self.is_restore() {
            self.new_receipt.previously_enabled
        } else {
            None
        }
    }
    pub fn changed(&self) -> bool {
        self.old_receipt.commit != self.new_receipt.commit
    }
}
pub fn excluded(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(
        n.as_str(),
        ".git"
            | "node_modules"
            | ".env"
            | ".ssh"
            | ".npmrc"
            | "credentials.json"
            | ".studio-skill-provenance"
            | ".studio-skill-backups"
            | ".studio-receipt.json"
    ) || n.starts_with(".env.")
}
pub fn safe_component(name: &str) -> bool {
    if name.is_empty()
        || matches!(name, "." | "..")
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}
pub fn safe_metadata(path: &Path, directory: bool) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(path).context("技能文件或目录不存在")?;
    ensure!(
        !m.file_type().is_symlink() && if directory { m.is_dir() } else { m.is_file() },
        "技能含符号链接或特殊文件，已拒绝"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "技能包含 Windows 重解析点，已拒绝"
        );
    }
    Ok(m)
}
pub fn private_permissions(path: &Path, directory: bool) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            path,
            fs::Permissions::from_mode(if directory { 0o700 } else { 0o600 }),
        )?;
    }
    #[cfg(not(unix))]
    {
        let _ = (path, directory);
    }
    Ok(())
}
fn hash_text(input: &str) -> String {
    format!("{:x}", Sha256::digest(input.as_bytes()))
}
fn identity(agent: &Path, project: &Path, scope: Scope, name: &str) -> Result<String> {
    name_ok(name)?;
    safe_metadata(agent, true)?;
    if scope == Scope::User {
        Ok(format!("global\0{name}"))
    } else {
        let p = project.canonicalize().context("项目目录无效")?;
        Ok(format!(
            "project\0{}\0{name}",
            p.to_str().context("项目路径无法可靠记录")?
        ))
    }
}
fn receipt_path(
    agent: &Path,
    project: &Path,
    scope: Scope,
    name: &str,
    create: bool,
) -> Result<PathBuf> {
    let id = identity(agent, project, scope, name)?;
    let dir = agent.join(".studio-skill-provenance");
    if create {
        plain_dir(&dir, true)?;
        private_permissions(&dir, true)?;
    }
    if dir.try_exists()? {
        safe_metadata(&dir, true)?;
    }
    Ok(dir.join(format!("{}.json", hash_text(&id))))
}
fn valid_hash(v: &str, len: usize) -> bool {
    v.len() == len && v.bytes().all(|b| b.is_ascii_hexdigit())
}
fn canonical_github(value: &str) -> Result<String> {
    ensure!(github_repo(value), "仅支持 GitHub 仓库根目录的 HTTPS 地址");
    let part = value
        .strip_prefix("https://github.com/")
        .unwrap_or_default()
        .trim_end_matches('/');
    let part = part.strip_suffix(".git").unwrap_or(part);
    Ok(format!(
        "https://github.com/{}.git",
        part.to_ascii_lowercase()
    ))
}
pub fn load_receipt(
    agent: &Path,
    project: &Path,
    scope: Scope,
    name: &str,
) -> Result<Option<SkillProvenance>> {
    let path = receipt_path(agent, project, scope, name, false)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    Ok(Some(read_valid_receipt(
        &path, agent, project, scope, name,
    )?))
}
fn read_valid_receipt(
    path: &Path,
    agent: &Path,
    project: &Path,
    scope: Scope,
    name: &str,
) -> Result<SkillProvenance> {
    safe_metadata(path, false)?;
    let raw = bytes(path, MAX_RECEIPT)?.context("来源记录不存在")?;
    let receipt: SkillProvenance =
        serde_json::from_slice(&raw).map_err(|_| anyhow::anyhow!("来源记录格式错误"))?;
    ensure!(
        receipt.version == RECEIPT_VERSION
            && receipt.identity == identity(agent, project, scope, name)?
            && receipt.name == name
            && receipt.directory == "."
            && canonical_github(&receipt.source)? == receipt.source
            && (valid_hash(&receipt.commit, 40) || valid_hash(&receipt.commit, 64))
            && valid_hash(&receipt.digest, 64),
        "来源记录无效"
    );
    Ok(receipt)
}

fn write_receipt(path: &Path, receipt: &SkillProvenance) -> Result<()> {
    if path.try_exists()? {
        safe_metadata(path, false)?;
    }
    let mut data = serde_json::to_vec_pretty(receipt)?;
    data.push(b'\n');
    ensure!(data.len() as u64 <= MAX_RECEIPT, "来源记录过大");
    data::atomic(path, &data)?;
    private_permissions(path, false)?;
    Ok(())
}
pub fn commit_initial_receipt(
    agent: &Path,
    project: &Path,
    scope: Scope,
    name: &str,
    receipt: Option<SkillProvenance>,
) -> Result<()> {
    if receipt.is_none() && !agent.try_exists()? {
        return Ok(());
    }
    let path = receipt_path(agent, project, scope, name, receipt.is_some())?;
    if let Some(r) = receipt {
        write_receipt(&path, &r)
    } else {
        if path.try_exists()? {
            safe_metadata(&path, false)?;
            fs::remove_file(path)?;
        }
        Ok(())
    }
}
fn secure_git(cwd: &Path) -> Command {
    let mut c = rpc::command("git");
    c.current_dir(cwd).args([
        "-c",
        "core.hooksPath=.git/studio-no-hooks",
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "-c",
        "http.followRedirects=false",
        "-c",
        "filter.lfs.smudge=",
        "-c",
        "filter.lfs.process=",
        "-c",
        "filter.lfs.required=false",
        "-c",
        "submodule.recurse=false",
        "-c",
        "core.autocrlf=false",
    ]);
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_TEMPLATE_DIR",
        "GIT_ASKPASS",
        "SSH_ASKPASS",
        "GIT_SSH",
        "GIT_SSH_COMMAND",
        "GIT_PROXY_COMMAND",
        "GIT_EXEC_PATH",
        "GIT_TRACE",
        "GIT_TRACE_PACKET",
        "GIT_CURL_VERBOSE",
        "GIT_NAMESPACE",
        "GIT_COMMON_DIR",
    ] {
        c.env_remove(key);
    }
    c.env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1");
    c
}
fn tree_stats(tree: &str) -> Result<Stats> {
    let mut stats = Stats::default();
    let mut root_skill = false;
    let mut paths = BTreeMap::<String, String>::new();
    let mut files = BTreeSet::<String>::new();
    for record in tree.split('\0').filter(|s| !s.is_empty()) {
        let (meta, path) = record.split_once('\t').context("Git tree 记录无效")?;
        let fields: Vec<_> = meta.split_whitespace().collect();
        ensure!(
            fields.len() == 4 && fields[1] == "blob" && matches!(fields[0], "100644" | "100755"),
            "仓库包含符号链接、子模块或非普通文件"
        );
        ensure!(!path.is_empty() && path.len() <= 1024, "仓库路径过长或无效");
        let mut prefix = String::new();
        for part in path.split('/') {
            ensure!(
                safe_component(part) && !part.eq_ignore_ascii_case(".git"),
                "仓库包含不安全路径"
            );
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            let folded = prefix.to_lowercase();
            if let Some(existing) = paths.insert(folded, prefix.clone()) {
                ensure!(existing == prefix, "仓库存在大小写路径冲突");
            }
        }
        ensure!(files.insert(path.to_lowercase()), "仓库包含重复路径");
        let size = fields[3].parse::<u64>().context("Git 文件大小无效")?;
        stats.files += 1;
        stats.bytes = stats.bytes.checked_add(size).context("文件大小溢出")?;
        if fields[0] == "100755" {
            stats.executable_files += 1;
        }
        ensure!(
            stats.files <= MAX_SKILL_FILES && stats.bytes <= MAX_SKILL_BYTES,
            "仓库文件数或大小超限"
        );
        if path == "SKILL.md" {
            root_skill = true;
            ensure!(size <= MAX_CONFIG, "SKILL.md 超过限制");
        }
    }
    ensure!(root_skill, "GitHub 仓库根目录缺少 SKILL.md");
    Ok(stats)
}
pub fn clone_github(source: &str, temp: &Path, old_commit: Option<&str>) -> Result<Checkout> {
    let source = canonical_github(source)?;
    let dst = temp.join("checkout");
    let mut cmd = secure_git(temp);
    cmd.args([
        "clone",
        "--no-checkout",
        "--single-branch",
        "--depth",
        if old_commit.is_some() {
            HISTORY_DEPTH
        } else {
            "1"
        },
        "--no-tags",
        "--no-recurse-submodules",
        "--template=",
        "--",
        &source,
    ])
    .arg(&dst);
    command_output(cmd, Duration::from_secs(90))
        .context("无法下载 GitHub 技能仓库；只支持公开 HTTPS 仓库")?;
    inspect_checkout(dst, source, old_commit)
}
/// Validate the checked-out Git object's ancestry and tree before obtaining
/// working files. This does not expand the production HTTPS-only source policy.
fn inspect_checkout(dst: PathBuf, source: String, old_commit: Option<&str>) -> Result<Checkout> {
    let mut cmd = secure_git(&dst);
    cmd.args(["rev-parse", "--verify", "HEAD"]);
    let commit = command_output(cmd, Duration::from_secs(8))?
        .trim()
        .to_owned();
    ensure!(
        valid_hash(&commit, 40) || valid_hash(&commit, 64),
        "Git 提交 ID 无效"
    );
    if let Some(old) = old_commit {
        ensure!(valid_hash(old, 40) || valid_hash(old, 64), "旧提交无效");
        if old != commit {
            let mut cmd = secure_git(&dst);
            cmd.args(["merge-base", "--is-ancestor", old, &commit]);
            command_output(cmd, Duration::from_secs(15)).context(
                "无法证明新版本继承旧提交（分支改写、仓库变化或超过 256 提交范围）；请手动备份重装",
            )?;
        }
    }
    let mut cmd = secure_git(&dst);
    cmd.args(["ls-tree", "-r", "-l", "-z", "HEAD"]);
    let stats = tree_stats(&command_output(cmd, Duration::from_secs(20))?)?;
    let mut cmd = secure_git(&dst);
    cmd.args(["checkout", "--detach", "--no-recurse-submodules", "HEAD"]);
    command_output(cmd, Duration::from_secs(45)).context("无法检出技能文件")?;
    validate_skill_text(&dst.join("SKILL.md"))?;
    Ok(Checkout {
        path: dst,
        source,
        commit,
        stats,
    })
}
fn validate_skill_text(path: &Path) -> Result<String> {
    safe_metadata(path, false)?;
    let text = String::from_utf8(bytes(path, MAX_CONFIG)?.context("SKILL.md 不存在")?)
        .context("SKILL.md 不是 UTF-8")?;
    ensure!(!text.trim().is_empty(), "SKILL.md 为空");
    let mut lines = text.lines();
    if lines.next().is_some_and(|l| l.trim() == "---") {
        let mut yaml = String::new();
        let mut closed = false;
        for line in lines {
            if line.trim() == "---" {
                closed = true;
                break;
            }
            yaml.push_str(line);
            yaml.push('\n');
        }
        ensure!(closed, "SKILL.md frontmatter 未闭合");
        if !yaml.trim().is_empty() {
            let front: V = serde_yaml::from_str(&yaml)
                .map_err(|_| anyhow::anyhow!("SKILL.md frontmatter 格式错误"))?;
            ensure!(front.is_object(), "SKILL.md frontmatter 必须为对象");
            if let Some(name) = front.get("name") {
                ensure!(
                    name.as_str().is_some_and(|n| !n.trim().is_empty()
                        && !n.contains(['/', '\\'])
                        && !n.chars().any(char::is_control)),
                    "SKILL.md name 字段无效"
                );
            }
        }
    }
    Ok(text)
}
fn tree_digest(root: &Path) -> Result<(String, Stats)> {
    let (digest, stats, _) = tree_digest_inner(root, None)?;
    Ok((digest, stats))
}

/// The activation review parses SKILL.md from the same bytes included in its
/// digest. Unlike receipts, this path also refuses hard links before reading.
pub(super) fn activation_tree(root: &Path, folder: &str) -> Result<(String, Stats, SkillMetadata)> {
    let (digest, stats, metadata) = tree_digest_inner(root, Some(folder))?;
    Ok((digest, stats, metadata.context("缺少根目录 SKILL.md")?))
}

fn activation_bytes(path: &Path, max: u64) -> Result<(zeroize::Zeroizing<Vec<u8>>, fs::Metadata)> {
    let initial = safe_metadata(path, false)?;
    ensure!(initial.len() <= max, "技能文件超出审核大小限制");
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        ensure!(initial.nlink() == 1, "技能包含硬链接，未读取其内容");
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut file = options
        .open(path)
        .map_err(|_| anyhow::anyhow!("无法安全打开技能文件"))?;
    let opened = file.metadata()?;
    ensure!(
        opened.is_file() && !opened.file_type().is_symlink() && opened.len() <= max,
        "技能文件不是普通文件或超出审核大小限制"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            opened.nlink() == 1 && opened.dev() == initial.dev() && opened.ino() == initial.ino(),
            "技能文件身份已变更或为硬链接"
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
        };
        let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        ensure!(
            unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut information) } != 0
                && information.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
                && information.nNumberOfLinks == 1,
            "技能文件身份不可核验、含重解析点或硬链接"
        );
    }
    let mut data = zeroize::Zeroizing::new(Vec::new());
    (&mut file).take(max + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= max && data.len() as u64 == opened.len(),
        "技能文件在读取期间发生变化或超过审核限制"
    );
    let after = file.metadata()?;
    ensure!(
        after.len() == opened.len()
            && after.modified().ok() == opened.modified().ok()
            && after.permissions() == opened.permissions(),
        "技能文件在读取期间发生变化"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(after.nlink() == 1, "技能文件在读取期间成为硬链接");
    }
    Ok((data, after))
}

fn tree_digest_inner(
    root: &Path,
    activation: Option<&str>,
) -> Result<(String, Stats, Option<SkillMetadata>)> {
    fn record(h: &mut Sha256, kind: u8, name: &str, content: &[u8]) {
        h.update([kind]);
        h.update((name.len() as u64).to_be_bytes());
        h.update(name.as_bytes());
        h.update((content.len() as u64).to_be_bytes());
        h.update(content);
    }
    fn recurse(
        root: &Path,
        dir: &Path,
        h: &mut Sha256,
        stats: &mut Stats,
        count: &mut usize,
        activation: Option<&str>,
        metadata: &mut Option<SkillMetadata>,
    ) -> Result<()> {
        safe_metadata(dir, true)?;
        let remaining_entries = MAX_SKILL_FILES.saturating_sub(*count);
        let mut entries = fs::read_dir(dir)?
            .take(remaining_entries + 1)
            .collect::<std::io::Result<Vec<_>>>()?;
        ensure!(entries.len() <= remaining_entries, "技能目录条目过多");
        entries.sort_by_key(|e| e.file_name());
        let mut folded = BTreeSet::new();
        for e in entries {
            *count += 1;
            ensure!(*count <= MAX_SKILL_FILES, "技能目录条目过多");
            let path = e.path();
            let filename = e.file_name();
            let name = filename.to_str().context("技能路径不是 UTF-8")?;
            ensure!(
                safe_component(name) && !excluded(name) && folded.insert(name.to_lowercase()),
                "技能目录包含不安全路径、忽略文件或大小写冲突；不读取其内容"
            );
            let rel = path
                .strip_prefix(root)?
                .components()
                .map(|c| c.as_os_str().to_str().context("技能路径不是 UTF-8"))
                .collect::<Result<Vec<_>>>()?
                .join("/");
            let kind = e.file_type()?;
            let m = safe_metadata(&path, kind.is_dir())?;
            if kind.is_dir() {
                record(h, 0, &rel, &permission_bits(&m).to_be_bytes());
                record(h, 1, &rel, &[]);
                recurse(root, &path, h, stats, count, activation, metadata)?;
            } else {
                let remaining = MAX_SKILL_BYTES.saturating_sub(stats.bytes);
                let (data, opened) = if activation.is_some() {
                    activation_bytes(
                        &path,
                        if rel == "SKILL.md" {
                            remaining.min(MAX_CONFIG)
                        } else {
                            remaining
                        },
                    )?
                } else {
                    (
                        zeroize::Zeroizing::new(
                            bytes(&path, remaining)?.context("技能文件已不存在")?,
                        ),
                        m,
                    )
                };
                let perms = permission_bits(&opened);
                record(h, 0, &rel, &perms.to_be_bytes());
                if let Some(folder) = activation.filter(|_| rel == "SKILL.md") {
                    let content = std::str::from_utf8(&data)
                        .map_err(|_| anyhow::anyhow!("SKILL.md 不是 UTF-8"))?;
                    *metadata =
                        Some(skill_metadata(content, folder).map_err(|_| {
                            anyhow::anyhow!("SKILL.md 原生元数据无效；请先预览并修正")
                        })?);
                }
                stats.files += 1;
                stats.bytes += data.len() as u64;
                #[cfg(unix)]
                if perms & 0o111 != 0 {
                    stats.executable_files += 1;
                }
                record(h, 2, &rel, &data);
            }
        }
        Ok(())
    }
    fn permission_bits(m: &fs::Metadata) -> u32 {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            m.permissions().mode() & 0o777
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            m.file_attributes() & 1
        }
        #[cfg(not(any(unix, windows)))]
        {
            u32::from(m.permissions().readonly())
        }
    }
    let mut h = Sha256::new();
    let mut stats = Stats::default();
    let mut count = 0;
    let meta = safe_metadata(root, true)?;
    h.update(permission_bits(&meta).to_be_bytes());
    let mut metadata = None;
    recurse(
        root,
        root,
        &mut h,
        &mut stats,
        &mut count,
        activation,
        &mut metadata,
    )?;
    if activation.is_none() {
        validate_skill_text(&root.join("SKILL.md"))?;
    }
    Ok((format!("{:x}", h.finalize()), stats, metadata))
}
pub fn new_receipt(
    agent: &Path,
    project: &Path,
    scope: Scope,
    name: &str,
    checkout: &Checkout,
    stage: &Path,
) -> Result<SkillProvenance> {
    let (digest, stats) = tree_digest(stage)?;
    Ok(SkillProvenance {
        version: RECEIPT_VERSION,
        identity: identity(agent, project, scope, name)?,
        name: name.to_owned(),
        source: checkout.source.clone(),
        commit: checkout.commit.clone(),
        directory: ".".into(),
        digest,
        files: stats.files,
        bytes: stats.bytes,
        executable_files: checkout.stats.executable_files,
        backup: None,
        previously_enabled: None,
    })
}
fn verified_current(
    agent: &Path,
    project: &Path,
    row: &SkillRow,
    expected: &SkillProvenance,
) -> Result<PathBuf> {
    let scope = row.native.context("仅支持原生技能")?;
    let source = skill_dir(row, agent, project)?;
    ensure!(
        load_receipt(agent, project, scope, &row.name)?.as_ref() == Some(expected),
        "技能来源记录已改变；请刷新"
    );
    let (digest, _) = tree_digest(&source)?;
    ensure!(
        digest == expected.digest,
        "技能目录已有本地修改（含文件、权限或新增文件）；不会覆盖，请先手动备份"
    );
    Ok(source)
}
fn manifest(root: &Path) -> Result<Vec<String>> {
    fn visit(root: &Path, dir: &Path, output: &mut Vec<String>) -> Result<()> {
        safe_metadata(dir, true)?;
        let mut entries = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if output.len() >= 200 {
                return Ok(());
            }
            let path = entry.path();
            let kind = entry.file_type()?;
            let metadata = safe_metadata(&path, kind.is_dir())?;
            if kind.is_dir() {
                visit(root, &path, output)?;
            } else {
                output.push(format!(
                    "{} · {} B",
                    path.strip_prefix(root)?.display(),
                    metadata.len()
                ));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    visit(root, root, &mut out)?;
    Ok(out)
}
pub fn prepare_skill_update(
    agent: &Path,
    project: &Path,
    row: &SkillRow,
) -> Result<PreparedSkillUpdate> {
    let scope = row.native.context("非原生技能不能自动更新")?;
    let receipt = row
        .provenance
        .clone()
        .context("没有 Studio 记录的可信 GitHub 来源；请手动备份重装")?;
    verified_current(agent, project, row, &receipt)?;
    let disabled = skill_root(agent, project, scope, false, true)?;
    let temp = tempfile::tempdir_in(&disabled)?;
    let checkout = clone_github(&receipt.source, temp.path(), Some(&receipt.commit))?;
    stage_checked_update(agent, project, row, receipt, temp, checkout)
}
fn stage_checked_update(
    agent: &Path,
    project: &Path,
    row: &SkillRow,
    receipt: SkillProvenance,
    temp: tempfile::TempDir,
    checkout: Checkout,
) -> Result<PreparedSkillUpdate> {
    let scope = row.native.context("非原生技能不能自动更新")?;
    ensure!(
        checkout.path == temp.path().join("checkout"),
        "暂存 Git 路径无效"
    );
    ensure!(checkout.source == receipt.source, "更新来源不匹配");
    let staging = temp.path().join("skill");
    copy_skill(&checkout.path, &staging, &mut 0, &mut 0)?;
    validate_native_skill(&staging.join("SKILL.md"), &row.name)?;
    let new_receipt = new_receipt(agent, project, scope, &row.name, &checkout, &staging)?;
    let preview = validate_skill_text(&staging.join("SKILL.md"))?;
    let manifest = manifest(&staging)?;
    // The checkout is no longer needed; clean it on this background worker.
    let _ = fs::remove_dir_all(&checkout.path);
    Ok(PreparedSkillUpdate {
        _temp: temp,
        staging,
        old_row: row.clone(),
        old_receipt: receipt,
        new_receipt,
        restore_from: None,
        preview,
        manifest,
    })
}
/// Stage the most recent Studio-created backup, without using Git or OMP.
/// Both the installed tree and the backup receipt/tree are verified before
/// copying. The existing backup remains untouched.
pub fn prepare_skill_restore(
    agent: &Path,
    project: &Path,
    row: &SkillRow,
) -> Result<PreparedSkillUpdate> {
    let scope = row.native.context("非原生技能不能恢复 Studio 备份")?;
    let current = row.provenance.clone().context("没有可靠的技能来源记录")?;
    verified_current(agent, project, row, &current)?;
    let raw = current
        .backup
        .as_deref()
        .context("没有已记录的 Studio 更新备份")?;
    let base = scope_dir(agent, project, scope, false)?;
    safe_metadata(&base, true)?;
    let allowed = base.join(".studio-skill-backups");
    safe_metadata(&allowed, true)?;
    let path = PathBuf::from(raw);
    ensure!(path.is_absolute(), "备份路径无效");
    let leaf = path
        .file_name()
        .and_then(|s| s.to_str())
        .context("备份目录名无效")?;
    let prefix = format!("{}-", row.name);
    let suffix = leaf.strip_prefix(&prefix).context("备份目录与技能不匹配")?;
    let id = uuid::Uuid::parse_str(suffix).context("备份目录 ID 无效")?;
    ensure!(id.to_string() == suffix, "备份目录 ID 无效");
    // Validate lexical parent before touching the referenced path. A receipt
    // cannot redirect restore to a different local folder or network share.
    ensure!(
        path.parent() == Some(allowed.as_path()),
        "备份不在当前作用域的 Studio 恢复目录"
    );
    safe_metadata(&path, true)?;
    let canonical = path.canonicalize()?;
    ensure!(
        canonical.parent() == Some(allowed.canonicalize()?.as_path()),
        "备份路径越过允许目录"
    );
    let previous =
        read_valid_receipt(&path.join("receipt.json"), agent, project, scope, &row.name)?;
    ensure!(
        previous.source == current.source
            && previous.commit != current.commit
            && previous.previously_enabled.is_some(),
        "备份来源、提交或原启用状态不匹配"
    );
    let backup_skill = path.join("skill");
    safe_metadata(&backup_skill, true)?;
    let (digest, _) = tree_digest(&backup_skill)?;
    ensure!(
        digest == previous.digest,
        "备份内容或权限已改变，不自动恢复"
    );
    let disabled = skill_root(agent, project, scope, false, true)?;
    let temp = tempfile::tempdir_in(&disabled)?;
    let staging = temp.path().join("skill");
    copy_skill(&backup_skill, &staging, &mut 0, &mut 0)?;
    let (copied_digest, _) = tree_digest(&staging)?;
    ensure!(
        copied_digest == previous.digest,
        "备份复制后的文件指纹不匹配"
    );
    let preview = validate_skill_text(&staging.join("SKILL.md"))?;
    let manifest = manifest(&staging)?;
    Ok(PreparedSkillUpdate {
        _temp: temp,
        staging,
        old_row: row.clone(),
        old_receipt: current,
        new_receipt: previous,
        restore_from: Some(path),
        preview,
        manifest,
    })
}
pub fn apply_skill_update(
    agent: &Path,
    project: &Path,
    mut prepared: PreparedSkillUpdate,
) -> Result<()> {
    ensure!(prepared.changed(), "已是相同提交，无需更新");
    let row = &prepared.old_row;
    let scope = row.native.context("非原生技能")?;
    let source = verified_current(agent, project, row, &prepared.old_receipt)?;
    let (digest, _) = tree_digest(&prepared.staging)?;
    ensure!(
        digest == prepared.new_receipt.digest,
        "暂存版本已被修改，未更新"
    );
    let disabled = skill_root(agent, project, scope, false, true)?;
    let target = disabled.join(&row.name);
    ensure!(
        source == target || !target.try_exists()?,
        "关闭目录中出现同名技能"
    );
    let root = scope_dir(agent, project, scope, true)?;
    let backups = root.join(".studio-skill-backups");
    plain_dir(&backups, true)?;
    safe_metadata(&backups, true)?;
    let backup = backups.join(format!("{}-{}", row.name, uuid::Uuid::new_v4()));
    fs::create_dir(&backup)?;
    private_permissions(&backup, true)?;
    let original = backup.join("skill");
    let mut old = prepared.old_receipt.clone();
    old.previously_enabled = Some(row.enabled);
    // Persist recovery metadata before moving the installed tree.
    write_receipt(&backup.join("receipt.json"), &old)?;
    let receipt_path = receipt_path(agent, project, scope, &row.name, true)?;
    prepared.new_receipt.backup = Some(backup.to_str().context("无法记录备份路径")?.to_owned());
    prepared.new_receipt.previously_enabled = Some(row.enabled);
    verified_current(agent, project, row, &prepared.old_receipt)?;
    fs::rename(&source, &original).context("无法移动旧技能到备份；原目录未替换")?;
    if let Err(e) = fs::rename(&prepared.staging, &target) {
        if fs::rename(&original, &source).is_err() {
            bail!("更新失败；原版本保留于 {}", original.display());
        }
        return Err(e).context("无法安装暂存版本；已恢复原目录");
    }
    if let Err(e) = write_receipt(&receipt_path, &prepared.new_receipt) {
        // Keep both versions if rollback is obstructed; never overwrite user work.
        let moved = fs::rename(&target, &prepared.staging).is_ok();
        if moved && fs::rename(&original, &source).is_ok() {
            let _ = write_receipt(&receipt_path, &prepared.old_receipt);
            return Err(e).context("无法写入来源记录；已恢复原目录");
        }
        bail!(
            "更新记录失败，旧版本保留于 {}，请手动恢复",
            original.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn make_skill(dir: &Path, body: &str) {
        fs::create_dir_all(dir).unwrap();
        private_permissions(dir, true).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: test\ndescription: test\n---\n{body}"),
        )
        .unwrap();
        private_permissions(&dir.join("SKILL.md"), false).unwrap();
    }
    fn fake_checkout(path: &Path, commit: &str) -> Checkout {
        Checkout {
            path: path.to_owned(),
            source: "https://github.com/example/test.git".into(),
            commit: commit.into(),
            stats: Stats {
                files: 1,
                bytes: 40,
                executable_files: 0,
            },
        }
    }
    #[test]
    fn github_tree_rejects_symlink_submodule_traversal_and_case_conflict() {
        assert_eq!(
            canonical_github("https://github.com/example/test.git.git").unwrap(),
            "https://github.com/example/test.git.git"
        );
        let root = "100644 blob abc 40\tSKILL.md\0";
        assert!(tree_stats(root).is_ok());
        for bad in [
            "120000 blob abc 10\tlink\0",
            "160000 commit abc -\tsub\0",
            "100644 blob abc 1\t../bad\0",
            "100644 blob abc 1\tskill.md\0",
            "100644 blob abc 1\tCON.txt\0",
        ] {
            assert!(tree_stats(&format!("{root}{bad}")).is_err(), "{bad}");
        }
    }
    #[test]
    fn receipt_update_retains_backup_and_disables_new_version() {
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        fs::create_dir(&agent).unwrap();
        let active = skill_root(&agent, Path::new(""), Scope::User, true, true)
            .unwrap()
            .join("test");
        make_skill(&active, "old");
        let old_hash = "a".repeat(40);
        let old = new_receipt(
            &agent,
            Path::new(""),
            Scope::User,
            "test",
            &fake_checkout(&active, &old_hash),
            &active,
        )
        .unwrap();
        commit_initial_receipt(
            &agent,
            Path::new(""),
            Scope::User,
            "test",
            Some(old.clone()),
        )
        .unwrap();
        let row = scan_skills(&agent, Path::new(""), Scope::User, true)
            .unwrap()
            .remove(0);
        assert_eq!(row.provenance.as_ref(), Some(&old));
        let disabled = skill_root(&agent, Path::new(""), Scope::User, false, true).unwrap();
        let temp = tempfile::tempdir_in(&disabled).unwrap();
        let staging = temp.path().join("skill");
        make_skill(&staging, "new");
        let new = new_receipt(
            &agent,
            Path::new(""),
            Scope::User,
            "test",
            &fake_checkout(&staging, &"b".repeat(40)),
            &staging,
        )
        .unwrap();
        let staged = PreparedSkillUpdate {
            _temp: temp,
            staging,
            old_row: row,
            old_receipt: old,
            new_receipt: new,
            restore_from: None,
            preview: "new".into(),
            manifest: vec![],
        };
        apply_skill_update(&agent, Path::new(""), staged).unwrap();
        assert!(!active.exists());
        let row = scan_skills(&agent, Path::new(""), Scope::User, false)
            .unwrap()
            .remove(0);
        assert!(fs::read_to_string(&row.file).unwrap().ends_with("new"));
        let receipt = row.provenance.clone().unwrap();
        assert_eq!(receipt.previously_enabled, Some(true));
        let backup = PathBuf::from(receipt.backup.unwrap());
        assert!(
            fs::read_to_string(backup.join("skill/SKILL.md"))
                .unwrap()
                .ends_with("old")
        );
        assert!(backup.join("receipt.json").is_file());
        let restored = prepare_skill_restore(&agent, Path::new(""), &row).unwrap();
        assert!(restored.is_restore());
        assert_eq!(restored.restored_was_enabled(), Some(true));
        assert_eq!(restored.restore_from(), Some(backup.as_path()));
        apply_skill_update(&agent, Path::new(""), restored).unwrap();
        let mut row = scan_skills(&agent, Path::new(""), Scope::User, false)
            .unwrap()
            .remove(0);
        assert!(fs::read_to_string(&row.file).unwrap().ends_with("old"));
        assert!(!row.enabled && !active.exists());
        assert!(backup.join("skill/SKILL.md").is_file());
        let mut receipt = row.provenance.clone().unwrap();
        let recovery = PathBuf::from(receipt.backup.clone().unwrap());
        assert!(
            fs::read_to_string(recovery.join("skill/SKILL.md"))
                .unwrap()
                .ends_with("new")
        );
        // A tampered receipt cannot direct reading an unrelated folder.
        receipt.backup = Some(
            d.path()
                .join(format!("test-{}", uuid::Uuid::new_v4()))
                .to_string_lossy()
                .into_owned(),
        );
        write_receipt(
            &receipt_path(&agent, Path::new(""), Scope::User, "test", false).unwrap(),
            &receipt,
        )
        .unwrap();
        row.provenance = Some(receipt);
        assert!(prepare_skill_restore(&agent, Path::new(""), &row).is_err());
        assert!(fs::read_to_string(&row.file).unwrap().ends_with("old"));
    }
    #[test]
    fn local_git_commit_ancestry_stage_update_restore_without_network() {
        fn git(repo: &Path, args: &[&str]) -> String {
            let mut c = secure_git(repo);
            c.args(args);
            command_output(c, Duration::from_secs(15)).unwrap()
        }
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        fs::create_dir(&agent).unwrap();
        let active = skill_root(&agent, Path::new(""), Scope::User, true, true)
            .unwrap()
            .join("test");
        let disabled = skill_root(&agent, Path::new(""), Scope::User, false, true).unwrap();
        let temp = tempfile::tempdir_in(&disabled).unwrap();
        let repo = temp.path().join("checkout");
        make_skill(&repo, "local git old version");
        git(&repo, &["init", "--template=", "-q"]);
        git(&repo, &["add", "SKILL.md"]);
        git(
            &repo,
            &[
                "-c",
                "user.name=Studio Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qm",
                "old",
            ],
        );
        let source = "https://github.com/studio-fixture/local-git.git".to_owned();
        let old = inspect_checkout(repo.clone(), source.clone(), None).unwrap();
        copy_skill(&old.path, &active, &mut 0, &mut 0).unwrap();
        let first = new_receipt(&agent, Path::new(""), Scope::User, "test", &old, &active).unwrap();
        commit_initial_receipt(
            &agent,
            Path::new(""),
            Scope::User,
            "test",
            Some(first.clone()),
        )
        .unwrap();
        let row = scan_skills(&agent, Path::new(""), Scope::User, true)
            .unwrap()
            .remove(0);
        make_skill(&repo, "local git new version");
        git(&repo, &["add", "SKILL.md"]);
        git(
            &repo,
            &[
                "-c",
                "user.name=Studio Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qm",
                "new",
            ],
        );
        assert!(inspect_checkout(repo.clone(), source.clone(), Some(&"f".repeat(40))).is_err());
        let checkout = inspect_checkout(repo, source, Some(&first.commit)).unwrap();
        assert_ne!(checkout.commit, first.commit);
        let second = checkout.commit.clone();
        verified_current(&agent, Path::new(""), &row, &first).unwrap();
        let stage =
            stage_checked_update(&agent, Path::new(""), &row, first.clone(), temp, checkout)
                .unwrap();
        apply_skill_update(&agent, Path::new(""), stage).unwrap();
        assert!(!active.exists());
        let row = scan_skills(&agent, Path::new(""), Scope::User, false)
            .unwrap()
            .remove(0);
        assert_eq!(row.provenance.as_ref().unwrap().commit, second);
        assert!(
            fs::read_to_string(&row.file)
                .unwrap()
                .ends_with("local git new version")
        );
        let restore = prepare_skill_restore(&agent, Path::new(""), &row).unwrap();
        apply_skill_update(&agent, Path::new(""), restore).unwrap();
        let row = scan_skills(&agent, Path::new(""), Scope::User, false)
            .unwrap()
            .remove(0);
        assert_eq!(row.provenance.as_ref().unwrap().commit, first.commit);
        assert!(
            fs::read_to_string(&row.file)
                .unwrap()
                .ends_with("local git old version")
        );
        assert!(!row.enabled);
        let backup = PathBuf::from(row.provenance.unwrap().backup.unwrap());
        assert!(
            fs::read_to_string(backup.join("skill/SKILL.md"))
                .unwrap()
                .ends_with("local git new version")
        );
    }
    #[test]
    fn locally_modified_or_unknown_skill_refuses_update_before_network() {
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        fs::create_dir(&agent).unwrap();
        let active = skill_root(&agent, Path::new(""), Scope::User, true, true)
            .unwrap()
            .join("test");
        make_skill(&active, "old");
        let mut row = scan_skills(&agent, Path::new(""), Scope::User, true)
            .unwrap()
            .remove(0);
        assert!(prepare_skill_update(&agent, Path::new(""), &row).is_err());
        let old = new_receipt(
            &agent,
            Path::new(""),
            Scope::User,
            "test",
            &fake_checkout(&active, &"a".repeat(40)),
            &active,
        )
        .unwrap();
        commit_initial_receipt(
            &agent,
            Path::new(""),
            Scope::User,
            "test",
            Some(old.clone()),
        )
        .unwrap();
        row.provenance = Some(old);
        fs::write(active.join("SKILL.md"), "locally changed").unwrap();
        let e = prepare_skill_update(&agent, Path::new(""), &row)
            .err()
            .unwrap();
        assert!(e.to_string().contains("本地修改"));
        assert_eq!(
            fs::read_to_string(active.join("SKILL.md")).unwrap(),
            "locally changed"
        );
    }
    #[test]
    fn update_rechecks_after_download_and_preserves_local_edits() {
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        fs::create_dir(&agent).unwrap();
        let active = skill_root(&agent, Path::new(""), Scope::User, true, true)
            .unwrap()
            .join("test");
        make_skill(&active, "old");
        let old = new_receipt(
            &agent,
            Path::new(""),
            Scope::User,
            "test",
            &fake_checkout(&active, &"a".repeat(40)),
            &active,
        )
        .unwrap();
        commit_initial_receipt(
            &agent,
            Path::new(""),
            Scope::User,
            "test",
            Some(old.clone()),
        )
        .unwrap();
        let row = scan_skills(&agent, Path::new(""), Scope::User, true)
            .unwrap()
            .remove(0);
        let disabled = skill_root(&agent, Path::new(""), Scope::User, false, true).unwrap();
        let temp = tempfile::tempdir_in(&disabled).unwrap();
        let staging = temp.path().join("skill");
        make_skill(&staging, "new");
        let new = new_receipt(
            &agent,
            Path::new(""),
            Scope::User,
            "test",
            &fake_checkout(&staging, &"b".repeat(40)),
            &staging,
        )
        .unwrap();
        let staged = PreparedSkillUpdate {
            _temp: temp,
            staging,
            old_row: row,
            old_receipt: old,
            new_receipt: new,
            restore_from: None,
            preview: "new".into(),
            manifest: vec![],
        };
        fs::write(active.join("SKILL.md"), "user updated while staged").unwrap();
        assert!(apply_skill_update(&agent, Path::new(""), staged).is_err());
        assert_eq!(
            fs::read_to_string(active.join("SKILL.md")).unwrap(),
            "user updated while staged"
        );
        assert!(!disabled.join("test").exists());
    }
}
