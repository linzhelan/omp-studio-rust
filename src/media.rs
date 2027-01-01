//! Local-only images carried by OMP's authenticated RPC transport.
//! Only a bounded background worker decodes untrusted bytes. No URI or path resolution.
use anyhow::{Context as _, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    time::Duration,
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
// Reserve the worst-case encoded + decoded thumbnail, including PNG overhead.
const THUMB_RESERVE: usize = THUMB_WIDTH as usize * THUMB_HEIGHT as usize * 8 + 8192;
const WORK_QUEUE: usize = HISTORY_IMAGES + 2;
static REVISION: AtomicU64 = AtomicU64::new(0);
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InlineImage(Arc<ImagePayload>);
#[derive(Serialize, Deserialize)]
struct ImagePayload {
    mime_type: String,
    data: Arc<str>,
    #[serde(skip)]
    status: Mutex<DecodeState>,
}
#[derive(Clone, Default)]
enum DecodeState {
    #[default]
    Unscheduled,
    Loading,
    Ready {
        preview: Arc<Image>,
        dimensions: (u32, u32),
    },
    Failed,
}
impl ImagePayload {
    fn status(&self) -> DecodeState {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    fn set_status(&self, state: DecodeState) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = state;
    }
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
        let bytes = STANDARD
            .decode(self.data.as_bytes())
            .context("无效图片编码")?;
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
type ViewerState = Mutex<DecodeState>;
enum Job {
    Thumb(Weak<ImagePayload>),
    Viewer(Weak<ImagePayload>, Weak<ViewerState>),
}
/// A single worker bounds full decode concurrency (including the enlarged view).
/// Queue entries are Weak references: cancel deleted/replaced previews without
/// retaining their raw bytes. No work waits on the UI thread.
fn enqueue(job: Job) -> Result<()> {
    static WORKER: OnceLock<Option<SyncSender<Job>>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = sync_channel(WORK_QUEUE);
        let thread = std::thread::Builder::new()
            .name("studio-media".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Thumb(payload) => {
                            if let Some(payload) = payload.upgrade() {
                                let state = decode_preview(&payload, THUMB_WIDTH, THUMB_HEIGHT);
                                payload.set_status(state);
                                REVISION.fetch_add(1, Ordering::Release);
                            }
                        }
                        Job::Viewer(payload, target) => {
                            if let (Some(payload), Some(target)) =
                                (payload.upgrade(), target.upgrade())
                            {
                                let result = decode_preview(&payload, 1400, 1000);
                                *target.lock().unwrap_or_else(|e| e.into_inner()) = result;
                            }
                        }
                    }
                }
            });
        thread.ok().map(|_| tx)
    });
    worker
        .as_ref()
        .context("图片后台线程不可用")?
        .try_send(job)
        .map_err(|_| anyhow::anyhow!("图片后台队列繁忙，请稍后重试"))
}
fn decode_preview(payload: &ImagePayload, w: u32, h: u32) -> DecodeState {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let decoded = payload.decode()?;
        let dimensions = (decoded.width(), decoded.height());
        let preview = preview_png(&decoded, w, h)?;
        Ok::<_, anyhow::Error>(DecodeState::Ready {
            preview,
            dimensions,
        })
    }));
    match result {
        Ok(Ok(state)) => state,
        _ => DecodeState::Failed,
    }
}

