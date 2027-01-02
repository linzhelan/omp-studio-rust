//! Single composer input contract for the main chat, independent chat and
//! native test probe. GPUI/OS normally consumes IME candidate keystrokes;
//! the application must also reject every send/complete/newline entry point.
use gpui::{App, Entity, EntityInputHandler, Focusable, KeyBinding, Window};
use gpui_component::input::{Enter, InputState};

gpui::actions!(studio, [SendPrompt, CompleteComposer, ComposerNewline]);

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", CompleteComposer, Some("StudioPrompt > Input")),
        KeyBinding::new("enter", SendPrompt, Some("StudioPrompt > Input")),
        KeyBinding::new("ctrl-enter", SendPrompt, Some("StudioPrompt > Input")),
        KeyBinding::new("cmd-enter", SendPrompt, Some("StudioPrompt > Input")),
        KeyBinding::new("shift-enter", ComposerNewline, Some("StudioPrompt > Input")),
    ]);
}

/// The actual GPUI input's marked range is the primary composition signal.
/// In Windows also check the focused input thread's IMM preedit: this covers
/// the interval in which the platform already has composition data but GPUI
/// has not yet applied a marked range. An open IME with no preedit is not a
/// composition; don't block normal Enter merely because Chinese IME is open.
pub fn is_composing(input: &Entity<InputState>, w: &mut Window, cx: &mut App) -> bool {
    if input.update(cx, |state, cx| {
        EntityInputHandler::marked_text_range(state, w, cx).is_some()
    }) {
        return true;
    }
    w.is_window_active() && input.read(cx).focus_handle(cx).is_focused(w) && native_preedit()
}

/// Keep GPUI's own Enter implementation (caret/undo/multiline behavior),
/// while preventing Shift+Enter from replacing an uncommitted marked range.
pub fn newline(input: &Entity<InputState>, w: &mut Window, cx: &mut App) {
    if !is_composing(input, w, cx) {
        w.dispatch_action(Box::new(Enter { secondary: false }), cx);
    }
}

#[cfg(not(windows))]
fn native_preedit() -> bool {
    false
}

#[cfg(windows)]
fn native_preedit() -> bool {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetFocus() -> *mut c_void;
    }
    #[link(name = "imm32")]
    unsafe extern "system" {
        fn ImmGetContext(hwnd: *mut c_void) -> *mut c_void;
        fn ImmGetCompositionStringW(
            ctx: *mut c_void,
            index: u32,
            buffer: *mut c_void,
            length: u32,
        ) -> i32;
        fn ImmReleaseContext(hwnd: *mut c_void, ctx: *mut c_void) -> i32;
    }
    const GCS_COMPSTR: u32 = 0x0008;
    // SAFETY: query only the current UI thread's native focus handle. Acquire
    // and release exactly its IMM context; retrieve size only, not the text.
    unsafe {
        let hwnd = GetFocus();
        if hwnd.is_null() {
            return false;
        }
        let ctx = ImmGetContext(hwnd);
        if ctx.is_null() {
            return false;
        }
        let bytes = ImmGetCompositionStringW(ctx, GCS_COMPSTR, std::ptr::null_mut(), 0);
        let _ = ImmReleaseContext(hwnd, ctx);
        bytes > 0
    }
}
