//! Explicit bounded attachments. OMP v19.9.2 accepts one unchunked inbound
//! JSONL frame even after RPC v2 negotiation; only stdout supports rpc_chunk.
//! Large image preparation happens off the UI thread and produces a proposal,
//! never a silently altered or uploaded attachment.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{ClipboardEntry, ClipboardItem, Image, ImageFormat};
use image::ImageEncoder;
use serde_json::{Value, json};
use std::{
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

pub const MAX_INBOUND_FRAME: usize = 1024 * 1024;
// Agent adds a bounded studio-<u64> request id plus a newline.
const REQUEST_HEADROOM: usize = 64;
pub const PROMPT_WIRE_LIMIT: usize = MAX_INBOUND_FRAME - REQUEST_HEADROOM;
pub const ATTACHMENT_COUNT: usize = 16;
pub const ALL_DRAFT_BYTES: usize = 8_000_000;
pub const ALL_DRAFT_ITEMS: usize = 64;
pub const MAX_SOURCE_BYTES: usize = 12_000_000;
const MAX_PIXELS: u64 = 12_000_000;
const MAX_SIDE: u32 = 8192;
const MAX_OFFERS: usize = 4;

#[derive(Clone)]
pub struct CompressionInfo {
    pub original_bytes: usize,
    pub original_dimensions: (u32, u32),
    pub original_format: &'static str,
    pub original_preview: Arc<Image>,
    pub white_background: bool,
}
#[derive(Clone)]
pub struct Attachment {
    pub id: String,
    pub label: String,
    pub source: &'static str,
    bytes: Arc<[u8]>,
    mime: Option<&'static str>,
    pub preview: Option<Arc<Image>>,
    pub dimensions: Option<(u32, u32)>,
    pub compressed: Option<CompressionInfo>,
    text_wire_bytes: usize,
}
impl Attachment {
    pub fn len(&self) -> usize {
        self.bytes.len()
    }
    pub fn mime_type(&self) -> Option<&'static str> {
        self.mime
    }
    pub fn memory(&self) -> usize {
        self.len()
            + self
                .preview
                .as_ref()
                .map_or(0, |p| p.bytes.len() + 96 * 96 * 4)
            + self
                .compressed
                .as_ref()
                .map_or(0, |v| v.original_preview.bytes.len() + 96 * 96 * 4)
    }
    pub fn text_preview(&self) -> Option<String> {
        if self.mime.is_some() {
            return None;
        }
        Some(
            std::str::from_utf8(&self.bytes)
                .ok()?
                .chars()
                .take(120)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect(),
        )
    }
    pub fn caption(&self) -> String {
        if self.compressed.is_some() {
            let (w, h) = self.dimensions.unwrap_or_default();
            format!(
                "{} · {}（已确认压缩 {}×{}，{:.1} KB）",
                self.source,
                self.label,
                w,
                h,
                self.len() as f64 / 1000.
            )
        } else {
            format!("{} · {}", self.source, self.label)
        }
    }
    pub fn duplicate(&self, other: &Self) -> bool {
        self.label == other.label
            && self.source == other.source
            && self.mime == other.mime
            && self.bytes == other.bytes
    }
    fn text(label: String, source: &'static str, bytes: Vec<u8>) -> Result<Self> {
        ensure!(!bytes.is_empty(), "附件为空");
        let value = std::str::from_utf8(&bytes)
            .context("附件必须是 UTF-8 文本，或 PNG、JPEG、WebP 图片")?;
        ensure!(!value.contains('\0'), "不支持二进制附件");
        let text_wire_bytes = escaped_len(&format!("\n\n--- {label} ---\n")) + escaped_len(value);
        Ok(Self {
            id: uuid::Uuid::new_v4().to_string(),
            label,
            source,
            bytes: bytes.into(),
            mime: None,
            preview: None,
            dimensions: None,
            compressed: None,
            text_wire_bytes,
        })
    }
    fn image(
        label: String,
        source: &'static str,
        bytes: Vec<u8>,
        format: ImageFormat,
        decoded: &image::DynamicImage,
    ) -> Result<Self> {
        let preview = thumbnail(decoded)?;
        Ok(Self {
            id: uuid::Uuid::new_v4().to_string(),
            label,
            source,
            bytes: bytes.into(),
            mime: Some(format.mime_type()),
            preview: Some(preview),
            dimensions: Some((decoded.width(), decoded.height())),
            compressed: None,
            text_wire_bytes: 0,
        })
    }
}
pub enum Source {
    File(PathBuf),
    ProjectFile(crate::file_actions::Target),
    Clipboard(Image),
}
pub struct ReferenceOffer {
    pub path: PathBuf,
    pub label: String,
    pub bytes: u64,
}
pub struct PreparedBatch {
    pub files: Vec<Attachment>,
    pub compression: Vec<Attachment>,
    pub references: Vec<ReferenceOffer>,
    pub errors: Vec<String>,
}
impl PreparedBatch {
    fn new(files: Vec<Attachment>) -> Self {
        Self {
            files,
            compression: Vec::new(),
            references: Vec::new(),
            errors: Vec::new(),
        }
    }
}
/// Parse literal JSON string payload lengths without building base64 or large
/// copies on caret redraw. Final serialization is still checked before dispatch.
fn escaped_len(s: &str) -> usize {
    s.bytes()
        .map(|b| match b {
            b'"' | b'\\' | 8 | 9 | 10 | 12 | 13 => 2,
            0..=31 => 6,
            _ => 1,
        })
        .sum()
}
fn encoded_len(bytes: usize) -> usize {
    bytes.div_ceil(3) * 4
}
fn skeleton(message: &str, mode: &str) -> Value {
    json!({"type":"prompt","message":message,"images":[],"streamingBehavior":mode})
}
pub fn frame_usage(message: &str, files: &[Attachment], mode: &str) -> usize {
    let mut base = skeleton("", mode);
    let imgs: Vec<_> = files
        .iter()
        .filter_map(|f| {
            f.mime
                .map(|mime| json!({"type":"image","mimeType":mime,"data":""}))
        })
        .collect();
    base["images"] = json!(imgs);
    let overhead = serde_json::to_vec(&base).map_or(MAX_INBOUND_FRAME, |v| v.len());
    overhead
        + REQUEST_HEADROOM
        + escaped_len(message)
        + files
            .iter()
            .map(|f| {
                if f.mime.is_some() {
                    encoded_len(f.len())
                } else {
                    f.text_wire_bytes
                }
            })
            .sum::<usize>()
}
pub fn payload_mode(
    message: &str,
    files: &[Attachment],
    mode: &str,
    frame_limit: usize,
) -> Result<Value> {
    ensure!(files.len() <= ATTACHMENT_COUNT, "附件数量超出限制");
    ensure!(message.len() < PROMPT_WIRE_LIMIT, "消息过长，请拆分");
    let limit = frame_limit.min(MAX_INBOUND_FRAME);
    ensure!(
        frame_usage(message, files, mode) <= limit,
        "消息与附件编码后超过 OMP 单帧上限，请减少附件、压缩图片或使用项目 @ 引用"
    );
    let mut text = message.to_owned();
    let mut images = vec![];
    for f in files {
        if let Some(mime) = f.mime {
            images.push(json!({"type":"image","mimeType":mime,"data":STANDARD.encode(&f.bytes)}));
        } else {
            text.push_str(&format!(
                "\n\n--- {} ---\n{}",
                f.label,
                std::str::from_utf8(&f.bytes)?
            ));
        }
    }
    let v = json!({"type":"prompt","message":text,"images":images,"streamingBehavior":mode});
    ensure!(
        serde_json::to_vec(&v)?.len() + REQUEST_HEADROOM <= limit,
        "消息与附件超过 OMP 单帧上限"
    );
    Ok(v)
}
fn max_image_bytes(message: &str, files: &[Attachment], limit: usize) -> usize {
    // Include the new image object's JSON fields/comma plus reserve for MIME.
    limit
        .min(MAX_INBOUND_FRAME)
        .saturating_sub(frame_usage(message, files, "followUp"))
        .saturating_sub(64)
        / 4
        * 3
}
pub fn push(files: &mut Vec<Attachment>, item: Attachment, limit: usize) -> Result<()> {
    if files.iter().any(|f| f.duplicate(&item)) {
        return Ok(());
    }
    ensure!(
        files.len() < ATTACHMENT_COUNT,
        "一次最多添加 {ATTACHMENT_COUNT} 个附件"
    );
    files.push(item);
    if frame_usage("", files, "followUp") > limit.min(MAX_INBOUND_FRAME) {
        files.pop();
        anyhow::bail!("附件编码后超过 OMP 单帧上限");
    }
    Ok(())
}
pub fn contains_image(item: &ClipboardItem) -> bool {
    item.entries()
        .iter()
        .any(|e| matches!(e, ClipboardEntry::Image(_)))
}
fn format_for_path(path: &Path) -> Option<ImageFormat> {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "webp" => Some(ImageFormat::Webp),
        _ => None,
    }
}
fn safe_label(path: &Path) -> Result<String> {
    let label = path
        .file_name()
        .context("请选择普通文件")?
        .to_string_lossy()
        .chars()
        .filter(|c| !c.is_control())
        .take(180)
        .collect::<String>();
    ensure!(!label.is_empty(), "附件名称无效");
    Ok(label)
}
fn decoded_format(format: ImageFormat) -> Result<image::ImageFormat> {
    match format {
        ImageFormat::Png => Ok(image::ImageFormat::Png),
        ImageFormat::Jpeg => Ok(image::ImageFormat::Jpeg),
        ImageFormat::Webp => Ok(image::ImageFormat::WebP),
        _ => anyhow::bail!("图片仅支持 PNG、JPEG、WebP"),
    }
}
fn decode(bytes: &[u8], format: ImageFormat) -> Result<image::DynamicImage> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= MAX_SOURCE_BYTES,
        "图片为空或原始数据超过12MB"
    );
    let format = decoded_format(format)?;
    ensure!(
        image::guess_format(bytes).ok() == Some(format),
        "图片格式与实际内容不一致"
    );
    let reader = || {
        let mut r = image::ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_SIDE);
        limits.max_image_height = Some(MAX_SIDE);
        limits.max_alloc = Some(112 * 1024 * 1024);
        r.limits(limits);
        r
    };
    let (w, h) = reader().into_dimensions().context("无法读取图片尺寸")?;
    ensure!(
        w > 0
            && h > 0
            && w <= MAX_SIDE
            && h <= MAX_SIDE
            && u64::from(w) * u64::from(h) <= MAX_PIXELS,
        "图片尺寸过大（边长8192，像素1200万）"
    );
    reader().decode().context("图片无法完整解码")
}
fn thumbnail(decoded: &image::DynamicImage) -> Result<Arc<Image>> {
    let mut out = Cursor::new(Vec::new());
    decoded
        .thumbnail(96, 96)
        .write_to(&mut out, image::ImageFormat::Png)?;
    Ok(Arc::new(Image::from_bytes(
        ImageFormat::Png,
        out.into_inner(),
    )))
}
struct CapWriter {
    data: Vec<u8>,
    cap: usize,
}
impl CapWriter {
    fn new(cap: usize) -> Self {
        Self {
            data: Vec::new(),
            cap,
        }
    }
}
impl Write for CapWriter {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if b.len() > self.cap.saturating_sub(self.data.len()) {
            return Err(std::io::Error::other("encoded candidate exceeds target"));
        }
        self.data.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn compress(
    decoded: &image::DynamicImage,
    bytes_limit: usize,
) -> Result<(Vec<u8>, ImageFormat, bool)> {
    ensure!(
        bytes_limit >= 4096,
        "单帧剩余空间不足，请移除其他附件或拆分发送"
    );
    // Preserve PNG transparency when possible; otherwise preview the explicitly
    // white-composited JPEG. Bound passes and output allocations.
    for side in [1920, 1600, 1280, 960, 720, 480, 320] {
        let side = side.min(decoded.width().max(decoded.height()));
        let reduced = decoded.thumbnail(side, side).to_rgba8();
        let (w, h) = reduced.dimensions();
        let mut png = CapWriter::new(bytes_limit);
        if image::codecs::png::PngEncoder::new(&mut png)
            .write_image(reduced.as_raw(), w, h, image::ExtendedColorType::Rgba8)
            .is_ok()
        {
            return Ok((png.data, ImageFormat::Png, false));
        }
        let has_alpha = reduced.pixels().any(|p| p[3] != 255);
        let rgb = image::RgbImage::from_fn(w, h, |x, y| {
            let p = reduced.get_pixel(x, y);
            let a = u16::from(p[3]);
            image::Rgb(
                [0, 1, 2].map(|c| ((u16::from(p[c]) * a + 255 * (255 - a) + 127) / 255) as u8),
            )
        });
        for quality in [88, 72, 56] {
            let mut jpg = CapWriter::new(bytes_limit);
            if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, quality)
                .encode(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
                .is_ok()
            {
                return Ok((jpg.data, ImageFormat::Jpeg, has_alpha));
            }
        }
    }
    anyhow::bail!("无法在剩余单帧空间内生成有效图片；请拆分发送或手动压缩")
}
fn prepare_image(
    label: String,
    source: &'static str,
    bytes: Vec<u8>,
    format: ImageFormat,
    batch: &mut PreparedBatch,
    message: &str,
    limit: usize,
) -> Result<()> {
    let decoded = decode(&bytes, format)?;
    let available = max_image_bytes(message, &batch.files, limit);
    if bytes.len() <= available {
        let image = Attachment::image(label, source, bytes, format, &decoded)?;
        return push(&mut batch.files, image, limit);
    }
    ensure!(
        batch.compression.len() < MAX_OFFERS,
        "待确认的压缩图片过多，请先处理已有建议"
    );
    let info = CompressionInfo {
        original_bytes: bytes.len(),
        original_dimensions: (decoded.width(), decoded.height()),
        original_format: format.mime_type(),
        original_preview: thumbnail(&decoded)?,
        white_background: false,
    };
    let (target, target_format, white_background) = compress(&decoded, available)?;
    drop(decoded);
    drop(bytes);
    // Preview the exact transmitted JPEG/PNG, not merely the pre-encode image.
    let result = decode(&target, target_format)?;
    let mut image = Attachment::image(label, source, target, target_format, &result)?;
    image.compressed = Some(CompressionInfo {
        white_background,
        ..info
    });
    batch.compression.push(image);
    Ok(())
}
fn read_file(path: &Path, max: usize) -> Result<Vec<u8>> {
    let canonical = path.canonicalize().context("附件不存在或无法访问")?;
    let meta = canonical.metadata().context("无法读取附件信息")?;
    ensure!(meta.is_file(), "附件必须是普通文件；文件夹请使用 @ 引用");
    ensure!(meta.len() <= max as u64, "原始附件超过读取限制");
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A replaced leaf symlink/FIFO must not redirect or hang the import worker.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(&canonical).context("无法打开附件")?;
    let opened = file.metadata().context("无法检查附件")?;
    ensure!(opened.is_file(), "附件必须是普通文件");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            opened.file_attributes()
                & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                == 0,
            "不读取 Windows 重解析点附件"
        );
    }
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .context("无法读取附件")?;
    ensure!(bytes.len() <= max, "附件读取时超过限制");
    Ok(bytes)
}
fn prepare_path(
    path: PathBuf,
    target: Option<&crate::file_actions::Target>,
    batch: &mut PreparedBatch,
    message: &str,
    limit: usize,
) -> Result<()> {
    let read = |max| {
        if let Some(target) = target {
            target.read_bounded(max)
        } else {
            read_file(&path, max)
        }
    };
    let label = safe_label(&path)?;
    let format = format_for_path(&path);
    let metadata = if let Some(target) = target {
        target.metadata()?
    } else {
        path.metadata().context("无法读取附件信息")?
    };
    ensure!(
        metadata.is_file(),
        "附件必须是普通文件；文件夹请使用 @ 引用"
    );
    let size = metadata.len();
    if format.is_none() && size > limit as u64 {
        batch.references.push(ReferenceOffer {
            path,
            label,
            bytes: size,
        });
        return Ok(());
    }
    if let Some(format) = format {
        let bytes = read(MAX_SOURCE_BYTES)?;
        prepare_image(label, "文件", bytes, format, batch, message, limit)?;
    } else {
        let bytes = read(limit)?;
        let item = Attachment::text(label.clone(), "文件", bytes)?;
        let mut proposed = batch.files.clone();
        if push(&mut proposed, item, limit).is_err()
            || frame_usage(message, &proposed, "followUp") > limit
        {
            batch.references.push(ReferenceOffer {
                path,
                label,
                bytes: size,
            });
        } else {
            batch.files = proposed;
        }
    }

    Ok(())
}

