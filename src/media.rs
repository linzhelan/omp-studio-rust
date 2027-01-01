//! Local-only images carried by OMP's authenticated RPC transport.
//! No URI resolution, local path lookup, HTTP, or external image loader is used.
use anyhow::{Context as _, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const IMAGE_BYTES: usize = 1_024_000;
const ENCODED_BYTES: usize = ((IMAGE_BYTES + 2) / 3) * 4;
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u64 = 12_000_000;
const THUMB_WIDTH: u32 = 224;
const THUMB_HEIGHT: u32 = 160;
pub const MAX_MESSAGE_IMAGES: usize = 8;
const HISTORY_IMAGES: usize = 96;
const HISTORY_BYTES: usize = 16_000_000;

#[derive(Clone, Serialize, Deserialize)]
pub struct InlineImage {
    mime_type: String,
    data: Arc<str>,
    #[serde(skip)]
    preview: Option<Arc<Image>>,
    #[serde(skip)]
    dimensions: (u32, u32),
}

/// Counts compressed originals, encoded previews and their decoded pixel memory.
/// The same budget covers persisted and temporary streaming images across sessions.
#[derive(Clone, Debug)]
pub struct Budget {
    bytes: usize,
    count: usize,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            bytes: HISTORY_BYTES,
            count: HISTORY_IMAGES,
        }
    }
}
impl Budget {
    pub fn account(&mut self, image: &InlineImage) -> bool {
        let cost = image.memory();
        if self.count == 0 || self.bytes < cost {
            return false;
        }
        self.bytes -= cost;
        self.count -= 1;
        true
    }
    pub fn refund(&mut self, image: &InlineImage) {
        self.bytes = self.bytes.saturating_add(image.memory()).min(HISTORY_BYTES);
        self.count = self.count.saturating_add(1).min(HISTORY_IMAGES);
    }
    fn can_decode(&self, encoded: usize) -> bool {
        self.count > 0 && encoded <= ENCODED_BYTES && encoded <= self.bytes
    }
}

impl InlineImage {
    fn format(&self) -> Result<image::ImageFormat> {
        match self.mime_type.as_str() {
            "image/png" => Ok(image::ImageFormat::Png),
            "image/jpeg" => Ok(image::ImageFormat::Jpeg),
            "image/webp" => Ok(image::ImageFormat::WebP),
            _ => anyhow::bail!("不支持的图片格式"),
        }
    }
    fn decode(&self) -> Result<image::DynamicImage> {
        ensure!(
            !self.data.is_empty() && self.data.len() <= ENCODED_BYTES,
            "图片编码过大"
        );
        let format = self.format()?;
        let bytes = STANDARD.decode(self.data.as_bytes()).context("无效图片编码")?;
        ensure!(
            !bytes.is_empty() && bytes.len() <= IMAGE_BYTES,
            "图片体积超过限制"
        );
        ensure!(
            image::guess_format(&bytes).ok() == Some(format),
            "图片格式不匹配"
        );
        let reader = || {
            let mut r = image::ImageReader::with_format(Cursor::new(&bytes), format);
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
            "图片尺寸过大"
        );
        reader().decode().context("图片无法解码")
    }
    fn preview_png(decoded: &image::DynamicImage, w: u32, h: u32) -> Result<Arc<Image>> {
        let mut out = Cursor::new(Vec::new());
        decoded
            .thumbnail(w, h)
            .write_to(&mut out, image::ImageFormat::Png)?;
        Ok(Arc::new(Image::from_bytes(
            ImageFormat::Png,
            out.into_inner(),
        )))
    }
    fn validate(&mut self, budget: &mut Budget) -> Result<()> {
        ensure!(budget.can_decode(self.data.len()), "本地图片预算不足");
        let decoded = self.decode()?;
        self.dimensions = (decoded.width(), decoded.height());
        self.preview = Some(Self::preview_png(&decoded, THUMB_WIDTH, THUMB_HEIGHT)?);
        ensure!(budget.account(self), "本地图片预算不足");
        Ok(())
    }
    fn memory(&self) -> usize {
        self.data.len()
            + self.preview.as_ref().map_or(0, |img| {
                img.bytes.len() + THUMB_WIDTH as usize * THUMB_HEIGHT as usize * 4
            })
    }
    pub fn from_block(block: &Value, budget: &mut Budget) -> Result<Self> {
        ensure!(block["type"] == "image", "非图像内容");
        let data = block["data"].as_str().context("没有内嵌图片数据")?;
        ensure!(budget.can_decode(data.len()), "图片过大或预算不足");
        let mime = block["mimeType"].as_str().context("未报告图片类型")?;
        ensure!(
            matches!(mime, "image/png" | "image/jpeg" | "image/webp"),
            "不支持的图片类型"
        );
        let mut img = Self {
            mime_type: mime.into(),
            data: data.into(),
            preview: None,
            dimensions: (0, 0),
        };
        img.validate(budget)?;
        Ok(img)
    }
    pub fn matches(&self, block: &Value) -> bool {
        block["type"] == "image"
            && block["mimeType"].as_str() == Some(&self.mime_type)
            && block["data"].as_str() == Some(self.data.as_ref())
    }
}
pub fn collect(content: &Value, budget: &mut Budget) -> (Vec<InlineImage>, usize) {
    let mut images = Vec::new();
    let mut skipped = 0usize;
    for block in content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "image")
    {
        if images.len() >= MAX_MESSAGE_IMAGES {
            skipped = skipped.saturating_add(1);
            continue;
        }
        match InlineImage::from_block(block, budget) {
            Ok(img) => images.push(img),
            Err(_) => skipped = skipped.saturating_add(1),
        }
    }
    (images, skipped)
}
/// Revalidate on disk: no serialized dimensions, preview, or MIME are trusted.
pub fn restore(images: &mut Vec<InlineImage>, budget: &mut Budget) -> usize {
    let old = images.len();
    images.truncate(MAX_MESSAGE_IMAGES);
    images.retain_mut(|img| img.validate(budget).is_ok());
    old.saturating_sub(images.len())
}

