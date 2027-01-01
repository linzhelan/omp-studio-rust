//! Native subset of official OMP RPC HTML forms. HTML is parsed as inert data;
//! never evaluated or loaded into a browser. Unsupported forms can only be cancelled.
use anyhow::{Context, Result, ensure};
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use regex::Regex;
use serde_json::{Value as V, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_HTML: usize = 150_000;
const MAX_FIELDS: usize = 40;
const MAX_OPTIONS: usize = 100;
const MAX_ANSWER: usize = 64_000;

#[derive(Clone, Debug)]
pub struct FormOption {
    pub value: String,
    pub label: String,
    pub selected: bool,
}
#[derive(Clone, Debug)]
pub enum ChoiceKind {
    Radio,
    Checkbox,
    Select,
    Multiple,
}
#[derive(Clone, Debug)]
pub struct Choice {
    pub kind: ChoiceKind,
    pub options: Vec<FormOption>,
}
impl Choice {
    pub fn is_multiple(&self) -> bool {
        matches!(self.kind, ChoiceKind::Checkbox | ChoiceKind::Multiple) && self.options.len() > 1
    }
    pub fn allow_other(&self) -> bool {
        matches!(self.kind, ChoiceKind::Radio | ChoiceKind::Checkbox)
            && self.options.len() > 1
            && !self
                .options
                .iter()
                .any(|o| o.label.eq_ignore_ascii_case("Other"))
    }
    pub fn initial(&self) -> Vec<String> {
        let selected: Vec<_> = self
            .options
            .iter()
            .filter(|o| o.selected)
            .map(|o| o.value.clone())
            .collect();
        if self.is_multiple() {
            selected
        } else {
            selected.into_iter().last().into_iter().collect()
        }
    }
}
#[derive(Clone, Debug)]
pub struct TextField {
    pub kind: String,
    pub initial: String,
    pub placeholder: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    pub pattern: Option<Regex>,
}
impl TextField {
    pub fn multiline(&self) -> bool {
        self.kind == "textarea"
    }
}
#[derive(Clone, Debug)]
pub enum FieldKind {
    Text(TextField),
    Choice(Choice),
}
#[derive(Clone, Debug)]
pub struct FormField {
    pub name: String,
    pub label: String,
    pub required: bool,
    pub kind: FieldKind,
}
#[derive(Clone, Debug)]
pub struct Form {
    pub description: String,
    pub fields: Vec<FormField>,
    pub hidden: BTreeMap<String, V>,
}
fn tag(node: &Handle) -> Option<&str> {
    match &node.data {
        NodeData::Element { name, .. } => Some(name.local.as_ref()),
        _ => None,
    }
}
fn attr(node: &Handle, name: &str) -> Option<String> {
    match &node.data {
        NodeData::Element { attrs, .. } => attrs
            .borrow()
            .iter()
            .find(|a| a.name.local.as_ref() == name)
            .map(|a| a.value.to_string()),
        _ => None,
    }
}
fn has(node: &Handle, name: &str) -> bool {
    attr(node, name).is_some()
}
fn normalized(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn static_text(node: &Handle, exclude_controls: bool, out: &mut String) {
    if matches!(tag(node), Some("script" | "style" | "template"))
        || (exclude_controls
            && matches!(tag(node), Some("input" | "select" | "textarea" | "button")))
    {
        return;
    }
    if let NodeData::Text { contents } = &node.data {
        out.push_str(&contents.borrow());
        out.push(' ');
    }
    for child in node.children.borrow().iter() {
        static_text(child, exclude_controls, out);
    }
}
fn visible_text(node: &Handle, exclude_controls: bool) -> String {
    let mut s = String::new();
    static_text(node, exclude_controls, &mut s);
    normalized(&s)
}
fn literal_text(node: &Handle, out: &mut String) {
    if let NodeData::Text { contents } = &node.data {
        out.push_str(&contents.borrow());
    }
    for child in node.children.borrow().iter() {
        literal_text(child, out);
    }
}
fn collect_forms(node: &Handle, out: &mut Vec<Handle>) -> Result<()> {
    ensure!(
        !matches!(tag(node), Some("script" | "iframe" | "object" | "embed")),
        "表单包含不支持的交互内容"
    );
    if tag(node) == Some("form") {
        out.push(node.clone());
    }
    for child in node.children.borrow().iter() {
        collect_forms(child, out)?;
    }
    Ok(())
}
fn collect_labels(node: &Handle, labels: &mut BTreeMap<String, String>) {
    if tag(node) == Some("label") {
        if let Some(id) = attr(node, "for") {
            labels.insert(id, visible_text(node, true));
        }
    }
    for child in node.children.borrow().iter() {
        collect_labels(child, labels);
    }
}
fn field_label(
    node: &Handle,
    labels: &BTreeMap<String, String>,
    inherited: &str,
    name: &str,
) -> String {
    let label = attr(node, "aria-label")
        .or_else(|| attr(node, "id").and_then(|id| labels.get(&id).cloned()))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if inherited.is_empty() {
                name.to_owned()
            } else {
                inherited.to_owned()
            }
        });
    label
}
fn number_attr(node: &Handle, name: &str) -> Result<Option<f64>> {
    let Some(raw) = attr(node, name).filter(|s| !s.trim().is_empty()) else {
        return Ok(None);
    };
    let n: f64 = raw.parse().context("表单数字范围不合法")?;
    ensure!(n.is_finite(), "表单数字范围不合法");
    Ok(Some(n))
}
fn length_attr(node: &Handle, name: &str) -> Result<Option<usize>> {
    attr(node, name)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<usize>().context("表单长度约束不合法"))
        .transpose()
}
fn choice_options(
    node: &Handle,
    inherited_disabled: bool,
    out: &mut Vec<FormOption>,
) -> Result<()> {
    let disabled = inherited_disabled || has(node, "disabled");
    if tag(node) == Some("option") && !disabled {
        let label = visible_text(node, false);
        let value = attr(node, "value").unwrap_or_else(|| label.clone());
        ensure!(!out.iter().any(|o| o.value == value), "表单选项值重复");
        out.push(FormOption {
            value,
            label,
            selected: has(node, "selected"),
        });
        ensure!(out.len() <= MAX_OPTIONS, "表单选项过多");
    }
    for child in node.children.borrow().iter() {
        choice_options(child, disabled, out)?;
    }
    Ok(())
}
fn add_field(form: &mut Form, field: FormField) -> Result<()> {
    if let Some(existing) = form.fields.iter_mut().find(|f| f.name == field.name) {
        if let (FieldKind::Choice(a), FieldKind::Choice(b)) = (&mut existing.kind, &field.kind) {
            ensure!(
                matches!(
                    (&a.kind, &b.kind),
                    (ChoiceKind::Radio, ChoiceKind::Radio)
                        | (ChoiceKind::Checkbox, ChoiceKind::Checkbox)
                ),
                "表单含有同名但不同类型的字段"
            );
            ensure!(
                b.options
                    .iter()
                    .all(|x| !a.options.iter().any(|y| x.value == y.value)),
                "表单选项值重复"
            );
            a.options.extend(b.options.clone());
            ensure!(a.options.len() <= MAX_OPTIONS, "表单选项过多");
            existing.required |= field.required;
            // An inherited label for an individual option need not become the group title.
            existing.label.clone_from(&existing.name);
            return Ok(());
        }
        anyhow::bail!("不支持重复的表单字段");
    }
    form.fields.push(field);
    ensure!(form.fields.len() <= MAX_FIELDS, "表单字段过多");
    Ok(())
}
fn controls(
    node: &Handle,
    labels: &BTreeMap<String, String>,
    inherited_label: &str,
    disabled: bool,
    form: &mut Form,
) -> Result<()> {
    let disabled = disabled || has(node, "disabled");
    let node_tag = tag(node);
    let inherited = if node_tag == Some("label") {
        visible_text(node, true)
    } else {
        inherited_label.to_owned()
    };
    if matches!(node_tag, Some("button" | "script" | "style" | "template")) || disabled {
        return Ok(());
    }
    if matches!(node_tag, Some("input" | "textarea" | "select")) {
        let Some(name) = attr(node, "name").filter(|s| !s.trim().is_empty()) else {
            return Ok(());
        };
        ensure!(name.len() <= 256, "表单字段名过长");
        ensure!(
            !has(node, "readonly"),
            "表单包含只读控件，需要原版 OMP 界面"
        );
        let kind = if node_tag == Some("input") {
            attr(node, "type")
                .unwrap_or_else(|| "text".into())
                .to_lowercase()
        } else {
            node_tag.unwrap().to_owned()
        };
        let label = field_label(node, labels, &inherited, &name);
        let required = has(node, "required");
        match kind.as_str() {
            "hidden" => {
                form.hidden
                    .insert(name, json!(attr(node, "value").unwrap_or_default()));
                return Ok(());
            }
            "submit" | "reset" | "button" => return Ok(()),
            "radio" | "checkbox" => {
                let value = attr(node, "value").unwrap_or_else(|| "on".into());
                let option_label = if label == name {
                    value.clone()
                } else {
                    label.clone()
                };
                let field_kind = if kind == "radio" {
                    ChoiceKind::Radio
                } else {
                    ChoiceKind::Checkbox
                };
                add_field(
                    form,
                    FormField {
                        name: name.clone(),
                        label: name,
                        required,
                        kind: FieldKind::Choice(Choice {
                            kind: field_kind,
                            options: vec![FormOption {
                                value,
                                label: option_label,
                                selected: has(node, "checked"),
                            }],
                        }),
                    },
                )?;
            }
            "select" => {
                let mut options = Vec::new();
                choice_options(node, false, &mut options)?;
                ensure!(!options.is_empty(), "表单选择项为空");
                let multi = has(node, "multiple");
                if !multi && !options.iter().any(|o| o.selected) {
                    options[0].selected = true;
                }
                add_field(
                    form,
                    FormField {
                        name,
                        label,
                        required,
                        kind: FieldKind::Choice(Choice {
                            kind: if multi {
                                ChoiceKind::Multiple
                            } else {
                                ChoiceKind::Select
                            },
                            options,
                        }),
                    },
                )?;
            }
            "text" | "search" | "tel" | "email" | "url" | "number" | "range" | "textarea" => {
                ensure!(!has(node, "multiple"), "不支持复合文本输入");
                let mut initial = attr(node, "value").unwrap_or_default();
                if kind == "textarea" {
                    literal_text(node, &mut initial);
                }
                let min = number_attr(node, "min")?;
                let max = number_attr(node, "max")?;
                if kind == "range" && initial.is_empty() {
                    let low = min.unwrap_or(0.);
                    let high = max.unwrap_or(100.);
                    initial = ((low + high) / 2.).to_string();
                }
                let pattern = attr(node, "pattern")
                    .filter(|s| !s.is_empty())
                    .map(|s| Regex::new(&format!("^(?:{s})$")).context("表单正则约束不支持"))
                    .transpose()?;
                let field = TextField {
                    kind,
                    initial,
                    placeholder: attr(node, "placeholder").unwrap_or_default(),
                    min,
                    max,
                    min_length: length_attr(node, "minlength")?,
                    max_length: length_attr(node, "maxlength")?,
                    pattern,
                };
                add_field(
                    form,
                    FormField {
                        name,
                        label,
                        required,
                        kind: FieldKind::Text(field),
                    },
                )?;
            }
            _ => anyhow::bail!("表单包含不支持或敏感的控件类型：{kind}"),
        }
        return Ok(());
    }
    for child in node.children.borrow().iter() {
        controls(child, labels, &inherited, disabled, form)?;
    }
    Ok(())
}
pub fn parse_form(html: &str) -> Result<Form> {
    ensure!(html.len() <= MAX_HTML, "表单过大");
    let dom = parse_document(RcDom::default(), Default::default()).one(html);
    // Bound nesting, node count and reject inline event handlers before recursion.
    let mut stack = vec![(dom.document.clone(), 0usize)];
    let mut count = 0usize;
    while let Some((node, depth)) = stack.pop() {
        count += 1;
        ensure!(count <= 5000 && depth <= 64, "表单结构过于复杂");
        if let NodeData::Element { attrs, .. } = &node.data {
            ensure!(
                !attrs
                    .borrow()
                    .iter()
                    .any(|a| a.name.local.as_ref().starts_with("on")),
                "表单包含脚本事件"
            );
        }
        stack.extend(
            node.children
                .borrow()
                .iter()
                .cloned()
                .map(|c| (c, depth + 1)),
        );
    }
    let mut forms = Vec::new();
    collect_forms(&dom.document, &mut forms)?;
    ensure!(forms.len() == 1, "需要一份独立的 HTML 表单");
    let form_node = &forms[0];
    let mut labels = BTreeMap::new();
    collect_labels(form_node, &mut labels);
    let mut form = Form {
        description: visible_text(form_node, true),
        fields: vec![],
        hidden: BTreeMap::new(),
    };
    ensure!(form.description.len() <= MAX_ANSWER, "表单说明过长");
    controls(form_node, &labels, "", false, &mut form)?;
    ensure!(!form.fields.is_empty(), "表单没有可交互字段");
    Ok(form)
}
pub fn validate_text(field: &TextField, required: bool, raw: &str) -> Result<Option<V>> {
    ensure!(raw.len() <= MAX_ANSWER, "回答过长");
    if raw.trim().is_empty() {
        ensure!(!required, "必填项不能为空");
        return Ok(if matches!(field.kind.as_str(), "number" | "range") {
            None
        } else {
            Some(json!(raw))
        });
    }
    let len = raw.encode_utf16().count();
    ensure!(field.min_length.is_none_or(|m| len >= m), "回答过短");
    ensure!(field.max_length.is_none_or(|m| len <= m), "回答过长");
    ensure!(
        field.pattern.as_ref().is_none_or(|p| p.is_match(raw)),
        "回答不符合指定格式"
    );
    if matches!(field.kind.as_str(), "number" | "range") {
        let n: f64 = raw.trim().parse().context("请输入数字")?;
        ensure!(n.is_finite(), "数字无效");
        ensure!(
            field.min.is_none_or(|m| n >= m) && field.max.is_none_or(|m| n <= m),
            "数字超出范围"
        );
        return Ok(Some(json!(n)));
    }
    if field.kind == "email" {
        let email = Regex::new(r"^[^\s@]+@[^\s@.]+(?:\.[^\s@.]+)*$").unwrap();
        ensure!(email.is_match(raw.trim()), "邮箱地址格式不正确");
    }
    if field.kind == "url" {
        ensure!(url::Url::parse(raw.trim()).is_ok(), "链接格式不正确");
    }
    Ok(Some(json!(raw)))
}
pub fn validate_choice(
    choice: &Choice,
    required: bool,
    chosen: &[String],
    other: &str,
) -> Result<Option<V>> {
    let mut seen = BTreeSet::new();
    let mut values = vec![];
    for value in chosen {
        ensure!(
            choice.options.iter().any(|o| &o.value == value) && seen.insert(value.clone()),
            "选择项不合法"
        );
        values.push(value.clone());
    }
    let other = other.trim();
    if !other.is_empty() {
        ensure!(choice.allow_other(), "此字段不支持其他回答");
        ensure!(other.len() <= MAX_ANSWER, "回答过长");
        if !choice.is_multiple() {
            values.clear();
        }
        if !values.iter().any(|v| v == other) {
            values.push(other.to_owned());
        }
    }
    ensure!(
        !required || values.iter().any(|v| !v.trim().is_empty()),
        "请选择一项"
    );
    if choice.is_multiple() {
        return Ok(Some(json!(values)));
    }
    ensure!(values.len() <= 1, "只能选择一项");
    Ok(values.pop().map(|v| json!(v)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_native_fields_and_validates_exact_wire_data() {
        let form = parse_form(r#"<form><input name="receipt" type="hidden" value="42">
            <label for="n">次数</label><input id="n" name="count" type="number" min="1" max="3" required>
            <fieldset><legend>数据库</legend><label><input type="radio" name="db" value="sqlite">SQLite</label>
            <label><input type="radio" name="db" value="pg" checked>Postgres</label></fieldset>
            <select name="features" multiple><option value="one">One</option><option value="two">Two</option><option disabled value="secret">Disabled</option></select>
            <textarea name="note">line one
line two</textarea></form>"#).unwrap();
        assert_eq!(form.hidden["receipt"], json!("42"));
        let FieldKind::Text(n) = &form.fields[0].kind else {
            panic!()
        };
        assert_eq!(form.fields[0].label, "次数");
        assert!(validate_text(n, true, "4").is_err());
        assert_eq!(validate_text(n, true, "2").unwrap(), Some(json!(2.0)));
        let FieldKind::Choice(db) = &form.fields[1].kind else {
            panic!()
        };
        assert_eq!(db.initial(), vec!["pg"]);
        assert_eq!(
            validate_choice(db, true, &["pg".into()], "DuckDB").unwrap(),
            Some(json!("DuckDB"))
        );
        let FieldKind::Choice(features) = &form.fields[2].kind else {
            panic!()
        };
        assert!(validate_choice(features, false, &["secret".into()], "").is_err());
        assert_eq!(
            validate_choice(features, false, &["one".into(), "two".into()], "").unwrap(),
            Some(json!(["one", "two"]))
        );
        let FieldKind::Text(note) = &form.fields[3].kind else {
            panic!()
        };
        assert_eq!(note.initial, "line one\nline two");
    }
    #[test]
    fn unsupported_or_secret_forms_fail_closed() {
        for html in [
            "<form><script>document.location='x'</script><input name='x'></form>",
            "<form><input name='password' type='password'></form>",
            "<form><input name='f' type='file'></form>",
            "<form><input name='x'><input name='x'></form>",
        ] {
            assert!(parse_form(html).is_err(), "{html}");
        }
    }
}
