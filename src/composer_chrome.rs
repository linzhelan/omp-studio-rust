//! Shared, low-noise native composer chrome for the main workbench and detached chat.
use super::*;
use gpui_component::{
    Disableable, Sizable,
    button::{Button, ButtonCustomVariant, ButtonVariants},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Menu {
    More,
    Permission,
    Model,
}

pub(crate) fn action(
    cx: &C,
    button: Button,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
) -> Button {
    button.on_click(cx.listener(move |s, _, w, cx| {
        s.status.clear();
        let result = f(s, w, cx);
        s.report(result);
        s.dirty = true;
        s.usage_stale = true;
        cx.notify();
    }))
}
pub(crate) fn measured(id: impl Into<String>, button: Button) -> Div {
    let id = id.into();
    let frame = div().flex_shrink_0();
    #[cfg(all(test, any(windows, target_os = "linux")))]
    let frame = crate::composer_design_native_tests::measure(id, frame);
    #[cfg(not(all(test, any(windows, target_os = "linux"))))]
    let _ = id;
    frame.child(button)
}
pub(crate) fn shell() -> Div {
    col()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .bg(white())
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(8.))
        .p_3()
        .gap_2()
}
pub(crate) fn menu_card() -> Div {
    col()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .bg(white())
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(LINE))
        .p_3()
        .gap_2()
}
pub(crate) fn toolbar() -> Div {
    row().w_full().min_w_0().gap_1().flex_wrap()
}
fn quiet(id: impl Into<String>, tip: impl Into<String>, cx: &App) -> Button {
    let tip: String = tip.into();
    Button::new(SharedString::from(id.into()))
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(rgb(DIM).into())
                .hover(rgb(TINT).into())
                .active(rgb(TINT).into()),
        )
        .rounded(px(8.))
        .tooltip(tip)
        .compact()
}
pub(crate) fn plus(id: &'static str, tip: &'static str, open: bool, cx: &App) -> Button {
    quiet(id, tip, cx)
        .icon(Icon::new(I::Plus))
        .with_size(px(32.))
        .rounded(px(16.))
        .when(open, |b| b.bg(rgb(TINT)).text_color(rgb(BLUE)))
}
pub(crate) fn chip(
    id: &'static str,
    label: impl Into<String>,
    tip: impl Into<String>,
    open: bool,
    cx: &App,
) -> Button {
    let label: String = label.into();
    quiet(id, tip, cx)
        .label(label)
        .small()
        .h(px(30.))
        .px_2()
        .dropdown_caret(true)
        .when(open, |b| b.bg(rgb(TINT)).text_color(rgb(BLUE)))
}
pub(crate) fn option(
    id: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    cx: &App,
) -> Button {
    let label = label.into();
    quiet(id, label.clone(), cx)
        .label(label)
        .small()
        .h(px(30.))
        .px_2()
        .when(selected, |b| b.bg(rgb(TINT)).text_color(rgb(BLUE)))
}
pub(crate) fn send(id: &'static str, tip: &'static str, enabled: bool, cx: &App) -> Button {
    Button::new(id)
        .icon(Icon::new(I::ArrowUp))
        .tooltip(tip)
        .custom(
            ButtonCustomVariant::new(cx)
                .color(rgb(BLUE).into())
                .foreground(white())
                .border(rgb(BLUE).into())
                .hover(rgb(0x1d4ed8).into())
                .active(rgb(0x1e40af).into()),
        )
        .with_size(px(32.))
        .rounded(px(16.))
        .disabled(!enabled)
        .when(!enabled, |b| {
            b.bg(rgb(GRAY)).border_color(rgb(LINE)).text_color(rgb(DIM))
        })
}
pub(crate) fn stop(id: &'static str, cx: &App) -> Button {
    quiet(id, "停止本轮", cx)
        .with_size(px(32.))
        .size(px(32.))
        .rounded(px(16.))
        .child(div().size(px(11.)).rounded(px(2.)).bg(rgb(DIM)))
}
pub(crate) fn permission_label(readonly: bool, follow_runtime: bool) -> &'static str {
    if readonly {
        "仅对话"
    } else if follow_runtime {
        "工具 · OMP 审批"
    } else {
        "工具 · 每次询问"
    }
}
pub(crate) fn permission_tip(readonly: bool, follow_runtime: bool) -> &'static str {
    if readonly {
        "仅对话：不加载项目工具与扩展"
    } else if follow_runtime {
        "工具模式：遵循 OMP 原生审批策略"
    } else {
        "工具模式：每次询问，审批由 OMP 执行"
    }
}
pub(crate) fn thinking_name(level: &str) -> String {
    match level {
        "off" => "关闭".into(),
        "minimal" => "极低".into(),
        "low" => "低".into(),
        "medium" => "中".into(),
        "high" => "高".into(),
        "xhigh" => "很高".into(),
        "" => "默认".into(),
        other => other.chars().take(12).collect(),
    }
}
pub(crate) fn levels(live: Option<&rpc::Live>) -> Vec<String> {
    live.map(|l| l.thinking_levels.clone())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| {
            ["off", "low", "medium", "high", "xhigh"]
                .map(str::to_owned)
                .into()
        })
}
pub(crate) fn model_label(model: &str, thinking: &str) -> String {
    let name = if model.is_empty() {
        "默认模型"
    } else {
        model.rsplit('/').next().unwrap_or(model)
    };
    let short: String = name.chars().take(15).collect();
    let clipped = if name.chars().count() > 15 {
        format!("{short}…")
    } else {
        short
    };
    format!("{clipped} · {}", thinking_name(thinking))
}
pub(crate) fn model_tip(model: &str, thinking: &str) -> String {
    format!(
        "{} · 思考强度：{}",
        if model.is_empty() {
            "默认模型"
        } else {
            model
        },
        thinking_name(thinking)
    )
}

#[cfg(test)]
mod tests {
    use super::{model_label, permission_label, thinking_name};
    #[test]
    fn compact_labels_preserve_real_permission_and_thinking_modes() {
        assert_eq!(permission_label(true, false), "仅对话");
        assert_eq!(permission_label(false, false), "工具 · 每次询问");
        assert_eq!(permission_label(false, true), "工具 · OMP 审批");
        assert_eq!(thinking_name("high"), "高");
        assert_eq!(model_label("", ""), "默认模型 · 默认");
        assert_eq!(model_label("synthetic/model", "medium"), "model · 中");
        assert!(model_label("p/abcdefghijklmnopqrst", "xhigh").contains("… · 很高"));
    }
}
