//! Pure, non-secret defaults for the dedicated strict Chat Completions route
//! form. This module does not create a profile, select a model, store a key,
//! query a catalog, authorize a request or start a Runtime.
//! Call the actual adapter's Selection::new and existing explicit review/
//! confirmation gates after this supplemental preset validation.
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum StrictRoutePreset {
    OpenAi,
    DeepSeek,
    OpenRouter,
    GeminiCompatible,
    Ollama,
    #[default]
    Custom,
}

impl StrictRoutePreset {
    pub(crate) const ALL: [Self; 6] = [
        Self::OpenAi,
        Self::DeepSeek,
        Self::OpenRouter,
        Self::GeminiCompatible,
        Self::Ollama,
        Self::Custom,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI · Chat Completions",
            Self::DeepSeek => "DeepSeek · OpenAI 兼容",
            Self::OpenRouter => "OpenRouter · OpenAI 兼容",
            Self::GeminiCompatible => "Gemini · OpenAI 兼容（非原生）",
            Self::Ollama => "Ollama · 本机端点（OpenAI 兼容）",
            Self::Custom => "自定义 · OpenAI Chat Completions 兼容",
        }
    }

    /// These are non-secret local provider identifiers, not authentication
    /// instructions. Custom starts blank so the user must choose it.
    pub(crate) fn provider_id(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::DeepSeek => "deepseek",
            Self::OpenRouter => "openrouter",
            Self::GeminiCompatible => "google",
            // Deliberately not the stock "ollama" native API/provider. The
            // actual strict Selection still declares openai-completions.
            Self::Ollama => "ollama-local",
            Self::Custom => "",
        }
    }

    /// Base URLs only; the strict adapter appends /chat/completions. No query,
    /// model, token, key, auth header, login endpoint or catalog URL.
    pub(crate) fn base_url(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::DeepSeek => "https://api.deepseek.com",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::GeminiCompatible => "https://generativelanguage.googleapis.com/v1beta/openai",
            Self::Ollama => "http://127.0.0.1:11434/v1",
            Self::Custom => "",
        }
    }

    /// Wording intentionally states protocol, not real vendor availability.
    /// Native Responses/Messages/GenerateContent APIs are not enabled here.
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::OpenAi => {
                "仅 OpenAI Chat Completions；不支持 Responses API、网页登录或自动发现模型。请填支持该接口的模型 ID。"
            }
            Self::DeepSeek => {
                "DeepSeek 的 OpenAI 兼容接口，使用不含 /v1 的官方 Base URL。模型 ID 由你填写，不自动查询。"
            }
            Self::OpenRouter => {
                "OpenRouter 是中转服务，可能把模型请求及内容转发给下游供应商。请输入完整模型标识（含命名空间或变体），不自动选择或查找模型。"
            }
            Self::GeminiCompatible => {
                "仅 Gemini 的 OpenAI 兼容接口，不是原生 Gemini GenerateContent、Vertex 或 OAuth；需填支持该兼容接口的模型 ID。"
            }
            Self::Ollama => {
                "仅数字环回地址 127.0.0.1 或 [::1]、/v1，端口可改。需自行运行本地服务、填写本地模型；本机端点不保证离线（服务自身可能转发）。本地服务通常忽略密钥；严格模式仍需你单独填写本地专用值（不自动填入），不要复用真实外部服务密钥。"
            }
            Self::Custom => {
                "自行填可信服务商 ID、Base URL 和模型 ID。只使用 OpenAI Chat Completions 兼容接口；不自动发现、登录、添加 Headers 或发送测试请求。"
            }
        }
    }

    /// Validate the raw/non-secret Base URL for UI use and return its
    /// normalized review spelling. This is supplemental to, never a
    /// replacement for, the actual strict adapter's Selection validation.
    pub(crate) fn validate_endpoint(self, raw: &str) -> Result<String> {
        let (normalized, raw_authority) = normalize_base(raw)?;
        match self {
            Self::Custom => {}
            Self::Ollama => {
                // Require the explicit numeric spelling even for https.
                // Neither "localhost" (which may resolve outside loopback),
                // arbitrary DNS names, LAN nor cloud addresses qualify.
                ensure!(
                    authority_is(raw_authority, "127.0.0.1")
                        || authority_is(raw_authority, "[::1]"),
                    "Ollama 预设仅允许数字环回地址 127.0.0.1 或 [::1]"
                );
                let url = url::Url::parse(&normalized)
                    .map_err(|_| anyhow::anyhow!("Base URL 格式无效"))?;
                ensure!(
                    matches!(url.host_str(), Some("127.0.0.1" | "[::1]")) && url.path() == "/v1",
                    "Ollama 预设必须使用本机 /v1 兼容接口"
                );
            }
            _ => ensure!(
                normalized == self.base_url(),
                "预设 Base URL 与官方兼容接口不一致；如需其他地址，请选择自定义并重新审核"
            ),
        }
        Ok(normalized)
    }

    /// Bound a branded label to both the known provider and reviewed route.
    /// Runtime launch/credential import remains impossible from this module.
    pub(crate) fn validate_route(self, provider: &str, base_url: &str) -> Result<()> {
        ensure!(
            valid_provider(provider),
            "请填写有效的非秘密服务商 ID（字母、数字、点、下划线或连字符）"
        );
        if self != Self::Custom {
            ensure!(
                provider == self.provider_id(),
                "预设服务商 ID 已改变；请切换自定义并重新审核"
            );
        }
        self.validate_endpoint(base_url)?;
        Ok(())
    }
}