/// GPUI-component TextView can resolve image or HTML sources itself. Keep the
/// Markdown AST's text, links, code and tables; replace only automatic media
/// and raw HTML with a notice, before handing content to TextView.
pub fn safe_markdown(source: &str) -> String {
    use markdown::mdast::Node;
    fn ranges(node: &Node, out: &mut Vec<(usize, usize, &'static str)>) {
        let notice = match node {
            Node::Image(_) | Node::ImageReference(_) => Some("（图片链接未自动加载）"),
            Node::Html(_) => Some("（原始 HTML 未自动渲染）"),
            _ => None,
        };
        if let Some(notice) = notice {
            if let Some(p) = node.position() {
                out.push((p.start.offset, p.end.offset, notice));
            }
            return;
        }
        if let Some(children) = node.children() {
            for child in children {
                ranges(child, out);
            }
        }
    }
    let Ok(ast) = markdown::to_mdast(source, &markdown::ParseOptions::gfm()) else {
        // Fall back to literal, non-resource syntax on parse failure.
        return source
            .replace('!', "&#33;")
            .replace('<', "&lt;")
            .replace('[', "&#91;");
    };
    let mut found = Vec::new();
    ranges(&ast, &mut found);
    let mut out = source.to_owned();
    found.sort_by_key(|range| std::cmp::Reverse(range.0));
    for (start, end, notice) in found {
        if start <= end
            && out.is_char_boundary(start)
            && out.is_char_boundary(end)
            && end <= out.len()
        {
            out.replace_range(start..end, notice);
        }
    }
    out
}

static VIEWER_OPEN: AtomicBool = AtomicBool::new(false);
struct PreviewGuard;
impl Drop for PreviewGuard {
    fn drop(&mut self) {
        VIEWER_OPEN.store(false, Ordering::Release);
    }
}
struct Viewer {
    _guard: PreviewGuard,
    picture: Arc<Image>,
    dimensions: (u32, u32),
}
impl Render for Viewer {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x1b1f27))
            .p_4()
            .gap_2()
            .child(div().text_color(white()).child(format!(
                "图片预览 · 原始 {}×{} · 适屏显示",
                self.dimensions.0, self.dimensions.1
            )))
            .child(
                div().flex_1().min_h_0().w_full().child(
                    img(self.picture.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                ),
            )
    }
}
fn open_viewer(image: InlineImage, cx: &mut App) {
    // One preview at a time; never multiply full-image decode buffers by clicks.
    if VIEWER_OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    let guard = PreviewGuard;
    if let Ok(picture) = image
        .decode()
        .and_then(|decoded| InlineImage::preview_png(&decoded, 1400, 1000))
    {
        let dimensions = image.dimensions;
        let bounds = Bounds::centered(None, size(px(960.), px(720.)), cx);
        let _ = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("OMP Studio · 图片预览".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |_, cx| {
                cx.new(|_| Viewer {
                    _guard: guard,
                    picture,
                    dimensions,
                })
            },
        );
    }
}
pub fn strip<'a>(
    id: &str,
    images: impl IntoIterator<Item = &'a InlineImage>,
    omitted: usize,
) -> Div {
    let mut panel = div().flex().flex_col().gap_1();
    let mut row = div().flex().flex_wrap().gap_2();
    for (n, image) in images.into_iter().enumerate() {
        let Some(preview) = image.preview.clone() else {
            continue;
        };
        let target = image.clone();
        row = row.child(
            div()
                .id(SharedString::from(format!("{id}-image-{n}")))
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap_1()
                .p_1()
                .rounded_md()
                .border_1()
                .border_color(rgb(0xd8e3f2))
                .child(
                    img(preview)
                        .w(px(THUMB_WIDTH as f32))
                        .h(px(THUMB_HEIGHT as f32))
                        .object_fit(ObjectFit::Contain),
                )
                .child(div().text_xs().child(format!(
                    "{}×{} · 点击放大",
                    image.dimensions.0, image.dimensions.1
                )))
                .on_click(move |_, _, cx| open_viewer(target.clone(), cx)),
        );
    }
    panel = panel.child(row);
    if omitted > 0 {
        panel = panel.child(div().text_xs().child(format!(
            "{omitted} 张图片未显示（无内嵌数据、格式不支持、损坏或超过本地图片预算）"
        )));
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    pub fn png_block() -> Value {
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(9, 7)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(png.into_inner())})
    }
    #[test]
    fn genuine_rpc_image_and_restore() {
        let b = png_block();
        let mut budget = Budget::default();
        let (mut images, skipped) = collect(
            &json!([b,{"type":"image","mimeType":"image/png","url":"https://example.invalid/image.png"}]),
            &mut budget,
        );
        assert_eq!(images.len(), 1);
        assert_eq!(skipped, 1);
        assert_eq!(images[0].dimensions, (9, 7));
        assert!(images[0].preview.is_some());
        images = serde_json::from_str(&serde_json::to_string(&images).unwrap()).unwrap();
        assert!(images[0].preview.is_none());
        assert_eq!(restore(&mut images, &mut Budget::default()), 0);
        assert!(images[0].preview.is_some());
        assert!(
            InlineImage::from_block(
                &json!({"type":"image","mimeType":"image/svg+xml","data":"dGVzdA=="}),
                &mut budget
            )
            .is_err()
        );
    }
    #[test]
    fn limit_and_invalid_payload() {
        let b = png_block();
        let (images, skipped) = collect(&Value::Array(vec![b.clone(); 12]), &mut Budget::default());
        assert_eq!(images.len(), MAX_MESSAGE_IMAGES);
        assert_eq!(skipped, 4);
        assert!(InlineImage::from_block(&b, &mut Budget { bytes: 1, count: 1 }).is_err());
        let mut bad = b;
        bad["mimeType"] = json!("image/jpeg");
        assert!(InlineImage::from_block(&bad, &mut Budget::default()).is_err());
    }
    #[test]
    fn markdown_does_not_load_documents_or_urls() {
        let source = "[normal](https://example.test)\n\n![remote](https://example.test/x.png)\n\n![local][picture]\n\n[picture]: /tmp/private.svg\n\n<img src=\"file:///tmp/private.png\">\n\n```markdown\n![code](https://example.test/code.png)\n```";
        let safe = safe_markdown(source);
        assert!(safe.contains("[normal](https://example.test)"));
        assert!(!safe.contains("![remote]"));
        assert!(!safe.contains("![local]"));
        assert!(!safe.contains("<img"));
        assert!(safe.contains("![code](https://example.test/code.png)"));
    }
}
