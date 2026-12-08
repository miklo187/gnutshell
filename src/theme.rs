//! Light and dark colors for the shell UI, following the GNOME `color-scheme`
//! setting (Settings → Appearance) live.
//!
//! Code names a color by its [`Role`]. Colors applied with [`background`],
//! [`text`] or [`cursor`] are remembered per actor and applied again when the
//! style changes. Colors read with [`color`] at the time they are used (hover
//! and selection changes, for example) are always current. Anything else,
//! such as recolored symbolic icons, redraws from an [`on_change`] callback.

use crate::ffi::{self, ClutterActor, CoglColor};
use gio::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// What a color is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Transparent,
    /// Normal text, and icons drawn in its color.
    Text,
    /// Secondary text.
    Hint,
    /// Popups, menus and dialogs.
    Box,
    /// The top panel.
    Panel,
    /// A selected row or tile behind normal text.
    Selected,
    /// A solid accent fill (switch on, slider fill, today, markers).
    Accent,
    /// Text and shapes on `Accent` or `Destructive`.
    OnAccent,
    /// The switch knob.
    Knob,
    /// Darkens what is behind a modal popup.
    Dim,
    /// A normal button.
    Button,
    Destructive,
    /// Text entries and notification cards.
    Entry,
    /// Window tiles in the overview.
    Tile,
    /// A switch that is off, and slider tracks.
    Off,
    Error,
    /// The lock screen.
    Lock,
    /// Behind the overview.
    Backdrop,
    /// The text color at this alpha: hover, separators, scrollbars, marks.
    Overlay(u8),
}

/// The usual hover highlight.
pub const HOVER: Role = Role::Overlay(0x20);

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> CoglColor {
    CoglColor::rgba(r, g, b, a)
}

fn dark(role: Role) -> CoglColor {
    match role {
        Role::Transparent => rgba(0, 0, 0, 0),
        Role::Text => rgba(0xf0, 0xf0, 0xf0, 0xff),
        Role::Hint => rgba(0x90, 0x90, 0x98, 0xff),
        Role::Box => rgba(0x1e, 0x1e, 0x24, 0xf8),
        Role::Panel => rgba(0x16, 0x16, 0x1a, 0xff),
        Role::Selected | Role::Accent => rgba(0x35, 0x84, 0xe4, 0xff),
        Role::OnAccent | Role::Knob => rgba(0xf0, 0xf0, 0xf0, 0xff),
        Role::Dim => rgba(0, 0, 0, 0xa0),
        Role::Button => rgba(0x3a, 0x3a, 0x44, 0xff),
        Role::Destructive => rgba(0xc0, 0x1c, 0x28, 0xff),
        Role::Entry => rgba(0x2a, 0x2a, 0x32, 0xff),
        Role::Tile => rgba(0x2c, 0x2c, 0x34, 0xff),
        Role::Off => rgba(0x50, 0x50, 0x5a, 0xff),
        Role::Error => rgba(0xff, 0x7b, 0x63, 0xff),
        Role::Lock => rgba(0x10, 0x10, 0x14, 0xff),
        Role::Backdrop => rgba(0, 0, 0, 0xd8),
        Role::Overlay(a) => rgba(0xff, 0xff, 0xff, a),
    }
}

fn light(role: Role) -> CoglColor {
    match role {
        Role::Transparent => rgba(0, 0, 0, 0),
        Role::Text => rgba(0x24, 0x24, 0x2a, 0xff),
        Role::Hint => rgba(0x6a, 0x6a, 0x72, 0xff),
        Role::Box => rgba(0xfa, 0xfa, 0xfb, 0xf8),
        Role::Panel => rgba(0xeb, 0xeb, 0xed, 0xff),
        // Light enough that dark text stays readable on it.
        Role::Selected => rgba(0xb4, 0xd2, 0xf7, 0xff),
        Role::Accent => rgba(0x35, 0x84, 0xe4, 0xff),
        Role::OnAccent | Role::Knob => rgba(0xff, 0xff, 0xff, 0xff),
        Role::Dim => rgba(0, 0, 0, 0x60),
        Role::Button => rgba(0xdc, 0xdc, 0xe0, 0xff),
        Role::Destructive => rgba(0xc0, 0x1c, 0x28, 0xff),
        Role::Entry => rgba(0xe8, 0xe8, 0xec, 0xff),
        Role::Tile => rgba(0xe4, 0xe4, 0xe8, 0xff),
        Role::Off => rgba(0xb8, 0xb8, 0xc0, 0xff),
        Role::Error => rgba(0xc0, 0x1c, 0x28, 0xff),
        Role::Lock => rgba(0xf0, 0xf0, 0xf2, 0xff),
        Role::Backdrop => rgba(0xf0, 0xf0, 0xf2, 0xe0),
        // Black overlays look heavier than white ones at the same alpha.
        Role::Overlay(a) => rgba(0, 0, 0, ((a as u16 * 3) / 4) as u8),
    }
}

/// How a remembered color is applied.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    Background,
    Text,
    Cursor,
}