/// Runs only on the single Studio attachment import job. References are merely
/// suggestions; the chat layer validates project containment again before use.
pub fn prepare_batch(
    sources: Vec<Source>,
    existing: Vec<Attachment>,
    message: &str,
    frame_limit: usize,
) -> PreparedBatch {
    let mut batch = PreparedBatch::new(existing);
    let limit = frame_limit.min(MAX_INBOUND_FRAME);
    for source in sources {
        let result = (|| -> Result<()> {
            match source {
                Source::File(path) => prepare_path(path, None, &mut batch, message, limit)?,
                Source::ProjectFile(target) => prepare_path(
                    target.path().to_owned(),
                    Some(&target),
                    &mut batch,
                    message,
                    limit,
                )?,
                Source::Clipboard(image) => {
                    let format = image.format;
                    let ext = match format {
                        ImageFormat::Png => "png",
                        ImageFormat::Jpeg => "jpg",
                        ImageFormat::Webp => "webp",
                        _ => anyhow::bail!("剪贴板图片仅支持 PNG、JPEG、WebP"),
                    };
                    prepare_image(
                        format!("剪贴板图片.{ext}"),
                        "剪贴板",
                        image.bytes,
                        format,
                        &mut batch,
                        message,
                        limit,
                    )?;
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            batch.errors.push(format!("{e:#}"));
        }
    }
    batch
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_tree_attachment_uses_checked_same_file_handle() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        let rel = Path::new("draft.txt");
        std::fs::write(root.join(rel), "selected disk text").unwrap();
        let target = crate::file_actions::Target::capture(&root, rel, false).unwrap();
        let batch = prepare_batch(
            vec![Source::ProjectFile(target.clone())],
            vec![],
            "draft",
            MAX_INBOUND_FRAME,
        );
        assert!(batch.errors.is_empty());
        assert_eq!(batch.files.len(), 1);
        assert_eq!(
            batch.files[0].text_preview().as_deref(),
            Some("selected disk text")
        );
        std::fs::rename(root.join(rel), root.join("old.txt")).unwrap();
        std::fs::write(root.join(rel), "replacement must not attach").unwrap();
        let batch = prepare_batch(
            vec![Source::ProjectFile(target)],
            vec![],
            "draft",
            MAX_INBOUND_FRAME,
        );
        assert_eq!(batch.files.len(), 0);
        assert!(!batch.errors.is_empty());
    }
    #[cfg(unix)]
    #[test]
    fn project_tree_attachment_refuses_replaced_symlink_outside_project() {
        use std::os::unix::fs::symlink;
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        let rel = Path::new("file.txt");
        std::fs::write(root.join(rel), "selected").unwrap();
        std::fs::write(outside.path().join("secret.txt"), "fixture outside project").unwrap();
        let target = crate::file_actions::Target::capture(&root, rel, false).unwrap();
        std::fs::remove_file(root.join(rel)).unwrap();
        symlink(outside.path().join("secret.txt"), root.join(rel)).unwrap();
        let batch = prepare_batch(
            vec![Source::ProjectFile(target)],
            vec![],
            "draft",
            MAX_INBOUND_FRAME,
        );
        assert!(batch.files.is_empty() && !batch.errors.is_empty());
    }
    fn noise_png() -> Vec<u8> {
        // Deterministic synthetic RGB image; no external data.
        let mut state = 0x12345678u32;
        let img = image::RgbImage::from_fn(800, 800, |_, _| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            image::Rgb([state as u8, (state >> 8) as u8, (state >> 16) as u8])
        });
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }
    #[test]
    fn exact_json_budget_includes_escaping_base64_and_request_headroom() {
        let text = Attachment::text(
            "report \"例\".txt".into(),
            "文件",
            "你好\n\\\"\t".as_bytes().to_vec(),
        )
        .unwrap();
        let mut files = vec![text];
        let bmp = image::DynamicImage::new_rgb8(8, 8);
        let mut out = Cursor::new(Vec::new());
        bmp.write_to(&mut out, image::ImageFormat::Png).unwrap();
        let picture = Attachment::image(
            "preview.png".into(),
            "文件",
            out.into_inner(),
            ImageFormat::Png,
            &bmp,
        )
        .unwrap();
        files.push(picture);
        let prompt = "body 👋\n\t\"\\";
        let v = payload_mode(prompt, &files, "followUp", MAX_INBOUND_FRAME).unwrap();
        assert_eq!(
            frame_usage(prompt, &files, "followUp"),
            serde_json::to_vec(&v).unwrap().len() + REQUEST_HEADROOM
        );
        assert!(
            payload_mode(
                prompt,
                &files,
                "followUp",
                frame_usage(prompt, &files, "followUp") - 1
            )
            .is_err()
        );
        assert!(v["message"].as_str().unwrap().contains("你好"));
    }
    #[test]
    fn large_image_only_creates_explicit_preview_proposal() {
        let bytes = noise_png();
        assert!(bytes.len() > MAX_INBOUND_FRAME);
        let batch = prepare_batch(
            vec![Source::Clipboard(Image::from_bytes(
                ImageFormat::Png,
                bytes.clone(),
            ))],
            vec![],
            "look",
            MAX_INBOUND_FRAME,
        );
        assert!(batch.errors.is_empty(), "{:?}", batch.errors);
        assert!(batch.files.is_empty(), "must not silently compress/add");
        assert_eq!(batch.compression.len(), 1);
        let candidate = batch.compression[0].clone();
        let info = candidate.compressed.as_ref().unwrap();
        assert_eq!(info.original_bytes, bytes.len());
        assert_eq!(info.original_dimensions, (800, 800));
        assert_ne!(candidate.bytes.as_ref(), bytes.as_slice());
        let prepared =
            payload_mode("look", &[candidate.clone()], "followUp", MAX_INBOUND_FRAME).unwrap();
        assert_eq!(
            prepared["images"][0]["data"],
            STANDARD.encode(&candidate.bytes)
        );
        assert!(
            decode(
                &candidate.bytes,
                match candidate.mime {
                    Some("image/png") => ImageFormat::Png,
                    Some("image/jpeg") => ImageFormat::Jpeg,
                    _ => panic!("unknown"),
                }
            )
            .is_ok()
        );
        assert!(candidate.preview.is_some());
    }
    #[test]
    fn text_uses_actual_encoded_budget_and_large_file_offers_reference() {
        let d = tempfile::tempdir().unwrap();
        let medium = d.path().join("medium.txt");
        std::fs::write(&medium, vec![b'a'; 800_000]).unwrap();
        let huge = d.path().join("huge.txt");
        std::fs::write(&huge, vec![b'a'; 1_100_000]).unwrap();
        let escapes = d.path().join("escape.txt");
        std::fs::write(&escapes, vec![b'\\'; 600_000]).unwrap();
        let batch = prepare_batch(
            vec![
                Source::File(medium.clone()),
                Source::File(huge.clone()),
                Source::File(escapes.clone()),
            ],
            vec![],
            "check",
            MAX_INBOUND_FRAME,
        );
        assert!(batch.errors.is_empty(), "{:?}", batch.errors);
        assert_eq!(batch.files.len(), 1);
        assert_eq!(batch.references.len(), 2);
        std::fs::write(&medium, "after selection").unwrap();
        let v = payload_mode("check", &batch.files, "followUp", MAX_INBOUND_FRAME).unwrap();
        assert!(
            v["message"]
                .as_str()
                .unwrap()
                .ends_with(&"a".repeat(800_000))
        );
        assert!(
            !v["message"]
                .as_str()
                .unwrap()
                .contains(d.path().to_str().unwrap())
        );
    }
    #[test]
    fn reject_corruption_and_unsupported_formats() {
        let batch = prepare_batch(
            vec![
                Source::Clipboard(Image::from_bytes(ImageFormat::Png, vec![1, 2, 3])),
                Source::Clipboard(Image::from_bytes(ImageFormat::Gif, vec![4, 5])),
            ],
            vec![],
            "",
            MAX_INBOUND_FRAME,
        );
        assert_eq!(batch.errors.len(), 2);
        assert!(batch.files.is_empty());
        assert!(batch.compression.is_empty());
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::new_luma8(5000, 2500)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        assert!(decode(bytes.get_ref(), ImageFormat::Png).is_err());
    }
}
