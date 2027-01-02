//! [egui](https://github.com/emilk/egui) editor support for NIH plug.
//!
//! TODO: Proper usage example, for now check out the gain_gui example

// See the comment in the main `nih_plug` crate
#![allow(clippy::type_complexity)]

use crossbeam::atomic::AtomicCell;
use egui::Context;
use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::{Editor, ParamSetter};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[cfg(not(feature = "opengl"))]
compile_error!("There's currently no software rendering support for egui");

/// Re-export for convenience.
pub use egui_baseview::egui;
pub use egui_baseview::{
    design_width_id, idle_check_id, window_scale_id, DesignWidth, IdleCheck, WindowScale,
};

mod editor;
pub mod resizable_window;
pub mod widgets;

/// Create an [`Editor`] instance using an [`egui`][::egui] GUI. Using the user state parameter is
/// optional, but it can be useful for keeping track of some temporary GUI-only settings. See the
/// `gui_gain` example for more information on how to use this. The [`EguiState`] passed to this
/// function contains the GUI's intitial size, and this is kept in sync whenever the GUI gets
/// resized. You can also use this to know if the GUI is open, so you can avoid performing
/// potentially expensive calculations while the GUI is not open. If you want this size to be
/// persisted when restoring a plugin instance, then you can store it in a `#[persist = "key"]`
/// field on your parameters struct.
///
/// See [`EguiState::from_size()`].
pub fn create_egui_editor<T, B, U>(
    egui_state: Arc<EguiState>,
    user_state: T,
    build: B,
    update: U,
) -> Option<Box<dyn Editor>>
where
    T: 'static + Send + Sync,
    B: Fn(&Context, &mut T) + 'static + Send + Sync,
    U: Fn(&Context, &ParamSetter, &mut T) + 'static + Send + Sync,
{
    Some(Box::new(editor::EguiEditor {
        egui_state,
        user_state: Arc::new(RwLock::new(user_state)),
        build: Arc::new(build),
        update: Arc::new(update),

        // TODO: We can't get the size of the window when baseview does its own scaling, so if the
        //       host does not set a scale factor on Windows or Linux we should just use a factor of
        //       1. That may make the GUI tiny but it also prevents it from getting cut off.
        #[cfg(target_os = "macos")]
        scaling_factor: AtomicCell::new(None),
        #[cfg(not(target_os = "macos"))]
        scaling_factor: AtomicCell::new(Some(1.0)),
    }))
}

/// State for an `nih_plug_egui` editor.
#[derive(Debug, Serialize, Deserialize)]
pub struct EguiState {
    /// The window's current size in logical pixels before applying `scale_factor`.
    #[serde(skip)]
    size: AtomicCell<(u32, u32)>,

    /// The size that is persisted: the last one that was chosen. It differs from the current size
    /// while the window is made to fit a smaller screen.
    #[serde(rename = "size", with = "nih_plug::params::persist::serialize_atomic_cell")]
    saved: AtomicCell<(u32, u32)>,

    /// The new size of the window, if it was requested to resize by the GUI.
    #[serde(skip)]
    request: AtomicCell<Option<Request>>,

    /// Whether the editor's window is currently open.
    #[serde(skip)]
    open: AtomicBool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Request {
    size: (u32, u32),
    save: bool,
}

impl<'a> PersistentField<'a, EguiState> for Arc<EguiState> {
    fn set(&self, new_value: EguiState) {
        let size = new_value.saved.load();
        if self.is_open() {
            // The open window has to follow. When the state brings the size it already has, it may have
            // been made to fit the screen, which has to stay.
            if self.request.load().is_some() || size != self.saved.load() {
                self.request_size(size);
            }
        } else {
            self.size.store(size);
            self.saved.store(size);
        }
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&EguiState) -> R,
    {
        f(self)
    }
}

impl EguiState {
    /// Initialize the GUI's state. This value can be passed to [`create_egui_editor()`]. The window
    /// size is in logical pixels, so before it is multiplied by the DPI scaling factor.
    pub fn from_size(width: u32, height: u32) -> Arc<EguiState> {
        Arc::new(EguiState {
            size: AtomicCell::new((width, height)),
            saved: AtomicCell::new((width, height)),
            request: Default::default(),
            open: AtomicBool::new(false),
        })
    }

    /// Returns a `(width, height)` pair for the current size of the GUI in logical pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size.load()
    }

    /// The size that is persisted, see [`request_fit()`][Self::request_fit()].
    pub fn saved_size(&self) -> (u32, u32) {
        self.saved.load()
    }

    /// Whether the GUI is currently visible.
    // Called `is_open()` instead of `open()` to avoid the ambiguity.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    /// Ask for a new window size, which is persisted if the host allows it.
    pub fn request_size(&self, size: (u32, u32)) {
        self.request.store(Some(Request { size, save: true }));
    }

    /// Ask for a new window size for now, for instance because the screen is too small. The
    /// persisted size stays as it is.
    pub fn request_fit(&self, size: (u32, u32)) {
        self.request.store(Some(Request { size, save: false }));
    }

