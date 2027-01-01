//! Explicit draft attachments: bounded in-memory copies, never temporary files.
//! The bytes in the preview and in the eventual RPC message are identical.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{ClipboardEntry, ClipboardItem, Image, ImageFormat};
use serde_json::{Value, json};
use std::{
    io::{Cursor, Read},
    path::Path,
    sync::Arc,
};

pub const ATTACHMENT_LIMIT: usize = 680_000;
pub const ATTACHMENT_COUNT: usize = 16;
// Leave headroom for base64, escaping, and the request ID added by Agent::send.
pub const PROMPT_WIRE_LIMIT: usize = 999_000;
pub const ALL_DRAFT_BYTES: usize = 8_000_000;
pub const ALL_DRAFT_ITEMS: usize = 64;
const MAX_PIXELS: u64 = 12_000_000;
const MAX_SIDE: u32 = 8_192;

#[derive(Clone)]
pub struct Attachment {
    pub id: String,
    pub label: String,
    pub source: &'static str,
    bytes: Arc<[u8]>,
    mime: Option<&'static str>,
    pub preview: Option<Arc<Image>>,
    pub dimensions: Option<(u32, u32)>,
}
impl Attachment {
    pub fn len(&self) -> usize {
        self.bytes.len()
    }
    pub fn memory(&self) -> usize {
        // Account for the original, encoded thumbnail and its bounded RGBA decode.
        self.len()
            + self
                .preview
                .as_ref()
                .map_or(0, |p| p.bytes.len() + 96 * 96 * 4)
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
        format!("{} · {}", self.source, self.label)
    }
    pub fn duplicate(&self, other: &Self) -> bool {
        self.label == other.label
            && self.source == other.source
            && self.mime == other.mime
            && self.bytes == other.bytes
    }
    pub fn file(path: &Path, left: usize) -> Result<Self> {
        let label = path
            .file_name()
            .context("请选择普通文件")?
            .to_string_lossy()
            .chars()
            .filter(|c| !c.is_control())
            .take(180)
            .collect::<String>();
        ensure!(!label.is_empty(), "附件名称无效");
        let canonical = path.canonicalize().context("附件不存在或无法访问")?;
        let meta = canonical.metadata().context("无法读取附件信息")?;
        ensure!(meta.is_file(), "附件必须是普通文件；文件夹请使用 @ 引用");
        ensure!(
            meta.len() < left as u64,
            "附件合计请小于 680 KB；大文件可使用 @ 引用"
        );
        let file = std::fs::File::open(&canonical).context("无法打开附件")?;
        ensure!(
            file.metadata().context("无法检查附件")?.is_file(),
            "附件必须是普通文件"
        );
        let mut bytes = Vec::new();
        file.take(left as u64)
            .read_to_end(&mut bytes)
            .context("无法读取附件")?;
        ensure!(bytes.len() < left, "附件合计请小于 680 KB");
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let format = match ext.as_str() {
            "png" => Some(ImageFormat::Png),
            "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
            "webp" => Some(ImageFormat::Webp),
            _ => None,
        };
        Self::from_bytes(label, "文件", bytes, format)
    }
    pub fn clipboard(image: Image, left: usize) -> Result<Self> {
        ensure!(
            image.bytes.len() < left,
            "剪贴板图片过大；附件合计请小于 680 KB"
        );
        let ext = match image.format {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Webp => "webp",
            _ => anyhow::bail!("剪贴板图片仅支持 PNG、JPEG、WebP；请转换后重新复制"),
        };
        Self::from_bytes(
            format!("剪贴板图片.{ext}"),
            "剪贴板",
            image.bytes,
            Some(image.format),
        )
    }
    fn from_bytes(
        label: String,
        source: &'static str,
        bytes: Vec<u8>,
        format: Option<ImageFormat>,
    ) -> Result<Self> {
        ensure!(
            !bytes.is_empty() && bytes.len() < ATTACHMENT_LIMIT,
            "附件为空或过大"
        );
        let (mime, preview, dimensions) = if let Some(format) = format {
            let decoded_format = match format {
                ImageFormat::Png => image::ImageFormat::Png,
                ImageFormat::Jpeg => image::ImageFormat::Jpeg,
                ImageFormat::Webp => image::ImageFormat::WebP,
                _ => anyhow::bail!("不支持的图片格式"),
            };
            ensure!(
                image::guess_format(&bytes).ok() == Some(decoded_format),
                "图片格式与实际内容不一致"
            );
            let reader = || {
                let mut r = image::ImageReader::with_format(Cursor::new(&bytes), decoded_format);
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
                "图片尺寸过大（边长最多 8192，像素最多 1200 万）"
            );
            let decoded = reader().decode().context("图片无法完整解码")?;
            // Decode once, and let GPUI load only the small thumbnail, not unbounded original pixels.
            let thumbnail = decoded.thumbnail(96, 96);
            let mut png = Cursor::new(Vec::new());
            thumbnail
                .write_to(&mut png, image::ImageFormat::Png)
                .context("无法生成图片预览")?;
            (
                Some(format.mime_type()),
                Some(Arc::new(Image::from_bytes(
                    ImageFormat::Png,
                    png.into_inner(),
                ))),
                Some((w, h)),
            )
        } else {
            let text = std::str::from_utf8(&bytes)
                .context("附件必须是 UTF-8 文本，或 PNG、JPEG、WebP 图片")?;
            ensure!(!text.contains('\0'), "不支持二进制附件");
            (None, None, None)
        };
        Ok(Self {
            id: uuid::Uuid::new_v4().to_string(),
            label,
            source,
            bytes: bytes.into(),
            mime,
            preview,
            dimensions,
        })
    }
}

