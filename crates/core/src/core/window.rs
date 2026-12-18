//! The game's window. Before run opens it, these do nothing (use Config instead).
//!     if input::key_pressed(Key::F11) { window::toggle_fullscreen(); }
//!     let _s = events::on(|e: &WindowResized| { ... });

use crate::math::Vec2;
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use winit::window::{Fullscreen, Window};

/// Sent when the window's size in pixels changes (resize, fullscreen, moving to another monitor).
#[derive(Clone, Copy, Debug)]
pub struct WindowResized {
    pub width: u32,
    pub height: u32,
}

/// Sent when the window gains or loses the keyboard focus (pause the game on false).
#[derive(Clone, Copy, Debug)]
pub struct FocusChanged {
    pub focused: bool,
}

thread_local! {
    static WINDOW: RefCell<Option<Arc<Window>>> = const { RefCell::new(None) };
    static VSYNC: Cell<bool> = const { Cell::new(true) };
    static FOCUSED: Cell<bool> = const { Cell::new(true) };
}

pub(crate) fn attach(window: Option<Arc<Window>>, vsync: bool) {
    WINDOW.with(|w| *w.borrow_mut() = window);
    VSYNC.with(|v| v.set(vsync));
    FOCUSED.with(|f| f.set(true));
}
pub(crate) fn set_focused(focused: bool) {
    FOCUSED.with(|f| f.set(focused));
}
fn with<R>(f: impl FnOnce(&Window) -> R) -> Option<R> {
    WINDOW.with(|w| w.borrow().as_ref().map(|w| f(w)))
}

pub fn set_title(title: &str) {
    with(|w| w.set_title(title));
}
pub fn title() -> String {
    with(|w| w.title()).unwrap_or_default()
}
/// Size in real pixels (bigger than the requested size on high-DPI screens).
pub fn size() -> Vec2 {
    with(|w| {
        let s = w.inner_size();
        Vec2::new(s.width as f32, s.height as f32)
    })
    .unwrap_or(Vec2::ZERO)
}
/// Changes the window size (not in fullscreen).
pub fn set_size(width: u32, height: u32) {
    with(|w| {
        if w.fullscreen().is_none() {
            let _ = w.request_inner_size(winit::dpi::PhysicalSize::new(width, height));
        }
    });
}
/// Fullscreen without changing the monitor's mode (borderless). The settings follow (not saved).
pub fn set_fullscreen(fullscreen: bool) {
    with(|w| w.set_fullscreen(if fullscreen { Some(Fullscreen::Borderless(None)) } else { None }));
    crate::settings::detail::set_window_flags(fullscreen, vsync());
}
pub fn toggle_fullscreen() {
    set_fullscreen(!is_fullscreen());
}
pub fn is_fullscreen() -> bool {
    with(|w| w.fullscreen().is_some()).unwrap_or(false)
}
pub fn set_vsync(vsync: bool) {
    VSYNC.with(|v| v.set(vsync));
    crate::settings::detail::set_window_flags(is_fullscreen_or_setting(), vsync);
    crate::render::renderer::set_vsync(vsync);
}
fn is_fullscreen_or_setting() -> bool {
    if WINDOW.with(|w| w.borrow().is_some()) { is_fullscreen() } else { crate::settings::get().fullscreen }
}
pub fn vsync() -> bool {
    VSYNC.with(Cell::get)
}
pub fn focused() -> bool {
    FOCUSED.with(Cell::get)
}

/// Turns typing on or off: on, the window asks for text (and the screen keyboard or the IME where there is
/// one). The UI's TextField does this itself.
pub fn set_text_input(on: bool) {
    with(|w| w.set_ime_allowed(on));
}

thread_local! {
    static CLIPBOARD: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) };
    // Where the text goes when the system clipboard cannot be opened (no display, tests).
    static CLIPBOARD_FALLBACK: RefCell<String> = const { RefCell::new(String::new()) };
}

fn with_clipboard<R>(f: impl FnOnce(&mut arboard::Clipboard) -> Option<R>) -> Option<R> {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        c.as_mut().and_then(f)
    })
}

/// The text on the system clipboard (empty if there is none).
pub fn clipboard_text() -> String {
    with_clipboard(|c| c.get_text().ok()).unwrap_or_else(|| CLIPBOARD_FALLBACK.with(|f| f.borrow().clone()))
}

pub fn set_clipboard_text(text: &str) {
    CLIPBOARD_FALLBACK.with(|f| *f.borrow_mut() = text.to_string());
    with_clipboard(|c| c.set_text(text.to_string()).ok());
}