    /// The window has closed. The next one may open on a larger screen, so it starts from the persisted
    /// size again.
    pub(crate) fn closed(&self) {
        self.open.store(false, Ordering::Release);
        if let Some(Request { size, save: true }) = self.request.swap(None) {
            self.saved.store(size);
        }
        self.size.store(self.saved.load());
    }

    /// The size to tell the host: the requested one while there is a request.
    pub fn pending_or_current(&self) -> (u32, u32) {
        self.request.load().map_or(self.size(), |r| r.size)
    }

    /// Settle a pending request. `ask_host` makes the host read
    /// [`pending_or_current()`][Self::pending_or_current()], so the request has to stay until the
    /// host has answered. Returns the new size if the host agreed.
    pub(crate) fn resolve_request(&self, ask_host: impl FnOnce() -> bool) -> Option<(u32, u32)> {
        let request = self.request.load()?;
        let accepted = ask_host();
        if accepted {
            self.size.store(request.size);
            if request.save {
                self.saved.store(request.size);
            }
        }
        // Unless another one came in meanwhile
        let _ = self.request.compare_exchange(Some(request), None);
        accepted.then_some(request.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_is_asked_for_the_new_size() {
        let s = EguiState::from_size(1400, 715);
        s.request_size((2100, 1073));
        let mut asked = None;
        assert_eq!(
            s.resolve_request(|| {
                asked = Some(s.pending_or_current());
                true
            }),
            Some((2100, 1073))
        );
        assert_eq!(asked, Some((2100, 1073)));
        assert_eq!((s.size(), s.saved_size()), ((2100, 1073), (2100, 1073)));
    }

    #[test]
    fn a_refused_size_changes_nothing_and_the_next_request_works() {
        let s = EguiState::from_size(1400, 715);
        s.request_size((2800, 1430));
        assert_eq!(s.resolve_request(|| false), None);
        assert_eq!(
            (s.size(), s.saved_size(), s.pending_or_current()),
            ((1400, 715), (1400, 715), (1400, 715))
        );
        s.request_size((1750, 894));
        assert_eq!(s.resolve_request(|| true), Some((1750, 894)));
    }

    #[test]
    fn a_request_made_while_the_host_is_asked_is_kept() {
        let s = EguiState::from_size(1400, 715);
        s.request_size((1750, 894));
        s.resolve_request(|| {
            s.request_size((2100, 1073));
            true
        });
        assert_eq!(s.resolve_request(|| true), Some((2100, 1073)));
        assert_eq!(s.resolve_request(|| true), None);
    }

    #[test]
    fn fitting_the_screen_keeps_the_saved_size() {
        let s = EguiState::from_size(2800, 1430);
        s.request_fit((1400, 715));
        s.resolve_request(|| true);
        assert_eq!((s.size(), s.saved_size()), ((1400, 715), (2800, 1430)));
    }

    #[test]
    fn a_closed_window_forgets_the_screen_it_was_made_to_fit() {
        let s = EguiState::from_size(2800, 1430);
        s.request_fit((1400, 715));
        s.resolve_request(|| true);
        s.closed();
        assert_eq!((s.size(), s.saved_size()), ((2800, 1430), (2800, 1430)));
        // a state loaded right before closing is not lost, a fit is
        s.request_size((1750, 894));
        s.closed();
        s.request_fit((840, 429));
        s.closed();
        assert_eq!((s.size(), s.pending_or_current()), ((1750, 894), (1750, 894)));
    }

    #[test]
    fn the_same_state_loaded_again_keeps_a_window_made_to_fit() {
        let s = EguiState::from_size(2800, 1430);
        s.open.store(true, Ordering::Release);
        s.request_fit((1400, 715));
        s.resolve_request(|| true);
        PersistentField::set(&s, loaded(2800, 1430));
        assert_eq!(s.resolve_request(|| true), None);
        assert_eq!((s.size(), s.saved_size()), ((1400, 715), (2800, 1430)));
        // but it does replace a size that is still waiting
        s.request_size((1750, 894));
        PersistentField::set(&s, loaded(2800, 1430));
        assert_eq!(s.pending_or_current(), (2800, 1430));
    }

    fn loaded(width: u32, height: u32) -> EguiState {
        Arc::into_inner(EguiState::from_size(width, height)).unwrap()
    }

    #[test]
    fn state_loaded_into_an_open_window_becomes_a_request() {
        let s = EguiState::from_size(1400, 715);
        let loaded = || Arc::into_inner(EguiState::from_size(1750, 894)).unwrap();
        s.open.store(true, Ordering::Release);
        PersistentField::set(&s, loaded());
        assert_eq!((s.size(), s.pending_or_current()), ((1400, 715), (1750, 894)));
        s.open.store(false, Ordering::Release);
        PersistentField::set(&s, loaded());
        assert_eq!((s.size(), s.saved_size()), ((1750, 894), (1750, 894)));
    }

    #[test]
    fn window_sizes_are_points_and_the_canvas_is_pixels() {
        let p = editor::physical((1400, 715), 2.0);
        assert_eq!((p.width, p.height), (2800, 1430));
    }
}
