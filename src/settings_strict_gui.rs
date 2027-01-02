//! Isolated strict-profile onboarding prototype. The release gate is deliberately
//! independent of the runtime pin gate. No ordinary Studio input/state/Agent is
//! given an API key or the managed profile. Test-only native fixture uses the
//! actual fail-closed adapter with synthetic isolated profiles; the Windows
//! fixture uses a disposable hosted OS-vault slot, never user credentials.
use super::*;
use crate::rpc::strict_runtime::{
    self as strict, BootstrapReview, Failure, ImportEntry, ImportReview, Manager, ProfileChooser,
    RuntimeMode, Selection,
};
use crate::strict_route_presets::StrictRoutePreset;

// Independent approval of the exact Phase14 setup GUI and its actual
// Windows hosted proof: 5c2b8ed9 / run 53239803159. Runtime build policy,
// fixed pin, profile status and explicit key consent still all apply.
const GUI_RELEASE_APPROVED: bool = true;
const GUI_V3_RELEASE_APPROVED: bool = true;
type StrictResult<T> = std::result::Result<T, Failure>;

pub(super) fn release_available() -> bool {
    release_available_for(RuntimeMode::ReadWrite)
}
pub(super) fn release_available_for(mode: RuntimeMode) -> bool {
    let approved = match mode {
        RuntimeMode::ReadWrite => GUI_RELEASE_APPROVED,
        RuntimeMode::ExactEditV3 => GUI_V3_RELEASE_APPROVED,
    };
    approved && strict::production_available_for(mode)
}

pub(super) fn status_card(cx: &C) -> Div {
    let available = release_available();
    let reviewed = strict::reviewed_runtime_release().is_some();
    card()
        .child(title("独立严格凭据配置"))
        .child(hint("仅适用于精确审核的专用 OMP 运行时、独立配置和受支持的 OpenAI Chat Completions 接口；不迁移现有凭据，也不自动启用或回退到普通 OMP。"))
        .child(hint("v2 仅允许项目内文件读取和写入、逐次审批；无 shell、MCP、Skills、扩展或 OAuth。并不是操作系统级沙箱。"))
        .child(hint(strict::availability_text()))
        .when(available, |d| {
            d.child(text("Windows x64 可选严格模式 · Strict GUI Ready").text_color(rgb(GREEN)))
                .child(hint(
                    "先验证安装专用运行时，再单独审核项目、模型地址和加密凭据库；不会自动下载、创建配置、采集密钥或启动模型。",
                ))
        })
        .when(!available, |d| {
            d.child(text("尚未启用图形化密钥录入与严格会话").text_color(rgb(DIM)))
                .child(hint("工作台不会采集 API Key，也不会自动修改普通 OMP 的系统凭据槽。"))
        })
        .when(reviewed, |d| {
            d.child(hint("可先显式检查或验证安装固定实验二进制（未签名）。安装成功不代表可以录入密钥或连接模型。"))
                .child(btn(cx, "检查或安装专用运行时", I::Settings, |s, _, cx| {
                    strict_install_ui::open_install(home(), s.project.clone(), cx)
                        .map_err(|e| anyhow::anyhow!(e.label()))
                }))
        })
        .when(!reviewed, |d| {
            d.child(hint("此平台没有获准的独立安装入口；不会接受任意运行时路径。继续使用现有官方登录或环境变量名配置。"))
        })
        .when(strict::reviewed_runtime_release_for(RuntimeMode::ExactEditV3).is_some(), |d| {
            d.child(title("独立 v3 精确编辑实验"))
                .child(hint("仅项目内 read/write/strict_edit、逐次审批；无 shell、MCP、Skills、扩展或 OAuth，不是操作系统沙箱。独立安装及配置，不迁移或替换 v2，不回退普通 OMP；仅明确选择后检查安装。"))
                .child(btn(cx, "检查或安装 v3 · Strict V3 Install", I::Settings, |s, _, cx| {
                    strict_install_ui::open_install_for(RuntimeMode::ExactEditV3, home(), s.project.clone(), cx)
                        .map_err(|e| anyhow::anyhow!(e.label()))
                }))
        })
}

pub(super) fn open_production(studio: PathBuf, project: PathBuf, cx: &mut App) -> StrictResult<()> {
    open_production_for(RuntimeMode::ReadWrite, studio, project, cx)
}
pub(super) fn open_production_for(
    mode: RuntimeMode,
    studio: PathBuf,
    project: PathBuf,
    cx: &mut App,
) -> StrictResult<()> {
    // Even if an adapter pin is later added, the GUI requires its own deliberate
    // release approval. Environment or UI preferences cannot enable this path.
    if !release_available_for(mode) {
        return Err(Failure::Disabled);
    }
    open_window(
        Backend::Production {
            studio,
            project,
            mode,
        },
        cx,
    )
}

#[derive(Clone)]
enum Backend {
    Production {
        studio: PathBuf,
        project: PathBuf,
        mode: RuntimeMode,
    },
    #[cfg(all(test, unix))]
    Fixture(std::sync::Arc<strict::GuiFixture>),
    #[cfg(all(test, windows))]
    WindowsFixture(std::sync::Arc<strict::WindowsGuiFixture>),
}
impl Backend {
    fn mode(&self) -> RuntimeMode {
        match self {
            Self::Production { mode, .. } => *mode,
            #[cfg(all(test, unix))]
            Self::Fixture(_) => RuntimeMode::ReadWrite,
            #[cfg(all(test, windows))]
            Self::WindowsFixture(fixture) => fixture.release().mode(),
        }
    }
    fn manager(&self) -> StrictResult<Manager> {
        match self {
            Self::Production { studio, mode, .. } => {
                if !release_available_for(*mode) {
                    return Err(Failure::Disabled);
                }
                Manager::production_for(studio, *mode)
            }
            #[cfg(all(test, unix))]
            Self::Fixture(fixture) => fixture.manager(),
            #[cfg(all(test, windows))]
            Self::WindowsFixture(fixture) => fixture.manager(),
        }
    }
    fn project(&self) -> &Path {
        match self {
            Self::Production { project, .. } => project,
            #[cfg(all(test, unix))]
            Self::Fixture(fixture) => fixture.project(),
            #[cfg(all(test, windows))]
            Self::WindowsFixture(fixture) => fixture.project(),
        }
    }
    fn permitted(&self) -> bool {
        match self {
            Self::Production { mode, .. } => release_available_for(*mode),
            #[cfg(all(test, unix))]
            Self::Fixture(_) => true,
            #[cfg(all(test, windows))]
            Self::WindowsFixture(_) => true,
        }
    }
    fn fixture_key(&self) -> Option<&'static str> {
        match self {
            Self::Production { .. } => None,
            #[cfg(all(test, unix))]
            Self::Fixture(_) => Some("synthetic-fixture-KEY-not-real"),
            #[cfg(all(test, windows))]
            Self::WindowsFixture(_) => Some("synthetic-bundled-adapter-key-not-real"),
        }
    }
    fn synthetic(&self) -> bool {
        self.fixture_key().is_some()
    }
    fn real_fixture(&self) -> bool {
        match self {
            #[cfg(all(test, windows))]
            Self::WindowsFixture(_) => true,
            _ => false,
        }
    }
    fn fixture_endpoint(&self) -> String {
        match self {
            Self::Production { .. } => String::new(),
            #[cfg(all(test, unix))]
            Self::Fixture(_) => "https://fixture.example.invalid/v1".into(),
            #[cfg(all(test, windows))]
            Self::WindowsFixture(fixture) => fixture.endpoint(),
        }
    }
    fn verify_fixture_before_bootstrap(&self, _permit: &BootstrapReview) -> StrictResult<()> {
        #[cfg(all(test, windows))]
        if let Self::WindowsFixture(fixture) = self {
            if _permit.creates_dedicated_vault() {
                fixture.expect_dedicated_profile(_permit.profile_id())?;
            }
        }
        Ok(())
    }
    fn verify_fixture_after_bootstrap(&self, _dedicated: bool) -> StrictResult<()> {
        #[cfg(all(test, windows))]
        if let Self::WindowsFixture(fixture) = self {
            if _dedicated {
                fixture.verify_dedicated_master()?;
            }
        }
        Ok(())
    }
    fn chooser_available(&self) -> bool {
        match self {
            Self::Production { mode, .. } => release_available_for(*mode),
            #[cfg(all(test, windows))]
            Self::WindowsFixture(fixture) => fixture.uses_dedicated_vault(),
            _ => false,
        }
    }
    fn list_profiles(&self) -> StrictResult<ProfileChooser> {
        match self {
            Self::Production { studio, mode, .. } if release_available_for(*mode) => {
                ProfileChooser::enumerate_explicit_for(studio, *mode)
            }
            #[cfg(all(test, windows))]
            Self::WindowsFixture(fixture) => fixture.choose_profiles(),
            _ => Err(Failure::Disabled),
        }
    }
    fn report_stage(&self, _stage: &Stage, _preset_error: bool) {
        #[cfg(all(test, windows))]
        if let Self::WindowsFixture(fixture) = self {
            let (stage, key_len) = match _stage {
                Stage::Form if _preset_error => ("config_preset_invalid", 0),
                Stage::Form => ("config_form", 0),
                Stage::ChooserLoading => ("config_chooser_loading", 0),
                Stage::Chooser(_) => ("config_chooser_list", 0),
                Stage::ChooserChoosing => ("config_chooser_choosing", 0),
                Stage::ChooserFailed(_) => ("config_chooser_failed", 0),
                Stage::Review(_) => ("config_review", 0),
                Stage::Bootstrap(..) => ("config_bootstrap", 0),
                Stage::Import(..) => ("config_import_review", 0),
                Stage::Entry(_, entry) => ("config_key_entry", entry.len()),
                Stage::Busy(..) => ("config_busy", 0),
                Stage::Complete(_) => ("config_complete", 0),
                Stage::Failed(_, Failure::Capability) => ("config_vault_denied", 0),
                Stage::Failed(..) => ("config_failed", 0),
                Stage::Cancelled(_) => ("config_cancelled", 0),
            };
            fixture.record(stage, key_len);
        }
    }
}