/// Reserve proactively before scheduling decoded pixels. The same budget covers
/// persisted and temporary streaming images across sessions.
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
        self.count > 0
            && encoded > 0
            && encoded <= ENCODED_BYTES
            && encoded.saturating_add(THUMB_RESERVE) <= self.bytes
    }
}
impl InlineImage {
    fn memory(&self) -> usize {
        self.0.data.len().saturating_add(THUMB_RESERVE)
    }
    fn schedule(&self, budget: &mut Budget) -> Result<()> {
        ensure!(
            budget.can_decode(self.0.data.len()),
            "图片过大或本地图片预算不足"
        );
        self.0.format()?;
        ensure!(budget.account(self), "图片预算不足");
        self.0.set_status(DecodeState::Loading);
        if let Err(e) = enqueue(Job::Thumb(Arc::downgrade(&self.0))) {
            self.0.set_status(DecodeState::Failed);
            budget.refund(self);
            return Err(e);
        }
        Ok(())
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
        let img = Self(Arc::new(ImagePayload {
            mime_type: mime.into(),
            data: data.into(),
            status: Mutex::default(),
        }));
        img.schedule(budget)?;
        Ok(img)
    }
    pub fn matches(&self, block: &Value) -> bool {
        block["type"] == "image"
            && block["mimeType"].as_str() == Some(self.0.mime_type.as_str())
            && block["data"].as_str() == Some(self.0.data.as_ref())
    }
    pub fn failed(&self) -> bool {
        matches!(self.0.status(), DecodeState::Failed)
    }
}
pub fn collect(content: &Value, budget: &mut Budget) -> (Vec<InlineImage>, usize) {
    collect_reusing(content, budget, Vec::new())
}
pub fn collect_reusing(
    content: &Value,
    budget: &mut Budget,
    mut previous: Vec<InlineImage>,
) -> (Vec<InlineImage>, usize) {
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
        if let Some(i) = previous.iter().position(|image| image.matches(block)) {
            let img = previous.swap_remove(i);
            if !img.failed() && budget.account(&img) {
                images.push(img);
            } else {
                skipped = skipped.saturating_add(1);
            }
        } else {
            match InlineImage::from_block(block, budget) {
                Ok(img) => images.push(img),
                Err(_) => skipped = skipped.saturating_add(1),
            }
        }
    }
    (images, skipped)
}
/// Schedule bounded revalidation on disk; raw persisted bytes cannot render
/// until a worker verifies them. Failed payloads are purged by Studio::poll.
pub fn restore(images: &mut Vec<InlineImage>, budget: &mut Budget) -> usize {
    let old = images.len();
    images.truncate(MAX_MESSAGE_IMAGES);
    images.retain(|img| img.schedule(budget).is_ok());
    old.saturating_sub(images.len())
}