thread_local! {
    static DARK: Cell<bool> = const { Cell::new(true) };
    /// Remembered colors by actor address. An actor is removed when it is
    /// finalized (see `forget`), before its address can be reused.
    static PAINTED: RefCell<HashMap<usize, HashMap<Slot, Role>>> = RefCell::new(HashMap::new());
    static LISTENERS: RefCell<Vec<Rc<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    static SETTINGS: RefCell<Option<gio::Settings>> = const { RefCell::new(None) };
}

/// Whether the dark style is in use.
pub fn is_dark() -> bool {
    DARK.get()
}

/// The current color for `role`.
pub fn color(role: Role) -> CoglColor {
    if is_dark() { dark(role) } else { light(role) }
}

/// Whether a `color-scheme` value asks for the dark style. Only
/// `prefer-light` and `default` are light; the shell was dark before it had
/// a light style, so anything unknown stays dark.
fn wants_dark(scheme: &str) -> bool {
    !matches!(scheme, "default" | "prefer-light")
}

/// Read `color-scheme` and follow its changes. Call once, before building UI.
pub fn init() {
    let Some(settings) = interface_settings() else {
        return;
    };
    DARK.set(wants_dark(&settings.string("color-scheme")));
    settings.connect_changed(Some("color-scheme"), |settings, _| {
        let dark = wants_dark(&settings.string("color-scheme"));
        if DARK.replace(dark) != dark {
            glib::g_message!("gnutshell", "switching to the {} style", if dark { "dark" } else { "light" });
            repaint();
        }
    });
    SETTINGS.with_borrow_mut(|s| *s = Some(settings));
}

fn interface_settings() -> Option<gio::Settings> {
    let schema = gio::SettingsSchemaSource::default()?.lookup("org.gnome.desktop.interface", true)?;
    schema.has_key("color-scheme").then(|| gio::Settings::new("org.gnome.desktop.interface"))
}

/// Run `changed` after each style change, once remembered colors are applied.
pub fn on_change(changed: impl Fn() + 'static) {
    LISTENERS.with_borrow_mut(|l| l.push(Rc::new(changed)));
}

fn repaint() {
    // Applied from a copy: setting a color does not finalize actors, but a
    // listener below may.
    let painted: Vec<(usize, Slot, Role)> = PAINTED.with_borrow(|p| {
        p.iter().flat_map(|(&a, slots)| slots.iter().map(move |(&s, &r)| (a, s, r))).collect()
    });
    for (actor, slot, role) in painted {
        unsafe { apply(actor as *mut ClutterActor, slot, role) };
    }
    let listeners = LISTENERS.with_borrow(Clone::clone);
    for listener in listeners {
        listener();
    }
}

unsafe fn apply(actor: *mut ClutterActor, slot: Slot, role: Role) {
    let c = color(role);
    unsafe {
        match slot {
            Slot::Background => ffi::clutter_actor_set_background_color(actor, &c),
            Slot::Text => ffi::clutter_text_set_color(actor as *mut ffi::ClutterText, &c),
            Slot::Cursor => ffi::clutter_text_set_cursor_color(actor as *mut ffi::ClutterText, &c),
        }
    }
}

unsafe fn remember(actor: *mut ClutterActor, slot: Slot, role: Role) {
    if actor.is_null() {
        return;
    }
    unsafe { apply(actor, slot, role) };
    let first = PAINTED.with_borrow_mut(|p| {
        let new = !p.contains_key(&(actor as usize));
        p.entry(actor as usize).or_default().insert(slot, role);
        new
    });
    if first {
        // A weak reference neither takes a reference nor sinks a floating one.
        unsafe {
            gobject_sys::g_object_weak_ref(
                actor as *mut gobject_sys::GObject,
                Some(forget),
                std::ptr::null_mut(),
            )
        };
    }
}

unsafe extern "C" fn forget(_data: glib_sys::gpointer, object: *mut gobject_sys::GObject) {
    // Finalization can happen inside `remember`'s caller but never inside a
    // borrow of PAINTED: nothing in it drops actors.
    let _ = PAINTED.try_with(|p| p.borrow_mut().remove(&(object as usize)));
}

/// Set `actor`'s background to `role`, now and after style changes.
pub unsafe fn background(actor: *mut ClutterActor, role: Role) {
    unsafe { remember(actor, Slot::Background, role) }
}

/// Set a text actor's color to `role`, now and after style changes.
pub unsafe fn text(actor: *mut ClutterActor, role: Role) {
    unsafe { remember(actor, Slot::Text, role) }
}

/// Set a text actor's cursor color to `role`, now and after style changes.
pub unsafe fn cursor(actor: *mut ClutterActor, role: Role) {
    unsafe { remember(actor, Slot::Cursor, role) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_values() {
        assert!(wants_dark("prefer-dark"));
        assert!(!wants_dark("default"));
        assert!(!wants_dark("prefer-light"));
        assert!(wants_dark(""));
    }

    #[test]
    fn overlays_follow_text() {
        let white = dark(HOVER);
        assert_eq!((white.red, white.alpha), (0xff, 0x20));
        let black = light(HOVER);
        assert_eq!((black.red, black.alpha), (0, 0x18));
    }
}
