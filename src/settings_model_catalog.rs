//! Safe metadata projection of the pinned OMP v19.9.2 models JSON.
//! No complete native compat/config/credential objects are retained.
use anyhow::{Context, Result, ensure};
use serde_json::Value as V;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Configured,
    Catalog,
}
#[derive(Clone, Debug, PartialEq)]
enum Pricing {
    Unreported,
    Unknown,
    Included,
    Free,
    Variable,
    Fixed {
        input: Option<f64>,
        output: Option<f64>,
        cache_read: Option<f64>,
        cache_write: Option<f64>,
    },
}
#[derive(Clone, Debug)]
pub struct ModelRow {
    pub provider: String,
    pub id: String,
    // Exact native selector; a catalog row cannot override provider/id by
    // supplying a conflicting selector.
    pub selector: String,
    pub name: String,
    pub context_window: u64,
    pub max_tokens: u64,
    pub reasoning: bool,
    pub source: Source,
    input: Option<Vec<String>>,
    thinking: Option<Vec<String>>,
    pricing: Pricing,
}
fn identifier(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len()<=max && !value.starts_with('-')
        && !value.chars().any(|c| c.is_whitespace() || c.is_control()
            || matches!(c,'\u{061c}'|'\u{200b}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{2069}'|'\u{feff}'))
}
pub fn valid_model_id(id: &str) -> bool {
    identifier(id, 500)
}
fn valid_provider(provider: &str) -> bool {
    identifier(provider, 200)
        && provider
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn label(value: &str) -> String {
    value.chars().filter(|&c| !c.is_control()
        && !matches!(c,'\u{061c}'|'\u{200b}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{2069}'|'\u{feff}'))
        .take(180).collect()
}
const MODALITIES: &[&str] = &["text", "image", "audio", "video"];
const EFFORTS: &[&str] = &[
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
    "persistent",
];
fn enum_array(value: &V, allowed: &[&str]) -> Option<Vec<String>> {
    value.as_array().map(|rows| {
        allowed
            .iter()
            .filter(|item| rows.iter().any(|v| v.as_str() == Some(**item)))
            .map(|s| (*s).to_owned())
            .collect()
    })
}
fn finite_rate(v: &V) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite() && *n >= 0.)
}
fn price(value: &V) -> Pricing {
    let cost = &value["cost"];
    match value["pricingStatus"].as_str() {
        Some("fixed") => Pricing::Fixed {
            input: finite_rate(&cost["input"]),
            output: finite_rate(&cost["output"]),
            cache_read: finite_rate(&cost["cacheRead"]),
            cache_write: finite_rate(&cost["cacheWrite"]),
        },
        Some("free")
            if ["input", "output", "cacheRead", "cacheWrite"]
                .iter()
                .all(|k| finite_rate(&cost[*k]) == Some(0.)) =>
        {
            Pricing::Free
        }
        Some("included")
            if ["input", "output", "cacheRead", "cacheWrite"]
                .iter()
                .all(|k| finite_rate(&cost[*k]) == Some(0.)) =>
        {
            Pricing::Included
        }
        Some("variable") => Pricing::Variable,
        // Missing/unknown is not a free model even if all numeric legs are zero.
        _ => Pricing::Unknown,
    }
}
fn rate(n: Option<f64>) -> String {
    match n {
        Some(n) if n != 0. && n < 0.000001 => format!("{n:.3e}"),
        Some(n) => n.to_string(),
        None => "未提供".into(),
    }
}
fn limit(n: u64) -> String {
    if n == 0 {
        "未提供".into()
    } else {
        n.to_string()
    }
}
impl ModelRow {
    pub fn key(&self) -> String {
        self.selector.clone()
    }
    pub fn configured(
        provider: &str,
        id: &str,
        name: &str,
        context_window: u64,
        max_tokens: u64,
        reasoning: bool,
        input: Option<Vec<String>>,
    ) -> Option<Self> {
        if !valid_provider(provider) || !valid_model_id(id) {
            return None;
        }
        Some(Self {
            provider: provider.to_owned(),
            id: id.to_owned(),
            selector: format!("{provider}/{id}"),
            name: label(name),
            context_window,
            max_tokens,
            reasoning,
            source: Source::Configured,
            input,
            thinking: None,
            pricing: Pricing::Unreported,
        })
    }
    pub fn catalog_row(value: &V) -> Option<Self> {
        let provider = value["provider"].as_str()?;
        let id = value["id"].as_str()?;
        let selector = format!("{provider}/{id}");
        if !valid_provider(provider)
            || !valid_model_id(id)
            || value
                .get("kind")
                .is_some_and(|k| !k.is_null() && k.as_str() != Some("chat"))
            || value
                .get("selector")
                .is_some_and(|s| s.as_str() != Some(selector.as_str()))
        {
            return None;
        }
        Some(Self {
            provider: provider.to_owned(),
            id: id.to_owned(),
            selector,
            name: label(value["name"].as_str().unwrap_or_default()),
            context_window: value["contextWindow"].as_u64().unwrap_or_default(),
            max_tokens: value["maxTokens"].as_u64().unwrap_or_default(),
            reasoning: value["reasoning"].as_bool().unwrap_or(false),
            source: Source::Catalog,
            input: enum_array(&value["input"], MODALITIES),
            thinking: enum_array(&value["thinking"], EFFORTS),
            pricing: price(value),
        })
    }
    pub fn source_label(&self, online: bool) -> &'static str {
        match self.source {
            Source::Catalog => "OMP 目录（可能为缓存）",
            Source::Configured if online => "本地配置 · 本次 OMP 目录未列出",
            Source::Configured => "本地配置 · 未连接验证",
        }
    }
    pub fn limits_label(&self) -> String {
        format!(
            "上下文 {} · 输出 {}",
            limit(self.context_window),
            limit(self.max_tokens)
        )
    }
    pub fn detail_lines(&self) -> Vec<String> {
        let thinking = match &self.thinking {
            Some(levels) if !levels.is_empty() => levels.join(" / "),
            _ if self.reasoning => "声明推理；档位待当前会话确认".into(),
            _ => "未声明推理档位".into(),
        };
        let modalities = match &self.input {
            Some(modes) if !modes.is_empty() => modes
                .iter()
                .map(|m| match m.as_str() {
                    "text" => "文本",
                    "image" => "图片",
                    "audio" => "音频",
                    "video" => "视频",
                    _ => "其他",
                })
                .collect::<Vec<_>>()
                .join(" / "),
            _ => "未提供".into(),
        };
        // A catalog may report image capability but a transport guard can
        // still strip images. Do not infer wire support from model.input or
        // retain arbitrary model.compat objects.
        let pricing = match &self.pricing {
            Pricing::Unreported => "本地配置未提供已解析价目；不能当作免费".into(),
            Pricing::Unknown => "OMP 目录价目未知；不能当作免费".into(),
            Pricing::Included => "目录标记为套餐包含；额度与实际计费以服务商为准".into(),
            Pricing::Free => "目录标记为免费；额度与实际计费以服务商为准".into(),
            Pricing::Variable => "目录标记为浮动价格；实际计费以服务商为准".into(),
            Pricing::Fixed {
                input,
                output,
                cache_read,
                cache_write,
            } => format!(
                "目录基础价 USD / 百万 Token：输入 {}，输出 {}，缓存读 {}，缓存写 {}（非实际结算；长上下文、时段等可能另计）",
                rate(*input),
                rate(*output),
                rate(*cache_read),
                rate(*cache_write)
            ),
        };
        vec![
            format!("思考档位：{thinking}"),
            format!("声明输入：{modalities}（非实际传输/能力测试）"),
            pricing,
        ]
    }
}
pub fn declared_input(v: &V) -> Option<Vec<String>> {
    enum_array(v, MODALITIES)
}
/// Only independently valid chat-model rows survive. Ambiguous duplicate IDs
/// are rejected rather than arbitrarily choosing one set of capabilities.
pub fn parse_catalog(root: &V) -> Result<(Vec<ModelRow>, usize)> {
    let rows = root["models"]
        .as_array()
        .context("模型目录缺少 models 数组")?;
    let mut unique = HashSet::new();
    let mut duplicates = HashSet::new();
    let mut models = Vec::new();
    let mut skipped = 0;
    for value in rows {
        if let Some(m) = ModelRow::catalog_row(value) {
            let key = m.key();
            if unique.insert(key.clone()) {
                models.push(m);
            } else {
                duplicates.insert(key);
                skipped += 1;
            }
        } else {
            skipped += 1;
        }
    }
    models.retain(|m| {
        if duplicates.contains(&m.key()) {
            skipped += 1;
            false
        } else {
            true
        }
    });
    ensure!(
        rows.is_empty() || !models.is_empty(),
        "OMP 未返回可安全识别的模型目录"
    );
    Ok((models, skipped))
}
/// OMP may omit unavailable/invalid local definitions. Keep them so the user
/// can diagnose/edit their configuration, but never describe them as a
/// confirmed native catalog entry.
pub fn merge_catalog(mut online: Vec<ModelRow>, local: Vec<ModelRow>) -> Vec<ModelRow> {
    let mut present: HashSet<String> = online.iter().map(ModelRow::key).collect();
    online.extend(local.into_iter().filter(|m| present.insert(m.key())));
    online
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn catalog_only_keeps_safe_actual_metadata_and_price_status() {
        let v = json!({"models":[
            {"provider":"fixture","id":"model/one","selector":"fixture/model/one","kind":"chat","name":"Fixture","contextWindow":32768,"maxTokens":4096,"reasoning":true,"thinking":["high","low","bad-secret"],"input":["text","image","bad-secret"],"pricingStatus":"fixed","cost":{"input":1.25,"output":3,"cacheRead":0.1,"cacheWrite":0.2},"compat":{"extraBody":{"secret":"DO_NOT_SHOW"}}},
            {"provider":"fixture","id":"unknown","pricingStatus":"unknown","cost":{"input":0,"output":0}},
            {"provider":"fixture","id":"bad","selector":"other/model"},
            {"provider":"fixture","id":"dupe"},{"provider":"fixture","id":"dupe"},
            {"provider":"fixture","id":"image-generation","kind":"image"}
        ]});
        let (rows, skip) = parse_catalog(&v).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(skip, 4);
        let first = &rows[0];
        assert_eq!(first.source, Source::Catalog);
        assert_eq!(first.key(), "fixture/model/one");
        let detail = first.detail_lines().join("\n");
        assert!(
            detail.contains("low / high")
                && detail.contains("文本 / 图片")
                && detail.contains("1.25")
                && detail.contains("USD / 百万")
        );
        assert!(!detail.contains("DO_NOT_SHOW") && !detail.contains("bad-secret"));
        assert!(rows[1].limits_label().contains("未提供"));
        assert!(rows[1].detail_lines()[2].contains("不能当作免费"));
        let contradicted=ModelRow::catalog_row(&json!({"provider":"fixture","id":"unsafe-price","pricingStatus":"free","cost":{"input":1,"output":0,"cacheRead":0,"cacheWrite":0}})).unwrap();
        assert!(contradicted.detail_lines()[2].contains("不能当作免费"));
    }
    #[test]
    fn merge_never_labels_configured_only_as_native_catalog() {
        let local = vec![
            ModelRow::configured("fixture", "seen", "Local", 100, 20, false, None).unwrap(),
            ModelRow::configured("fixture", "offline", "Other", 0, 0, false, None).unwrap(),
        ];
        let (online,_)=parse_catalog(&json!({"models":[{"provider":"fixture","id":"seen","contextWindow":123,"maxTokens":32}]})).unwrap();
        let merged = merge_catalog(online, local);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].context_window, 123);
        assert_eq!(merged[1].source, Source::Configured);
        assert!(merged[1].source_label(true).contains("未列出"));
        assert!(parse_catalog(&json!({"models":[{"provider":"bad/id","id":"a"}]})).is_err());
    }
}
