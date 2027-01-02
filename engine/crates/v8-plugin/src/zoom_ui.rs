//! Zoom and keyboard controls: the KEYS button and the percentage menu at the right of the strip, the grip in the
//! window's corner, and Cmd / Ctrl with +, - and 0. The sizes themselves are in zoom.rs.

use crate::editor::{LINE, TEXT};
use crate::zoom::{self, DESIGN_W, STEPS};
use crate::V8Params;
use nih_plug_egui::egui::{self, Align2, Key, Sense, Stroke, TextStyle, Vec2};
use nih_plug_egui::{design_width_id, window_scale_id, DesignWidth, WindowScale};

/// smallest text on screen, points
const MIN_TEXT: f32 = 10.0;
/// larger than usual: macOS rounds off much of the corner
const GRIP: f32 = 26.0;

#[derive(Default)]
pub struct State {
    /// the persisted size last checked against the screen, and whether the screen was known
    checked: Option<((u32, u32), bool)>,
    /// while the grip is dragged: from the pointer to the window's corner, in window points
    grab: Option<Vec2>,
}

pub fn setup(ctx: &egui::Context, st: &mut State) {
    *st = State::default();
    ctx.data_mut(|d| d.insert_temp(design_width_id(), DesignWidth(DESIGN_W)));
    // egui's own zoom keys would scale the interface inside the window
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

/// Usable size of the screen in window points, if known.
fn screen(ctx: &egui::Context) -> Option<(f32, f32)> {
    ctx.input(|i| i.viewport().monitor_size).map(|s| (s.x, s.y))
}

fn scale(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<WindowScale>(window_scale_id())).map_or(1.0, |s| s.zoom)
}

/// A text size that stays readable in a small window.
pub fn text(ctx: &egui::Context, size: f32) -> f32 { size.max(MIN_TEXT / scale(ctx)) }

/// Whether the window being drawn has room for the keyboard.
pub fn keys_shown(ctx: &egui::Context) -> bool {
    let s = ctx.screen_rect().size();
    zoom::keys_shown((s.x.round() as u32, s.y.round() as u32))
}

/// Before anything else in a pass: text sizes, the keys, and a window that fits its screen.
pub fn begin(ctx: &egui::Context, params: &V8Params, st: &mut State, dialog_open: bool) {
    let defaults = egui::Style::default().text_styles;
    let changed = [TextStyle::Body, TextStyle::Button].map(|s| (text(ctx, defaults[&s].size), s));
    if changed.iter().any(|(size, s)| ctx.style().text_styles[s].size != *size) {
        ctx.style_mut(|style| {
            for (size, s) in changed { style.text_styles.get_mut(&s).unwrap().size = size; }
        });
    }

    // When the window opens and when a project brings its own size. Not when the window is moved to another screen:
    // that would pull it from under the pointer.
    let (state, screen) = (&params.editor_state, screen(ctx));
    let check = (state.saved_size(), screen.is_some());
    if st.checked != Some(check) {
        st.checked = Some(check);
        let keys = zoom::keys_shown(check.0);
        let fitting = zoom::size(zoom::clamp(check.0 .0 as f32, keys, screen), keys);
        if fitting != state.size() { state.request_fit(fitting); ctx.request_repaint(); }
    }

    if dialog_open { return; }
    let (width, keys) = now(params);
    let pressed = |key| ctx.input(|i| i.modifiers.command && i.key_pressed(key));
    if pressed(Key::Plus) || pressed(Key::Equals) {
        choose(ctx, params, zoom::next_step(width, true, keys, screen), keys);
    } else if pressed(Key::Minus) {
        choose(ctx, params, zoom::next_step(width, false, keys, screen), keys);
    } else if pressed(Key::Num0) {
        choose(ctx, params, DESIGN_W, keys);
    }
}

fn now(params: &V8Params) -> (f32, bool) {
    let size = params.editor_state.size();
    (size.0 as f32, zoom::keys_shown(size))
}

fn request(ctx: &egui::Context, params: &V8Params, width: f32, keys: bool) -> (u32, u32) {
    let size = zoom::size(zoom::clamp(width, keys, screen(ctx)), keys);
    if size != params.editor_state.size() {
        params.editor_state.request_size(size);
        ctx.request_repaint();
    }
    size
}

fn choose(ctx: &egui::Context, params: &V8Params, width: f32, keys: bool) {
    save(request(ctx, params, width, keys));
}

/// Keep a size for the next start and for new plugin instances.
fn save(size: (u32, u32)) {
    let Some(p) = zoom::file() else { return };
    let saved = zoom::Saved { width: size.0 as f32, keys: zoom::keys_shown(size) };
    if let Err(e) = saved.save(&p) { eprintln!("NeoV8: cannot write {}: {e}", p.display()); }
}

/// Percentage menu and KEYS button, for a right-to-left layout.
pub fn menu(ui: &mut egui::Ui, params: &V8Params) {
    let ctx = ui.ctx().clone();
    let (width, keys) = now(params);
    let max = zoom::max_width(keys, screen(&ctx));
    ui.menu_button(format!("{} %", zoom::percent(width)), |ui| {
        ui.style_mut().visuals.override_text_color = Some(TEXT);
        for p in STEPS {
            let w = zoom::step_width(p);
            let item = ui.add_enabled(w <= max, egui::SelectableLabel::new(zoom::percent(width) == p, format!("{p} %")));
            if item.on_disabled_hover_text("Does not fit on this screen").clicked() {
                choose(&ctx, params, w, keys);
                ui.close_menu();
            }
        }
        if screen(&ctx).is_some() {
            ui.separator();
            if ui.button("Fit to screen").clicked() {
                choose(&ctx, params, max, keys);
                ui.close_menu();
            }
        }
    });
    if ui.add(egui::Button::new("KEYS").selected(keys)).on_hover_text("Show or hide the on-screen keyboard").clicked() {
        choose(&ctx, params, width, !keys);
    }
}

/// The corner to drag the window larger or smaller by.
pub fn grip(ctx: &egui::Context, params: &V8Params, st: &mut State) {
    let zoom = scale(ctx);
    // the same size on screen at any zoom
    let side = GRIP / zoom;
    egui::Area::new(egui::Id::new("window_grip"))
        .order(egui::Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, Vec2::ZERO)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::drag());
            let resp = resp.on_hover_and_drag_cursor(egui::CursorIcon::ResizeNwSe);
            let col = if resp.hovered() || resp.dragged() { TEXT } else { LINE.gamma_multiply(0.7) };
            for d in [16.0, 20.5, 25.0] {
                let (a, b) = (rect.max - Vec2::new(d, 4.0) / zoom, rect.max - Vec2::new(4.0, d) / zoom);
                ui.painter().line_segment([a, b], Stroke::new(1.2 / zoom, col));
            }
            let (_, keys) = now(params);
            if let Some(pointer) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
                let pointer = pointer.to_vec2() * zoom;
                let corner = ctx.screen_rect().max.to_vec2() * zoom;
                let to = pointer + *st.grab.get_or_insert(corner - pointer);
                request(ctx, params, to.x.max(to.y * DESIGN_W / zoom::design_height(keys)), keys);
            }
            if resp.drag_stopped() {
                st.grab = None;
                save(params.editor_state.pending_or_current());
            }
        });
}