fn valid_provider(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Check a literal host and optional numeric port **before** URL parsing.
/// This rejects WHATWG IPv4 aliases, trailing dots, alternate host spellings,
/// userinfo, and empty/invalid/zero ports.
fn authority_is(authority: &str, host: &str) -> bool {
    authority == host
        || authority
            .strip_prefix(host)
            .and_then(|suffix| suffix.strip_prefix(':'))
            .is_some_and(|port| {
                !port.is_empty()
                    && port.bytes().all(|b| b.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|p| p != 0)
            })
}

fn normalize_base(raw: &str) -> Result<(String, &str)> {
    // Same narrow raw URL syntax as the strict host entry: no whitespace,
    // escaped or ambiguous traversal, userinfo, query, fragment or backslash.
    // Failures never echo potentially sensitive user-entered text.
    ensure!(
        !raw.is_empty()
            && raw.len() <= 2048
            && raw.bytes().all(|b| (33..=126).contains(&b))
            && !raw.contains(['@', '?', '#', '%', '\\']),
        "请填写无用户名、密码、查询参数或片段的 Base URL"
    );
    let (http, rest) = if let Some(rest) = raw.strip_prefix("https://") {
        (false, rest)
    } else if let Some(rest) = raw.strip_prefix("http://") {
        (true, rest)
    } else {
        anyhow::bail!("Base URL 必须为 HTTPS，或明确的本地环回 HTTP")
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    ensure!(
        !authority.is_empty() && !rest.contains("//") && !authority.ends_with(':'),
        "Base URL 地址格式不明确"
    );
    let path = path.strip_suffix('/').unwrap_or(path);
    ensure!(
        path.is_empty()
            || path.split('/').all(|part| {
                !part.is_empty()
                    && !matches!(part, "." | "..")
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b))
            }),
        "Base URL 不支持含糊或越级路径"
    );
    // The form takes a base URL, not a complete request endpoint.
    ensure!(
        !path.ends_with("/chat/completions") && path != "chat/completions",
        "请输入 Base URL，不要附加 /chat/completions"
    );
    if http {
        ensure!(
            ["127.0.0.1", "localhost", "[::1]"]
                .into_iter()
                .any(|host| authority_is(authority, host)),
            "HTTP 仅允许明确的本地环回地址"
        );
    }
    let url = url::Url::parse(raw).map_err(|_| anyhow::anyhow!("Base URL 格式无效"))?;
    ensure!(
        url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.port() != Some(0)
            && (!http || matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))),
        "Base URL 不符合严格接口地址限制"
    );
    Ok((url.as_str().trim_end_matches('/').to_owned(), authority))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_presets_are_only_six_explicit_chat_completions_choices() {
        assert_eq!(StrictRoutePreset::ALL.len(), 6);
        let expected = [
            ("openai", "https://api.openai.com/v1"),
            ("deepseek", "https://api.deepseek.com"),
            ("openrouter", "https://openrouter.ai/api/v1"),
            (
                "google",
                "https://generativelanguage.googleapis.com/v1beta/openai",
            ),
            ("ollama-local", "http://127.0.0.1:11434/v1"),
            ("", ""),
        ];
        for (preset, (provider, base_url)) in StrictRoutePreset::ALL.into_iter().zip(expected) {
            assert_eq!(preset.provider_id(), provider);
            assert_eq!(preset.base_url(), base_url);
            assert!(!preset.label().is_empty());
            assert!(!preset.description().is_empty());
            assert_ne!(preset.provider_id(), "anthropic");
            if preset == StrictRoutePreset::Custom {
                assert!(preset.validate_route(provider, base_url).is_err());
            } else {
                assert!(preset.validate_route(provider, base_url).is_ok());
            }
        }
        assert_eq!(StrictRoutePreset::default(), StrictRoutePreset::Custom);
        assert!(
            StrictRoutePreset::GeminiCompatible
                .label()
                .contains("非原生")
        );
        assert!(StrictRoutePreset::OpenRouter.description().contains("转发"));
        assert!(
            StrictRoutePreset::Ollama
                .description()
                .contains("不保证离线")
        );
    }

    #[test]
    fn branded_presets_refuse_provider_or_endpoint_retargeting() {
        for preset in [
            StrictRoutePreset::OpenAi,
            StrictRoutePreset::DeepSeek,
            StrictRoutePreset::OpenRouter,
            StrictRoutePreset::GeminiCompatible,
        ] {
            let base = preset.base_url();
            assert_eq!(preset.validate_endpoint(&format!("{base}/")).unwrap(), base);
            for wrong in [
                format!("{base}/other"),
                format!("{base}/chat/completions"),
                format!("{base}?key=PRIVATE_TEST_VALUE"),
                "https://unrelated.invalid/v1".into(),
                "http://127.0.0.1:9000/v1".into(),
            ] {
                let error = preset
                    .validate_route(preset.provider_id(), &wrong)
                    .unwrap_err();
                assert!(!format!("{error:#}").contains("PRIVATE_TEST_VALUE"));
            }
            assert!(preset.validate_route("another", base).is_err());
        }
    }

    #[test]
    fn ollama_is_literal_numeric_loopback_v1_only() {
        let preset = StrictRoutePreset::Ollama;
        for good in [
            "http://127.0.0.1:11434/v1",
            "http://127.0.0.1:1234/v1/",
            "http://[::1]:11434/v1",
            "https://[::1]:8443/v1",
        ] {
            assert!(
                preset.validate_route("ollama-local", good).is_ok(),
                "{good}"
            );
        }
        for bad in [
            "https://ollama.com/v1",
            "https://localhost:11434/v1",
            "http://localhost:11434/v1",
            "https://127.1:11434/v1",
            "https://2130706433:11434/v1",
            "http://127.0.0.1.example.invalid:11434/v1",
            "https://192.168.1.10:11434/v1",
            "https://[::ffff:127.0.0.1]:11434/v1",
            "http://127.0.0.2:11434/v1",
            "http://127.0.0.1:0/v1",
            "http://127.0.0.1:/v1",
            "http://127.0.0.1:65536/v1",
            "http://127.0.0.1:11434/v1/extra",
            "http://127.0.0.1:11434/api/chat",
            "http://127.0.0.1:11434/v1?key=secret",
        ] {
            assert!(preset.validate_route("ollama-local", bad).is_err(), "{bad}");
        }
        assert!(preset.validate_route("ollama", preset.base_url()).is_err());
    }

    #[test]
    fn custom_explicit_route_retains_general_strict_input_limits() {
        let preset = StrictRoutePreset::Custom;
        for good in [
            "https://gateway.example.invalid",
            "https://gateway.example.invalid:8443/api/v1/",
            "http://127.0.0.1:8000/v1",
            "http://localhost:8000/v1",
            "http://[::1]:8000/v1",
        ] {
            assert!(preset.validate_route("custom-1", good).is_ok(), "{good}");
        }
        assert_eq!(
            preset
                .validate_endpoint("https://Gateway.Example.Invalid:443/v1/")
                .unwrap(),
            "https://gateway.example.invalid/v1"
        );
        for bad in [
            "",
            "http://service.example.invalid/v1",
            "http://127.1/v1",
            "https://gateway.example.invalid/v1/chat/completions",
            "https://gateway.example.invalid/v1/../v2",
            "https://gateway.example.invalid/v1//other",
            "https://gateway.example.invalid/%2e%2e/v1",
            "https://someone:PRIVATE_TEST_VALUE@gateway.example.invalid/v1",
            "https://gateway.example.invalid/v1?key=PRIVATE_TEST_VALUE",
            "https://gateway.example.invalid/v1#path",
            "https://gateway.example.invalid\\v1",
            " https://gateway.example.invalid/v1",
            "https://gateway.example.invalid/v1 ",
            "file:///etc/passwd",
            "https://gateway.example.invalid:0/v1",
        ] {
            let error = preset.validate_route("custom-1", bad).unwrap_err();
            assert!(!format!("{error:#}").contains("PRIVATE_TEST_VALUE"));
        }
        for bad in ["", "-flag", ".", "custom/other", "a b", "$secret"] {
            assert!(
                preset
                    .validate_route(bad, "https://example.invalid/v1")
                    .is_err()
            );
        }
        assert!(
            preset
                .validate_route(&"x".repeat(129), "https://example.invalid/v1")
                .is_err()
        );
    }
}