#[derive(Clone)]
struct Route {
    selection: Selection,
    provider: String,
    model: String,
    endpoint: String,
    context: u32,
    output: u32,
    project: PathBuf,
    /// Existing profile ID or newly assigned ID from the adapter's plan.
    profile: Option<String>,
}
impl Route {
    fn validate(
        provider: &str,
        model: &str,
        endpoint: &str,
        context: &str,
        output: &str,
        project: &Path,
        existing: Option<&str>,
    ) -> StrictResult<Self> {
        let context = context.parse::<u32>().map_err(|_| Failure::Input)?;
        let output = output.parse::<u32>().map_err(|_| Failure::Input)?;
        let selection = Selection::new(provider, model, endpoint, context, output)?;
        let profile = existing.map(str::to_owned);
        if profile.as_deref().is_some_and(|s| !profile_id_valid(s))
            || project.as_os_str().is_empty()
        {
            return Err(Failure::Input);
        }
        Ok(Self {
            endpoint: selection.base_url().to_owned(),
            selection,
            provider: provider.into(),
            model: model.into(),
            context,
            output,
            project: project.to_path_buf(),
            profile,
        })
    }
    fn model_key(&self) -> String {
        format!("{}/{}", self.provider, self.model)
    }
    fn bind_bootstrap(&mut self, review: &BootstrapReview) -> StrictResult<()> {
        if self.profile.is_some()
            || !profile_id_valid(review.profile_id())
            || review.model() != self.model_key()
            || review.endpoint() != self.endpoint
            || review.model_limits() != (self.context, self.output)
            || !canonical_review_matches(&self.project, review.project())
        {
            return Err(Failure::Profile);
        }
        self.project = review.project().to_path_buf();
        self.profile = Some(review.profile_id().to_owned());
        Ok(())
    }
    fn bind_import(&mut self, review: &ImportReview) -> StrictResult<()> {
        if self.profile.as_deref() != Some(review.profile_id())
            || review.model() != self.model_key()
            || review.provider() != self.provider
            || review.endpoint() != self.endpoint
            || !canonical_review_matches(&self.project, review.project())
        {
            return Err(Failure::Profile);
        }
        self.project = review.project().to_path_buf();
        Ok(())
    }
}
// Called only on the background worker after the adapter validates the
// originally supplied path, not before (which could hide an invalid alias).
// Windows normal drive paths and extended-length canonical paths must compare
// by exact canonical identity, not string spelling.
fn canonical_review_matches(requested: &Path, reviewed: &Path) -> bool {
    requested.canonicalize().ok().as_deref() == Some(reviewed)
}
fn profile_id_valid(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// All background work returns these typed permits. No raw output, secret or
/// credential DB is returned to the UI. Stage is intentionally not Debug/Clone.
enum Stage {
    Form,
    ChooserLoading,
    Chooser(ProfileChooser),
    ChooserChoosing,
    ChooserFailed(Failure),
    Review(Route),
    Bootstrap(Route, BootstrapReview),
    Import(Route, ImportReview),
    Entry(Route, ImportEntry),
    Busy(Route, &'static str),
    Complete(Route),
    Failed(Option<Route>, Failure),
    Cancelled(Option<Route>),
}
impl Stage {
    fn route(&self) -> Option<&Route> {
        match self {
            Self::Review(r)
            | Self::Bootstrap(r, _)
            | Self::Import(r, _)
            | Self::Entry(r, _)
            | Self::Busy(r, _)
            | Self::Complete(r) => Some(r),
            Self::Failed(r, _) | Self::Cancelled(r) => r.as_ref(),
            Self::Form
            | Self::ChooserLoading
            | Self::Chooser(_)
            | Self::ChooserChoosing
            | Self::ChooserFailed(_) => None,
        }
    }
}
// A chosen list row only yields public metadata. Reconfirm that it matches
// the current explicitly open project, and rebuild the exact Selection before
// rendering its route for a second, separate open-existing consent.
fn bind_choice_route(
    id: String,
    stored_project: PathBuf,
    selection: Selection,
    current_project: &Path,
) -> StrictResult<Route> {
    if !profile_id_valid(&id) || !canonical_review_matches(current_project, &stored_project) {
        return Err(Failure::Profile);
    }
    let (context, output) = selection.model_limits();
    let route = Route::validate(
        selection.provider(),
        selection.model_id(),
        selection.base_url(),
        &context.to_string(),
        &output.to_string(),
        &stored_project,
        Some(&id),
    )?;
    if route.selection != selection {
        return Err(Failure::Profile);
    }
    Ok(route)
}
fn failed(route: Route, result: StrictResult<Stage>) -> Stage {
    result.unwrap_or_else(|e| Stage::Failed(Some(route), e))
}
fn preflight(backend: Backend, route: Route) -> Stage {
    let keep = route.clone();
    failed(
        keep,
        (|| {
            let manager = backend.manager()?;
            let mut route = route;
            if let Some(id) = route.profile.as_deref() {
                let profile = manager.open_existing(id, &route.project, &route.selection)?;
                // There is no key field until the actual status validates.
                let review = profile.review_import()?;
                route.bind_import(&review)?;
                Ok(Stage::Import(route, review))
            } else {
                let review = manager.plan_fresh(&route.project, route.selection.clone())?;
                route.bind_bootstrap(&review)?;
                Ok(Stage::Bootstrap(route, review))
            }
        })(),
    )
}
fn bootstrap(backend: Backend, route: Route, permit: BootstrapReview) -> Stage {
    let keep = route.clone();
    failed(
        keep,
        (|| {
            backend.verify_fixture_before_bootstrap(&permit)?;
            let dedicated = permit.creates_dedicated_vault();
            let profile = permit.confirm_bootstrap()?;
            backend.verify_fixture_after_bootstrap(dedicated)?;
            let review = profile.review_import()?;
            let mut route = route;
            route.bind_import(&review)?;
            Ok(Stage::Import(route, review))
        })(),
    )
}
fn submit(route: Route, entry: ImportEntry) -> Stage {
    let keep = route.clone();
    failed(
        keep,
        (|| {
            // Adapter re-verifies executable, exact route, sealed DB + OS vault
            // immediately before any secret enters stdin. Success is a storage
            // observation, not model connectivity or a connected stock Agent.
            let profile = entry.submit()?;
            drop(profile); // Release exclusive lease; reopen explicitly by ID.
            Ok(Stage::Complete(route))
        })(),
    )
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
enum KeyEdit {
    Ignore,
    Clear,
    Erase,
    Insert,
}
fn key_edit(key: &str, typed: Option<&str>, shortcut: bool) -> KeyEdit {
    if shortcut {
        return KeyEdit::Ignore;
    }
    match key {
        "escape" => KeyEdit::Clear,
        "backspace" => KeyEdit::Erase,
        "enter" | "tab" | "delete" | "insert" => KeyEdit::Ignore,
        _ => {
            // No clipboard, composed strings, text handler, or IME. Only one
            // printable ASCII byte from a native key event enters the unique
            // adapter buffer. OS/GPUI event memory remains outside our control.
            if typed.is_some_and(|s| s.len() == 1 && (32..=126).contains(&s.as_bytes()[0])) {
                KeyEdit::Insert
            } else {
                KeyEdit::Ignore
            }
        }
    }
}

#[derive(Clone, Copy)]
enum RouteEdit {
    Back,
    Reopen,
    Other,
}

struct Dialog {
    backend: Backend,
    stage: Stage,
    existing: bool,
    handoff: bool,
    id_copied: bool,
    chooser_generation: u64,
    preset: StrictRoutePreset,
    preset_error: bool,
    provider: Field,
    model: Field,
    endpoint: Field,
    context: Field,
    output: Field,
    profile_id: Field,
    focus: FocusHandle,
}
fn input(
    w: &mut Window,
    cx: &mut Context<Dialog>,
    placeholder: &'static str,
    value: &str,
) -> Field {
    let f = cx.new(|cx| InputState::new(w, cx).placeholder(placeholder));
    f.update(cx, |state, cx| {
        state.set_value(value.to_owned(), w, cx);
    });
    f
}
impl Dialog {
    fn new(backend: Backend, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let synthetic = backend.synthetic();
        let endpoint = backend.fixture_endpoint();
        // Only non-secret route fields use InputState. Test-only fixture
        // starts with the exact predetermined route, no credential.
        Self {
            backend,
            stage: Stage::Form,
            existing: false,
            handoff: false,
            id_copied: false,
            chooser_generation: 0,
            preset: StrictRoutePreset::Custom,
            preset_error: false,
            provider: input(
                w,
                cx,
                "自定义服务商 ID",
                if synthetic { "studio" } else { "" },
            ),
            model: input(w, cx, "模型 ID", if synthetic { "test" } else { "" }),
            endpoint: input(w, cx, "https://example.com/v1", &endpoint),
            context: input(w, cx, "上下文 Token", if synthetic { "131072" } else { "" }),
            output: input(w, cx, "最大输出 Token", if synthetic { "1024" } else { "" }),
            profile_id: input(w, cx, "64 位专用配置 ID", ""),
            focus: cx.focus_handle(),
        }
    }
    fn read(f: &Field, cx: &App) -> String {
        f.read(cx).value().to_string()
    }
    fn run_chooser(
        &mut self,
        stage: Stage,
        work: impl FnOnce() -> StrictResult<Stage> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.chooser_generation = self.chooser_generation.wrapping_add(1);
        let generation = self.chooser_generation;
        self.stage = stage;
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or(Err(Failure::Unconfirmed))
                .unwrap_or_else(Stage::ChooserFailed)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.chooser_generation == generation
                    && matches!(s.stage, Stage::ChooserLoading | Stage::ChooserChoosing)
                {
                    s.stage = result;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
    fn browse_profiles(&mut self, cx: &mut Context<Self>) {
        if !self.existing
            || !self.backend.permitted()
            || !matches!(
                self.stage,
                Stage::Form | Stage::Chooser(_) | Stage::ChooserFailed(_)
            )
        {
            return;
        }
        if !self.backend.chooser_available() {
            return;
        }
        let backend = self.backend.clone();
        self.preset_error = false;
        self.run_chooser(
            Stage::ChooserLoading,
            move || {
                let list = backend.list_profiles()?;
                Ok(Stage::Chooser(list))
            },
            cx,
        );
    }
    fn choose_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.backend.permitted() || !matches!(self.stage, Stage::Chooser(_)) {
            return;
        }
        let Stage::Chooser(snapshot) = std::mem::replace(&mut self.stage, Stage::ChooserChoosing)
        else {
            return;
        };
        let project = self.backend.project().to_path_buf();
        self.run_chooser(
            Stage::ChooserChoosing,
            move || {
                let chosen = snapshot.choose(index)?;
                let (id, stored, selection) = chosen.into_parts();
                let route = bind_choice_route(id, stored, selection, &project)?;
                Ok(Stage::Review(route))
            },
            cx,
        );
    }
    fn return_manual(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.stage,
            Stage::ChooserLoading
                | Stage::Chooser(_)
                | Stage::ChooserChoosing
                | Stage::ChooserFailed(_)
        ) {
            return;
        }
        // No operation scans outside the fixed scope or touches the vault.
        // An obsolete read-only worker result must not reopen its UI.
        self.chooser_generation = self.chooser_generation.wrapping_add(1);
        self.preset_error = false;
        self.stage = Stage::Form;
        cx.notify();
    }
    fn choose_preset(&mut self, preset: StrictRoutePreset, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Form) || self.preset == preset {
            return;
        }
        self.preset = preset;
        self.preset_error = false;
        // Explicitly replace non-secret fields. No key field, model request,
        // discovery, or runtime operation runs when a preset is selected.
        self.provider = input(w, cx, "自定义服务商 ID", preset.provider_id());
        self.model = input(w, cx, "模型 ID", "");
        self.endpoint = input(w, cx, "https://example.com/v1", preset.base_url());
        self.context = input(w, cx, "上下文 Token", "");
        self.output = input(w, cx, "最大输出 Token", "");
        cx.notify();
    }
    fn review(&mut self, cx: &mut Context<Self>) {
        if !self.backend.permitted() || !matches!(self.stage, Stage::Form) {
            return;
        }
        let id = Self::read(&self.profile_id, cx);
        let provider = Self::read(&self.provider, cx);
        let endpoint = Self::read(&self.endpoint, cx);
        if self.preset.validate_route(&provider, &endpoint).is_err() {
            self.preset_error = true;
            cx.notify();
            return;
        }
        self.preset_error = false;
        let route = Route::validate(
            &provider,
            &Self::read(&self.model, cx),
            &endpoint,
            &Self::read(&self.context, cx),
            &Self::read(&self.output, cx),
            self.backend.project(),
            self.existing.then_some(id.as_str()),
        );
        self.stage = match route {
            Ok(r) => Stage::Review(r),
            Err(e) => Stage::Failed(None, e),
        };
        cx.notify();
    }
    fn run(
        &mut self,
        route: Route,
        label: &'static str,
        work: impl FnOnce() -> Stage + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.stage = Stage::Busy(route, label);
        let fallback = self.stage.route().cloned();
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or(Stage::Failed(fallback, Failure::Unconfirmed))
        });
        cx.spawn(async move |this, cx| {
            let stage = task.await;
            let _ = this.update(cx, |dialog, cx| {
                dialog.stage = stage;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn confirm_route(&mut self, cx: &mut Context<Self>) {
        if !self.backend.permitted() || !matches!(self.stage, Stage::Review(_)) {
            return;
        }
        let Stage::Review(route) = std::mem::replace(&mut self.stage, Stage::Form) else {
            return;
        };
        let backend = self.backend.clone();
        self.run(
            route.clone(),
            "正在核验专用运行时、配置及目标",
            move || preflight(backend, route),
            cx,
        );
    }
    fn confirm_create(&mut self, cx: &mut Context<Self>) {
        if !self.backend.permitted() || !matches!(self.stage, Stage::Bootstrap(_, _)) {
            return;
        }
        let Stage::Bootstrap(route, permit) = std::mem::replace(&mut self.stage, Stage::Form)
        else {
            return;
        };
        let backend = self.backend.clone();
        self.run(
            route.clone(),
            "正在创建独立加密配置并核验无秘密状态",
            move || bootstrap(backend, route, permit),
            cx,
        );
    }
    fn confirm_import(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.backend.permitted() || !matches!(self.stage, Stage::Import(_, _)) {
            return;
        }
        let Stage::Import(route, review) = std::mem::replace(&mut self.stage, Stage::Form) else {
            return;
        };
        // Unique adapter permit and zeroizing buffer are allocated only now,
        // after exact native status and a separate user confirmation.
        self.stage = Stage::Entry(route, review.confirm());
        self.focus.focus(w);
        cx.notify();
    }
    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if !self.backend.permitted() {
            cx.stop_propagation();
            return;
        }
        let fixture_key = self.backend.fixture_key();
        let Stage::Entry(_, entry) = &mut self.stage else {
            return;
        };
        let k = &event.keystroke;
        let typed = k.key_char.as_deref();
        let shortcut =
            k.modifiers.control || k.modifiers.alt || k.modifiers.platform || k.modifiers.function;
        match key_edit(k.key.as_str(), typed, shortcut) {
            KeyEdit::Clear => entry.clear(),
            KeyEdit::Erase => entry.erase(),
            KeyEdit::Ignore => {}
            KeyEdit::Insert => {
                if let Some(ch) = typed {
                    // In the test-only window, reject every nonfixture byte.
                    // Even accidental typing cannot send a real credential.
                    if fixture_key.is_none_or(|key| {
                        key.as_bytes().get(entry.len()).copied() == Some(ch.as_bytes()[0])
                    }) {
                        let _ = entry.push(ch);
                    }
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
    fn can_launch_session(&self) -> bool {
        let route_ready = self
            .stage
            .route()
            .is_some_and(|r| r.profile.as_deref().is_some_and(profile_id_valid));
        let reviewed = matches!(self.stage, Stage::Complete(_))
            || (self.existing && matches!(self.stage, Stage::Import(..)));
        if !route_ready || !reviewed || !self.backend.permitted() {
            return false;
        }
        match &self.backend {
            Backend::Production { mode, .. } => {
                release_available_for(*mode) && crate::strict_session_ui::available_for(*mode)
            }
            #[cfg(all(test, unix))]
            Backend::Fixture(_) => false,
            #[cfg(all(test, windows))]
            Backend::WindowsFixture(f) => f.session_flow(),
        }
    }

    fn launch_session(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_launch_session() {
            return;
        }
        let Some(route) = self.stage.route().cloned() else {
            return;
        };
        let Some(id) = route.profile.clone() else {
            return;
        };
        // Drop an unused ImportReview lease before the session worker opens
        // the same exact profile. No key buffer or current Profile is passed.
        self.stage = Stage::Cancelled(Some(route.clone()));
        match &self.backend {
            Backend::Production { studio, mode, .. } => {
                if !release_available_for(*mode) || !crate::strict_session_ui::available_for(*mode)
                {
                    self.stage = Stage::Failed(Some(route), Failure::Disabled);
                    cx.notify();
                    return;
                }
                if crate::strict_session_ui::open_for_mode(
                    *mode,
                    studio.clone(),
                    route.project.clone(),
                    id,
                    route.selection.clone(),
                    cx,
                )
                .is_ok()
                {
                    w.remove_window();
                } else {
                    self.stage = Stage::Failed(Some(route), Failure::Launch);
                    cx.notify();
                }
            }
            #[cfg(all(test, unix))]
            Backend::Fixture(_) => {
                self.stage = Stage::Failed(Some(route), Failure::Disabled);
                cx.notify();
            }
            #[cfg(all(test, windows))]
            Backend::WindowsFixture(fixture) => {
                let fixture = fixture.clone();
                let factory = fixture.clone();
                let reviewed = route.clone();
                let factory_id = id.clone();
                let handle = crate::strict_session_ui::open_test(
                    fixture.studio().to_path_buf(),
                    route.project.clone(),
                    id,
                    route.selection.clone(),
                    fixture.edit_flow(),
                    move || {
                        factory.start_session(&factory_id, &reviewed.project, &reviewed.selection)
                    },
                    cx,
                );
                match handle {
                    Ok(handle) => {
                        let project = route.project.clone();
                        let revoke = fixture.clone();
                        let expect_empty = fixture.uses_dedicated_vault();
                        self.handoff = true;
                        fixture.record("session_window_open", 0);
                        cx.spawn(async move |_, cx| {
                            let result = crate::strict_session_ui::verify_hosted_session_window(
                                handle,
                                cx,
                                project,
                                expect_empty,
                                move || revoke.revoke_fixture_vault(),
                            )
                            .await;
                            if let Err(e) = result {
                                fixture.record("session_failed", 0);
                                eprintln!("Hosted synthetic strict session verifier failed: {e:#}");
                            } else {
                                fixture.mark_session_verified();
                            }
                            let _ = handle.update(cx, |_, w, _| w.remove_window());
                        })
                        .detach();
                        w.remove_window();
                    }
                    Err(_) => {
                        self.stage = Stage::Failed(Some(route), Failure::Launch);
                        cx.notify();
                    }
                }
            }
        }
    }

    fn clear_key(&mut self, cx: &mut Context<Self>) {
        if let Stage::Entry(_, entry) = &mut self.stage {
            entry.clear();
            cx.notify();
        }
    }
    fn confirm_submit(&mut self, cx: &mut Context<Self>) {
        if !self.backend.permitted()
            || !matches!(&self.stage, Stage::Entry(_, entry) if entry.len() >= 8)
        {
            return;
        }
        let Stage::Entry(route, entry) = std::mem::replace(&mut self.stage, Stage::Form) else {
            return;
        };
        // Move, never clone, the unique zeroizing adapter buffer into its
        // one-shot worker. No ordinary Studio job/status/store is involved.
        self.run(
            route.clone(),
            "正在执行一次严格加密录入",
            move || submit(route, entry),
            cx,
        );
    }
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Busy(..)) {
            return;
        }
        let route = self.stage.route().cloned();
        // Dropping Entry zeroizes; dropping others releases exclusive lease.
        self.stage = Stage::Cancelled(route);
        cx.notify();
    }
    fn copy_profile_id(&mut self, cx: &mut Context<Self>) {
        // Only the validated public identifier on a successful receipt, not
        // route fields or any masked-entry data, may reach the clipboard.
        let Stage::Complete(route) = &self.stage else {
            return;
        };
        let Some(id) = route.profile.as_deref().filter(|id| profile_id_valid(id)) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(id.to_owned()));
        self.id_copied = true;
        cx.notify();
    }
    fn clear_exposed_route(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Failed(_, Failure::RouteContainsSecret)) {
            return;
        }
        // Replace ordinary input entities, not merely their text, so a
        // previous mistaken public field is not recoverable through undo.
        // This does not erase disk or rotate the user's existing key.
        self.provider = input(w, cx, "自定义服务商 ID", "");
        self.model = input(w, cx, "模型 ID", "");
        self.endpoint = input(w, cx, "https://example.com/v1", "");
        self.context = input(w, cx, "上下文 Token", "");
        self.output = input(w, cx, "最大输出 Token", "");
        self.profile_id = input(w, cx, "64 位专用配置 ID", "");
        self.existing = false;
        self.id_copied = false;
        self.preset = StrictRoutePreset::Custom;
        self.preset_error = false;
        self.stage = Stage::Form;
        cx.notify();
    }
    fn edit_route(&mut self, mode: RouteEdit, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Busy(..) | Stage::Entry(..)) {
            return;
        }
        let route = self.stage.route().cloned();
        self.id_copied = false;
        match mode {
            RouteEdit::Back => {}
            RouteEdit::Reopen => {
                if let Some(route) = route.as_ref()
                    && let Some(id) = route.profile.as_deref()
                {
                    // The explicit chooser may have reviewed another
                    // route. Refill only its non-secret fields; do not
                    // assume previous manual inputs matched this ID.
                    self.profile_id = input(w, cx, "64 位专用配置 ID", id);
                    self.provider = input(w, cx, "自定义服务商 ID", &route.provider);
                    self.model = input(w, cx, "模型 ID", &route.model);
                    self.endpoint = input(w, cx, "https://example.com/v1", &route.endpoint);
                    self.context = input(w, cx, "上下文 Token", &route.context.to_string());
                    self.output = input(w, cx, "最大输出 Token", &route.output.to_string());
                    self.preset = StrictRoutePreset::Custom;
                    self.preset_error = false;
                    self.existing = true;
                }
            }
            RouteEdit::Other => {
                self.existing = false;
                self.profile_id.update(cx, |i, cx| i.set_value("", w, cx));
            }
        }
        self.stage = Stage::Form;
        cx.notify();
    }
}

fn preset_button_label(preset: StrictRoutePreset) -> &'static str {
    match preset {
        StrictRoutePreset::OpenAi => "OpenAI",
        StrictRoutePreset::DeepSeek => "DeepSeek",
        StrictRoutePreset::OpenRouter => "OpenRouter",
        StrictRoutePreset::GeminiCompatible => "Gemini 兼容",
        StrictRoutePreset::Ollama => "Ollama 本机",
        StrictRoutePreset::Custom => "自定义",
    }
}
fn preset_control_id(preset: StrictRoutePreset) -> &'static str {
    match preset {
        StrictRoutePreset::OpenAi => "strict-preset-openai",
        StrictRoutePreset::DeepSeek => "strict-preset-deepseek",
        StrictRoutePreset::OpenRouter => "strict-preset-openrouter",
        StrictRoutePreset::GeminiCompatible => "strict-preset-gemini",
        StrictRoutePreset::Ollama => "strict-preset-ollama",
        StrictRoutePreset::Custom => "strict-preset-custom",
    }
}

fn choose_profile_button(cx: &Context<Dialog>, index: usize) -> Stateful<Div> {
    let id = SharedString::from(format!("strict-profile-pick-{index}"));
    let button = row();
    #[cfg(all(test, windows))]
    let button = {
        let record_id = id.clone();
        button.on_children_prepainted(move |bounds, w, _| {
            if let Some(label) = bounds.first() {
                let p = label.center();
                strict::record_windows_gui_control(
                    record_id.as_ref(),
                    f32::from(p.x) * w.scale_factor(),
                    f32::from(p.y) * w.scale_factor(),
                );
            }
        })
    };
    button
        .id(id)
        .cursor_pointer()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(LINE))
        .bg(white())
        .text_color(rgb(BLUE))
        .px_3()
        .py_2()
        .text_size(px(13.))
        .hover(|d| d.bg(rgb(TINT)))
        .child("审核此配置")
        .on_click(cx.listener(move |s, _, _, cx| s.choose_profile(index, cx)))
}
fn chooser_date(seconds: Option<u64>) -> String {
    seconds
        .and_then(|n| i64::try_from(n).ok())
        .and_then(|n| chrono::DateTime::from_timestamp(n, 0))
        .map(|d| format!("文件系统创建日期（参考）{}", d.format("%Y-%m-%d")))
        .unwrap_or_else(|| "创建日期未知".into())
}