/// Explicit clipboard-image gesture. Mixed clipboard data is handled as text
/// unless the user presses the dedicated image button.
pub fn contains_image(item: &ClipboardItem) -> bool {
    item.entries()
        .iter()
        .any(|e| matches!(e, ClipboardEntry::Image(_)))
}
pub fn remaining(files: &[Attachment]) -> usize {
    ATTACHMENT_LIMIT.saturating_sub(files.iter().map(Attachment::len).sum())
}
pub fn push(files: &mut Vec<Attachment>, item: Attachment) -> Result<()> {
    if files.iter().any(|f| f.duplicate(&item)) {
        return Ok(());
    }
    ensure!(
        files.len() < ATTACHMENT_COUNT,
        "一次最多添加 {ATTACHMENT_COUNT} 个附件"
    );
    ensure!(item.len() < remaining(files), "附件合计请小于 680 KB");
    files.push(item);
    Ok(())
}
pub fn payload_mode(message: &str, files: &[Attachment], mode: &str) -> Result<Value> {
    ensure!(
        files.len() <= ATTACHMENT_COUNT && remaining(files) > 0,
        "附件数量或体积超过限制"
    );
    ensure!(message.len() < PROMPT_WIRE_LIMIT, "消息过长，请拆分后发送");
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
        serde_json::to_vec(&v)?.len() < PROMPT_WIRE_LIMIT,
        "消息与附件编码后的总长度过大，请减少附件"
    );
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png() -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(3, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }
    #[test]
    fn explicit_bytes_preview_and_wire_are_identical() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("note.txt");
        std::fs::write(&f, "你好").unwrap();
        let mut files = vec![Attachment::file(&f, ATTACHMENT_LIMIT).unwrap()];
        std::fs::write(&f, "changed after selection").unwrap();
        let bytes = png();
        push(
            &mut files,
            Attachment::clipboard(
                Image::from_bytes(ImageFormat::Png, bytes.clone()),
                ATTACHMENT_LIMIT,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(files[1].dimensions, Some((3, 2)));
        assert!(files[1].preview.is_some());
        let v = payload_mode("read", &files, "followUp").unwrap();
        assert!(v["message"].as_str().unwrap().ends_with("你好"));
        assert!(
            !v["message"]
                .as_str()
                .unwrap()
                .contains(dir.path().to_str().unwrap())
        );
        assert_eq!(v["images"][0]["data"], STANDARD.encode(bytes));
        assert_eq!(v["images"][0]["mimeType"], "image/png");
    }
    #[test]
    fn reject_corrupt_unknown_and_oversize() {
        for format in [ImageFormat::Png, ImageFormat::Gif] {
            assert!(
                Attachment::clipboard(Image::from_bytes(format, vec![1, 2, 3]), ATTACHMENT_LIMIT)
                    .is_err()
            );
        }
        assert!(
            Attachment::clipboard(
                Image::from_bytes(ImageFormat::Png, vec![0; ATTACHMENT_LIMIT]),
                ATTACHMENT_LIMIT
            )
            .is_err()
        );
        let dir = tempfile::tempdir().unwrap();
        assert!(Attachment::file(dir.path(), ATTACHMENT_LIMIT).is_err());
        let f = dir.path().join("too-long.txt");
        std::fs::write(&f, vec![0; ATTACHMENT_LIMIT]).unwrap();
        assert!(Attachment::file(&f, ATTACHMENT_LIMIT).is_err());
        // An oversized solid-color image compresses below the encoded-byte limit.
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::new_luma8(5000, 2500)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        assert!(bytes.get_ref().len() < ATTACHMENT_LIMIT);
        assert!(
            Attachment::clipboard(
                Image::from_bytes(ImageFormat::Png, bytes.into_inner()),
                ATTACHMENT_LIMIT
            )
            .is_err()
        );
    }
    #[test]
    fn wire_expansion_is_checked_and_duplicates_are_not_added() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("slashes.txt");
        std::fs::write(&f, "\\\\\\\"".repeat(190_000)).unwrap();
        // 3 bytes each, then escaping expands the JSON beyond the frame limit.
        let item = Attachment::file(&f, ATTACHMENT_LIMIT).unwrap();
        let mut files = vec![item.clone()];
        push(&mut files, item).unwrap();
        assert_eq!(files.len(), 1);
        assert!(payload_mode("read", &files, "followUp").is_err());
        assert_eq!(
            payload_mode("hello", &[], "steer").unwrap()["streamingBehavior"],
            "steer"
        );
    }
}