/// GPUI-component TextView can resolve image or HTML sources itself. Keep the
/// Markdown AST's text, links, code and tables; replace only automatic media
/// and raw HTML with a notice, before handing content to TextView.
// Transcript rendering may be refreshed for every streamed delta. Cache only
// small immutable sanitized bodies, so unchanged visible messages don't
// reparse the Markdown AST on every update. This never resolves an image URL.
pub fn safe_markdown(source: &str) -> String {
    // The same GFM parser requires literal ![ or < for image/HTML nodes.
    // Most replies contain neither: avoid a second full parse on caret redraws.
    if !source.contains("![") && !source.contains('<') {
        return source.to_owned();
    }
    const CACHE_BYTES: usize = 2 * 1024 * 1024;
    const CACHE_ITEMS: usize = 128;
    const CACHE_INPUT: usize = 32 * 1024;
    type Entry = (u64, String, String);
    type Cache = (usize, VecDeque<Entry>);
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    if source.len() > CACHE_INPUT {
        return sanitize_markdown(source);
    }
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    let key = hasher.finish();
    let cache = CACHE.get_or_init(|| Mutex::new((0, VecDeque::new())));
    {
        let mut state = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = state
            .1
            .iter()
            .position(|(h, raw, _)| *h == key && raw == source)
        {
            if let Some(entry) = state.1.remove(index) {
                let result = entry.2.clone();
                state.1.push_back(entry);
                return result;
            }
        }
    }
    let result = sanitize_markdown(source);
    let cost = source.len() + result.len();
    if cost <= CACHE_BYTES {
        let mut state = cache.lock().unwrap_or_else(|e| e.into_inner());
        while state.1.len() >= CACHE_ITEMS || state.0.saturating_add(cost) > CACHE_BYTES {
            if let Some((_, raw, safe)) = state.1.pop_front() {
                state.0 = state.0.saturating_sub(raw.len() + safe.len());
            } else {
                break;
            }
        }
        state.0 += cost;
        state.1.push_back((key, source.to_owned(), result.clone()));
    }
    result
}
fn sanitize_markdown(source: &str) -> String {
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
    _image: InlineImage,
    state: Arc<ViewerState>,
    dimensions: (u32, u32),
}
impl Render for Viewer {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut body = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x1b1f27))
            .p_4()
            .gap_2()
            .child(div().text_color(white()).child(format!(
                "图片预览 · 原始 {}×{} · 适屏显示",
                self.dimensions.0, self.dimensions.1
            )));
        body = match state {
            DecodeState::Ready { preview, .. } => body.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(img(preview).size_full().object_fit(ObjectFit::Contain)),
            ),
            DecodeState::Failed => body.child(
                div()
                    .text_color(white())
                    .child("无法放大预览（图片损坏或后台忙），请关闭后重试。"),
            ),
            _ => body.child(div().text_color(white()).child("正在后台生成适屏预览…")),
        };
        body
    }
}
fn open_viewer(image: InlineImage, cx: &mut App) {
    let DecodeState::Ready { dimensions, .. } = image.0.status() else {
        return;
    };
    if VIEWER_OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    let guard = PreviewGuard;
    let state = Arc::new(Mutex::new(DecodeState::Loading));
    if enqueue(Job::Viewer(
        Arc::downgrade(&image.0),
        Arc::downgrade(&state),
    ))
    .is_err()
    {
        *state.lock().unwrap_or_else(|e| e.into_inner()) = DecodeState::Failed;
    }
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
            cx.new(|cx: &mut Context<Viewer>| {
                cx.spawn(async move |this, cx| {
                    loop {
                        Timer::after(Duration::from_millis(75)).await;
                        match this.update(cx, |viewer, cx| {
                            let pending = matches!(
                                *viewer.state.lock().unwrap_or_else(|e| e.into_inner()),
                                DecodeState::Loading
                            );
                            if !pending {
                                cx.notify();
                            }
                            pending
                        }) {
                            Ok(true) => {}
                            _ => break,
                        }
                    }
                })
                .detach();
                Viewer {
                    _guard: guard,
                    _image: image,
                    state,
                    dimensions,
                }
            })
        },
    );
}
pub fn strip<'a>(
    id: &str,
    images: impl IntoIterator<Item = &'a InlineImage>,
    omitted: usize,
) -> Div {
    let mut panel = div().flex().flex_col().gap_1();
    let mut row = div().flex().flex_wrap().gap_2();
    for (n, image) in images.into_iter().enumerate() {
        match image.0.status() {
            DecodeState::Ready {
                preview,
                dimensions,
            } => {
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
                        .child(
                            div()
                                .text_xs()
                                .child(format!("{}×{} · 点击放大", dimensions.0, dimensions.1)),
                        )
                        .on_click(move |_, _, cx| open_viewer(target.clone(), cx)),
                );
            }
            DecodeState::Failed => {
                row = row.child(div().p_2().text_xs().child("图片校验失败 · 未显示"))
            }
            _ => row = row.child(div().p_2().text_xs().child("正在后台校验图片…")),
        }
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
    use super::{
        Budget, DecodeState, InlineImage, MAX_MESSAGE_IMAGES, collect, collect_reusing, restore,
        safe_markdown,
    };
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::Value;
    use serde_json::json;
    use std::{io::Cursor, sync::Arc, time::Duration};
    fn png_block() -> Value {
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(9, 7)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(png.into_inner())})
    }
    fn wait(image: &InlineImage) -> DecodeState {
        let start = std::time::Instant::now();
        loop {
            let status = image.0.status();
            if matches!(status, DecodeState::Ready { .. } | DecodeState::Failed) {
                return status;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "background media worker timed out"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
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
        assert!(matches!(
            wait(&images[0]),
            DecodeState::Ready {
                dimensions: (9, 7),
                ..
            }
        ));
        images = serde_json::from_str(&serde_json::to_string(&images).unwrap()).unwrap();
        assert!(matches!(images[0].0.status(), DecodeState::Unscheduled));
        assert_eq!(restore(&mut images, &mut Budget::default()), 0);
        assert!(matches!(
            wait(&images[0]),
            DecodeState::Ready {
                dimensions: (9, 7),
                ..
            }
        ));
        assert!(
            InlineImage::from_block(
                &json!({"type":"image","mimeType":"image/svg+xml","data":"dGVzdA=="}),
                &mut budget
            )
            .is_err()
        );
    }
    #[test]
    fn budget_and_invalid_payload_are_bounded() {
        let b = png_block();
        let (images, skipped) = collect(&Value::Array(vec![b.clone(); 12]), &mut Budget::default());
        assert_eq!(images.len(), MAX_MESSAGE_IMAGES);
        assert_eq!(skipped, 4);
        assert!(InlineImage::from_block(&b, &mut Budget { bytes: 1, count: 1 }).is_err());
        let mut bad = b;
        bad["mimeType"] = json!("image/jpeg");
        let bad = InlineImage::from_block(&bad, &mut Budget::default()).unwrap();
        assert!(matches!(wait(&bad), DecodeState::Failed));
    }
    #[test]
    fn final_frame_reuses_streaming_image_state() {
        let b = png_block();
        let mut budget = Budget::default();
        let img = InlineImage::from_block(&b, &mut budget).unwrap();
        budget.refund(&img);
        let (images, skipped) = collect_reusing(&json!([b]), &mut budget, vec![img.clone()]);
        assert_eq!(skipped, 0);
        assert!(Arc::ptr_eq(&img.0, &images[0].0));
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