fn action(
    cx: &Context<Dialog>,
    id: &'static str,
    label: &'static str,
    primary: bool,
    f: impl Fn(&mut Dialog, &mut Window, &mut Context<Dialog>) + 'static,
) -> Stateful<Div> {
    let button = row();
    #[cfg(all(test, windows))]
    let button = button.on_children_prepainted(move |bounds, w, _| {
        if let Some(label) = bounds.first() {
            let p = label.center();
            strict::record_windows_gui_control(
                id,
                f32::from(p.x) * w.scale_factor(),
                f32::from(p.y) * w.scale_factor(),
            );
        }
    });
    button
        .id(id)
        .cursor_pointer()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(if primary { BLUE } else { LINE }))
        .bg(rgb(if primary { BLUE } else { 0xFFFFFF }))
        .text_color(if primary { white() } else { rgb(INK).into() })
        .px_3()
        .py_2()
        .text_size(px(13.))
        .hover(move |d| d.bg(rgb(if primary { 0x1D4ED8 } else { TINT })))
        .child(label)
        .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}
fn mask_element() -> Div {
    let element = div();
    #[cfg(all(test, windows))]
    let element = element.on_children_prepainted(|bounds, w, _| {
        if let Some(label) = bounds.first() {
            let p = label.center();
            strict::record_windows_gui_control(
                "strict-masked-entry",
                f32::from(p.x) * w.scale_factor(),
                f32::from(p.y) * w.scale_factor(),
            );
        }
    });
    element
}
fn route_card(route: &Route, mode: RuntimeMode) -> Div {
    card()
        .gap_2()
        .child(title("只为此专用配置授权"))
        .child(hint(mode.label()))
        .child(hint(format!("项目：{}", route.project.display())).whitespace_normal())
        .child(hint(format!("服务商与模型：{}", route.model_key())).whitespace_normal())
        .child(hint(format!("Base URL：{}", route.endpoint)).whitespace_normal())
        .child(hint(format!("上下文 {} Token · 最大输出 {} Token", route.context, route.output)))
        .child(hint(format!("专用配置 ID：{}", route.profile.as_deref().unwrap_or("待规划创建"))).whitespace_normal())
        .child(hint(if mode == RuntimeMode::ExactEditV3 { "OpenAI Chat Completions；只允许项目内 read/write/strict_edit 并逐次审批，需完整核对原文、新文与 SHA；无普通 OMP 回退。" } else { "OpenAI Chat Completions；只允许项目内文件读取/写入并逐次审批，无 shell、MCP、Skills、扩展、OAuth 或普通 OMP 回退。" }))
}

impl Render for Dialog {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = col()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .bg(white())
            .p_5()
            .gap_3()
            .child(title("独立严格配置 · 实验原型"))
            .when(self.backend.mode() == RuntimeMode::ExactEditV3, |d| {
                d.child(pill("v3 精确编辑 · 独立配置范围，不迁移 v2"))
            });
        if !self.handoff {
            self.backend.report_stage(&self.stage, self.preset_error);
        }
        if self.backend.real_fixture() {
            body = body.child(pill("真实固定 Windows 实验 OMP · hosted 合成凭据测试"));
        } else if self.backend.synthetic() {
            body = body.child(pill("合成测试 · 不访问真实凭据库或模型服务"));
        }
        if !self.backend.permitted() {
            return body.child(text("尚未启用；不会采集秘密或启动运行时。"));
        }
        let mut content = col().gap_3().min_w_0().w_full();
        if !matches!(self.stage, Stage::Failed(_, Failure::RouteContainsSecret)) {
            if let Some(route) = self.stage.route() {
                content = content.child(route_card(route, self.backend.mode()));
            }
        }
        match &self.stage {
            Stage::Form => {
                content=content
                    .child(hint("当前项目：".to_owned()+&self.backend.project().display().to_string()))
                    .child(hint("只填写非秘密模型配置；不要在此输入 API Key，误填请清除。审核专用目标及运行时后才可单独录入密钥。"))
                    .child(row().flex_wrap().gap_2()
                        .child(action(cx,"strict-new","创建新专用配置",!self.existing,|s,_,cx|{s.existing=false;cx.notify();}))
                        .child(action(cx,"strict-existing","打开已有专用配置",self.existing,|s,_,cx|{s.existing=true;cx.notify();})))
                    .when(self.existing,|d|d
                        .when(self.backend.chooser_available(), |d|d.child(action(cx,"strict-browse-profiles","浏览本地专用配置",true,|s,_,cx|s.browse_profiles(cx)))
                            .child(hint("只读取受保护的公开清单；不读取密钥，不检查系统凭据，不启动运行时或联网。")))
                        .child(hint("也可手动输入已知 64 位专用配置 ID，并审核相同项目、服务商、模型与地址。"))
                        .child(Input::new(&self.profile_id).w_full()))
                    .child(hint("兼容接口预设（更换清空模型与限制，不查询、不登录）"))
                    .child(row().flex_wrap().gap_2().children(StrictRoutePreset::ALL.into_iter().map(|preset| {
                        action(cx, preset_control_id(preset), preset_button_label(preset), self.preset == preset, move |s,w,cx| s.choose_preset(preset,w,cx))
                    })))
                    .child(hint(format!("{}：{}", self.preset.label(), self.preset.description())))
                    .when(self.preset_error, |d| d.child(text("服务商 ID 或 Base URL 不符合当前预设。请核对；自定义地址请选择自定义。Ollama 仅允许数字环回 /v1。").text_color(rgb(RED))))
                    .child(hint("服务商 ID（非密钥）")).child(Input::new(&self.provider).w_full())
                    .child(hint("模型 ID")).child(Input::new(&self.model).w_full())
                    .child(hint("Base URL（无用户名、密码、查询参数或密钥）")).child(Input::new(&self.endpoint).w_full())
                    .child(row().gap_3()
                        .child(col().flex_1().child(hint("上下文 Token")).child(Input::new(&self.context).w_full()))
                        .child(col().flex_1().child(hint("最大输出 Token")).child(Input::new(&self.output).w_full())))
                    .child(hint("当前仅支持项目内读写文件、逐次审批。不提供未验证的只读模式。"));
            }
            Stage::ChooserLoading | Stage::ChooserChoosing => {
                content = content
                    .child(pill(if matches!(self.stage, Stage::ChooserLoading) {
                        "正在读取本地公开清单"
                    } else {
                        "正在重新核验选中的公开清单"
                    }))
                    .child(hint(
                        "仅后台读取受保护的有限本地元数据；不会核验凭据或启动程序。",
                    ))
                    .child(action(
                        cx,
                        "strict-chooser-back",
                        "取消并返回手动输入",
                        false,
                        |s, _, cx| s.return_manual(cx),
                    ));
            }
            Stage::Chooser(list) => {
                content = content
                    .child(title("已有专用配置"))
                    .child(hint(format!("当前范围：{}；不会扫描或迁移其他模式。", self.backend.mode().label())))
                    .child(hint("此列表只显示本地清单身份后缀和可用的参考日期。不是账号登录、凭据或模型连接证明；只有选中一行后才会显示公开路由供审核。"))
                    .child(row().gap_2()
                        .child(action(cx,"strict-chooser-refresh","重新读取本地清单",false,|s,_,cx|s.browse_profiles(cx)))
                        .child(action(cx,"strict-chooser-back","返回手动输入",false,|s,_,cx|s.return_manual(cx))))
                    .when(list.omitted_count() > 0, |d|d.child(hint(format!("已忽略 {} 项不符合受保护清单要求的记录。不会自动修复或迁移。",list.omitted_count()))))
                    .when(list.rows().is_empty(), |d|d.child(hint("未找到通过本地清单检查的专用配置。可返回手动输入或创建新的独立配置。")));
                for (index, item) in list.rows().iter().enumerate() {
                    content = content.child(
                        card().w_full().child(
                            row()
                                .w_full()
                                .justify_between()
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(text(format!("配置 …{}", item.id_suffix())))
                                        .child(hint(chooser_date(item.created_unix_seconds())))
                                        .child(hint(item.status_text())),
                                )
                                .child(choose_profile_button(cx, index).flex_shrink_0()),
                        ),
                    );
                }
            }
            Stage::ChooserFailed(failure) => {
                content = content.child(text(failure.label()).text_color(rgb(RED)))
                    .child(hint("本地清单可能不可用、已变化或属于不同项目。未读取凭据或启动运行时；不会自动修复、重新连接或迁移。"))
                    .child(row().gap_2()
                        .child(action(cx,"strict-chooser-refresh","重新读取本地清单",false,|s,_,cx|s.browse_profiles(cx)))
                        .child(action(cx,"strict-chooser-back","返回手动输入",false,|s,_,cx|s.return_manual(cx))));
            }
            Stage::Review(_) => {
                content=content.child(hint("核对上述公开路由没有误填 API Key 或密码。只有确认精确项目、地址和模型后才检查独立固定运行时；此步尚不录入密钥，不调用模型，不修改已有凭据。"))
                    .child(row().flex_wrap().gap_2()
                        .child(action(cx,"strict-preflight","确认并核验专用配置",true,|s,_,cx|s.confirm_route(cx)))
                        .child(action(cx,"strict-edit","返回修改",false,|s,w,cx|s.edit_route(RouteEdit::Back,w,cx))));
            }
            Stage::Bootstrap(_, permit) => {
                content=content.child(pill(if self.backend.real_fixture() {"已核验真实固定 Windows 实验 OMP（合成凭据测试）"} else if self.backend.synthetic() {"已核验固定合成进程（非真实凭据库）"} else {"已核验固定专用运行时"}))
                    .child(hint(if permit.creates_dedicated_vault() {
                        "确认后仅创建此专用配置的独立加密数据库与唯一系统凭据库主密钥；由经审核的专用运行时内部生成，无需输入主密钥。不会读取、迁移或改动普通 OMP 凭据槽。若创建结果无法确认，保留该专用配置 ID，勿盲目重试。"
                    } else {
                        "确认后仅创建一个新的专用加密配置；此旧版协议需要现有系统凭据库，不迁移、清除或覆盖既有数据库。若创建结果无法确认，保留该配置 ID，勿盲目重试。"
                    }))
                    .child(row().flex_wrap().gap_2()
                        .child(action(cx,"strict-create","确认创建独立加密配置",true,|s,_,cx|s.confirm_create(cx)))
                        .child(action(cx,"strict-cancel-plan","取消",false,|s,_,cx|s.cancel(cx))));
            }
            Stage::Import(_, permit) => {
                content=content.child(pill(if self.backend.real_fixture() {"真实严格状态通过：hosted 合成 OS vault 与已封存库已核验"} else if self.backend.synthetic() {"合成严格状态标记通过 · 非真实 OS vault"} else if permit.uses_dedicated_vault() {"严格状态已核验：本专用配置独立 OS vault 与已封存凭据库"} else {"严格状态已核验：现有 OS vault 与已封存凭据库"}))
                    .child(hint("此操作只针对上述专用配置，可能替换其中该服务商的一个已封存 API Key。已发生的写入不能通过关闭窗口撤销。"))
                    .child(hint("不会读取或显示既有密钥，不迁移普通凭据库，不回退到普通导入。"))
                    .child(row().flex_wrap().gap_2()
                        .child(action(cx,"strict-entry-consent","确认一次目标，继续隔离录入",true,|s,w,cx|s.confirm_import(w,cx)))
                        .child(action(cx,"strict-cancel-import","取消",false,|s,_,cx|s.cancel(cx))))
                    .when(self.existing && self.can_launch_session(),|d|d
                        .child(hint("已审核已有专用配置。也可不改动凭据，打开独立严格对话并单独确认会话启动；凭据若不可用将拒绝，不回退。"))
                        .child(action(cx,"strict-launch-existing-session","不改密钥，打开独立严格对话",false,|s,w,cx|s.launch_session(w,cx))));
            }
            Stage::Entry(_, entry) => {
                let mask = if entry.len() == 0 {
                    "点击此处，逐字键入 API Key".to_owned()
                } else {
                    "●".repeat(entry.len().min(24))
                };
                content=content.child(hint("单独的遮罩控件，仅支持可打印 ASCII。禁止复制、粘贴、输入法、明文显示和撤销历史。Esc 清空，Backspace 删除。"))
                    .child(hint("此设计不防止操作系统输入记录、同用户调试器或内存攻击；不承诺 RAM 隔离。"))
                    .child(mask_element().id("strict-masked-entry").track_focus(&self.focus).p_3()
                        .border_1().border_color(rgb(BLUE)).rounded(px(8.)).cursor_pointer()
                        .on_mouse_down(MouseButton::Left,cx.listener(|s,_,w,cx|{s.focus.focus(w);cx.stop_propagation();}))
                        .on_key_down(cx.listener(|s,e:&KeyDownEvent,_,cx|s.key(e,cx))).child(mask))
                    .child(row().flex_wrap().gap_2()
                        .when(entry.len()>=8,|d|d.child(action(cx,"strict-submit","确认严格录入一次",true,|s,_,cx|s.confirm_submit(cx))))
                        .child(action(cx,"strict-clear","清空",false,|s,_,cx|s.clear_key(cx)))
                        .child(action(cx,"strict-cancel-entry","取消",false,|s,_,cx|s.cancel(cx))));
            }
            Stage::Busy(_, label) => {
                content=content.child(pill(*label))
                    .child(hint("后台有界执行。不会自动重试、启动普通 OMP 或降低凭据保护。关闭窗口不能撤销已经执行的写入。"));
            }
            Stage::Complete(_) => {
                content=content.child(text(if self.backend.real_fixture() {"真实 Windows OMP 确认合成 API Key 严格加密导入成功"} else if self.backend.synthetic() {"合成导入成功（未访问真实 OS vault 或商业模型）"} else {"运行时确认专用 API Key 严格加密导入成功"}).text_color(rgb(GREEN)))
                    .child(hint("这不是模型连接测试或永久安全证明。专用配置尚未接入普通会话；本原型不会自动启动模型。请保留专用配置 ID，可复制到私人记录；它不是 API Key。"))
                    .child(row().flex_wrap().gap_2()
                        .child(action(cx,"strict-copy-profile",if self.id_copied {"已复制配置 ID"} else {"复制配置 ID"},false,|s,_,cx|s.copy_profile_id(cx)))
                        .child(action(cx,"strict-reopen","重新审核并打开此专用配置",false,|s,w,cx|s.edit_route(RouteEdit::Reopen,w,cx)))
                        .child(action(cx,"strict-other","选择另一个专用配置",false,|s,w,cx|s.edit_route(RouteEdit::Other,w,cx))))
                    .when(self.can_launch_session(),|d|d
                        .child(hint("独立严格对话使用上述精确专用配置，不读取或注入明文，不切换普通会话。进入后仍须逐次审批文件操作。"))
                        .child(action(cx,"strict-launch-session","打开独立严格对话（须确认启动）",true,|s,w,cx|s.launch_session(w,cx))));
            }
            Stage::Failed(_, Failure::RouteContainsSecret) => {
                content = content
                    .child(text(Failure::RouteContainsSecret.label()).text_color(rgb(RED)))
                    .child(hint("密钥可能误填到了公开的服务商、模型或 URL 字段。为避免再次显示，暂不展示配置内容。请考虑撤销或轮换可能泄露的密钥，再用非秘密字段新建配置。已保存的旧配置不会自动删除或修改。"))
                    .child(action(cx,"strict-clear-exposed-route","清空表单并创建新配置（不删除旧配置）",false,|s,w,cx|s.clear_exposed_route(w,cx)));
            }
            Stage::Failed(_, failure) => {
                content=content.child(text(failure.label()).text_color(rgb(RED)))
                    .child(hint("未确认则先核对上方专用配置 ID；不会自动重试、回退、导出或迁移。未进入遮罩录入时 Studio 未采集秘密。"))
                    .child(action(cx,"strict-fail-edit","检查或重新审核配置",false,|s,w,cx|s.edit_route(RouteEdit::Reopen,w,cx)));
            }
            Stage::Cancelled(_) => {
                content = content
                    .child(hint(
                        "已取消；未提交的密钥缓冲已清除。已创建的独立配置不会被自动删除。",
                    ))
                    .child(action(
                        cx,
                        "strict-cancel-edit",
                        "返回配置",
                        false,
                        |s, w, cx| s.edit_route(RouteEdit::Reopen, w, cx),
                    ));
            }
        }
        body.child(
            div()
                .id("strict-prototype-scroll")
                .min_h_0()
                .min_w_0()
                .w_full()
                .flex_1()
                .overflow_y_scroll()
                .child(content),
        )
        .when(matches!(self.stage, Stage::Form), |d| {
            d.child(
                row()
                    .w_full()
                    .flex_shrink_0()
                    .child(
                        action(cx, "strict-review", "审核配置", true, |s, _, cx| {
                            s.review(cx)
                        })
                        .flex_1(),
                    )
                    .child(
                        action(cx, "strict-form-cancel", "取消", false, |_, w, _| {
                            w.remove_window()
                        })
                        .flex_shrink_0(),
                    ),
            )
        })
    }
}
#[cfg(all(test, windows))]
pub(super) fn open_windows_fixture(
    fixture: std::sync::Arc<strict::WindowsGuiFixture>,
    cx: &mut App,
) -> StrictResult<()> {
    open_window(Backend::WindowsFixture(fixture), cx)
}
fn open_window(backend: Backend, cx: &mut App) -> StrictResult<()> {
    if !backend.permitted() {
        return Err(Failure::Disabled);
    }
    // Keep the review footer within common laptop working areas; the route
    // fields scroll independently on smaller or high-DPI displays.
    let bounds = Bounds::centered(None, size(px(860.), px(620.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(600.), px(500.))),
            titlebar: Some(TitlebarOptions {
                title: Some("OMP Studio · 独立严格配置原型".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |w, cx| {
            let dialog = cx.new(|cx: &mut Context<Dialog>| Dialog::new(backend, w, cx));
            cx.new(|cx| Root::new(dialog, w, cx))
        },
    )
    .map_err(|_| Failure::Launch)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(all(unix, target_os = "linux"))]
    use super::{Backend, open_window};
    use super::{
        KeyEdit, Route, Stage, canonical_review_matches, key_edit, profile_id_valid,
        release_available, strict,
    };
    #[cfg(all(unix, target_os = "linux"))]
    use crate::{Application, Duration, StudioAssets, Theme, ThemeMode, Timer};
    use std::path::Path;
    #[cfg(windows)]
    #[test]
    #[ignore = "actual unsigned Phase16 candidate and disposable hosted synthetic vault only"]
    fn native_windows_v3_edit_fixture() {
        use crate::{Application, StudioAssets, Theme, ThemeMode};
        use gpui::prelude::*;
        let fixture = std::sync::Arc::new(strict::WindowsGuiFixture::new_for_edit_session());
        let verify = fixture.clone();
        Application::new().with_assets(StudioAssets).run(move |cx| {
            gpui_component::init(cx);
            crate::composer_keys::bind(cx);
            Theme::change(ThemeMode::Light, None, cx);
            super::super::strict_install_ui::open_install_fixture(fixture, cx).unwrap();
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
        assert!(
            verify.import_and_session_verified(),
            "actual v3 edit fixture proof missing"
        );
    }
    #[test]
    fn release_gate_and_strict_profile_id() {
        assert!(!release_available());
        assert!(!strict::production_available());
        assert!(profile_id_valid(&"a9".repeat(32)));
        assert!(!profile_id_valid(&"A".repeat(64)));
        assert!(!profile_id_valid(&"a".repeat(63)));
        assert!(!profile_id_valid("../existing"));
        // Background Stage moves the adapter permit/key buffer, not a raw
        // native StrictSession or Windows Job Object handle.
        fn assert_send<T: Send>() {}
        assert_send::<Stage>();
    }
    #[test]
    fn canonical_review_accepts_equivalent_path_spelling_without_weaker_identity() {
        let dir = tempfile::tempdir().unwrap();
        let canonical = dir.path().canonicalize().unwrap();
        assert!(canonical_review_matches(dir.path(), &canonical));
        assert!(!canonical_review_matches(
            &dir.path().join("missing"),
            &canonical
        ));
        let other = tempfile::tempdir().unwrap();
        assert!(!canonical_review_matches(other.path(), &canonical));
        #[cfg(windows)]
        if let Some(normal) = canonical.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
            assert!(canonical_review_matches(Path::new(normal), &canonical));
        }
    }
    #[test]
    fn chooser_route_requires_current_exact_project_and_public_identity() {
        let project = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let canonical = project.path().canonicalize().unwrap();
        let selection = strict::Selection::new(
            "studio",
            "test",
            "https://fixture.example.invalid/v1",
            4096,
            512,
        )
        .unwrap();
        let id = "a9".repeat(32);
        assert!(
            super::bind_choice_route(
                id.clone(),
                canonical.clone(),
                selection.clone(),
                project.path()
            )
            .is_ok()
        );
        assert!(
            super::bind_choice_route(
                id.clone(),
                canonical.clone(),
                selection.clone(),
                other.path()
            )
            .is_err()
        );
        assert!(
            super::bind_choice_route("not-a-profile".into(), canonical, selection, project.path())
                .is_err()
        );
    }
    #[test]
    fn explicit_route_and_masked_key_rules() {
        assert!(
            crate::strict_route_presets::StrictRoutePreset::Custom
                .validate_route("studio", "http://127.0.0.1:53123/v1")
                .is_ok()
        );
        let r = Route::validate(
            "studio",
            "test",
            "https://FIXTURE.example.invalid:443/v1/",
            "4096",
            "512",
            Path::new("/fixture"),
            None,
        )
        .unwrap();
        assert_eq!(r.endpoint, "https://fixture.example.invalid/v1");
        assert!(
            Route::validate(
                "studio",
                "test",
                "https://x.invalid/v1?key=x",
                "4096",
                "512",
                Path::new("/fixture"),
                None
            )
            .is_err()
        );
        assert!(
            Route::validate(
                "studio",
                "test",
                "https://x.invalid/v1",
                "4096",
                "512",
                Path::new("/fixture"),
                Some("malformed")
            )
            .is_err()
        );
        assert_eq!(key_edit("v", Some("v"), true), KeyEdit::Ignore);
        assert_eq!(key_edit("c", Some("c"), true), KeyEdit::Ignore);
        assert_eq!(key_edit("z", Some("z"), true), KeyEdit::Ignore);
        assert_eq!(key_edit("insert", Some("x"), false), KeyEdit::Ignore);
        assert_eq!(key_edit("x", Some("abc"), false), KeyEdit::Ignore);
        assert_eq!(key_edit("x", Some("中"), false), KeyEdit::Ignore);
        assert_eq!(key_edit("x", Some("x"), false), KeyEdit::Insert);
        assert_eq!(key_edit("escape", None, false), KeyEdit::Clear);
        assert_eq!(key_edit("backspace", None, false), KeyEdit::Erase);
        assert_eq!(key_edit("enter", None, false), KeyEdit::Ignore);
    }

    #[cfg(all(unix, target_os = "linux"))]
    #[test]
    #[ignore = "actual native GPUI synthetic Xvfb fixture requires explicit local GUI clicks; never real vault"]
    fn native_strict_gui_fixture() {
        let fixture = std::sync::Arc::new(strict::GuiFixture::new());
        let test = fixture.clone();
        Application::new().with_assets(StudioAssets).run(move |cx| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Light, None, cx);
            open_window(Backend::Fixture(fixture), cx).unwrap();
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.spawn(async |cx| {
                        Timer::after(Duration::from_millis(10)).await;
                        let _ = cx.update(|cx| {
                            if cx.windows().is_empty() {
                                cx.quit();
                            }
                        });
                    })
                    .detach();
                }
            })
            .detach();
            cx.activate(true);
        });
        assert!(
            test.imported_once(),
            "synthetic adapter import did not complete"
        );
    }
}
