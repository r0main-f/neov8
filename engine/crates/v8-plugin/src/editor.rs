//! The front panel: pictures of a Rev4 Voyetra Eight module (skin.rs, made by tools/panel), with every control at its
//! place on the real unit (layout.rs). Below it: bank loading, the analog performance controls, and an on-screen
//! keyboard.
//!
//! Knobs turn by dragging up / down, with Shift ten times finer; double-click returns a trimmer to its centre. A440
//! latches as the shift key for the next button, as holding it on the panel.

use crate::layout;
use crate::panel::{self, OCT_L, OCT_R, POT_ARP_SPEED};
use crate::skin::{Placed, Skin};
use crate::{audio, audio_panel, bank, zoom_ui, Cmd, Shared, V8Params, STANDALONE};
use nih_plug::prelude::*;
use nih_plug_egui::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use nih_plug_egui::{create_egui_editor, idle_check_id, widgets, IdleCheck};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

// colours
pub(crate) const BLACK: Color32 = Color32::from_rgb(20, 20, 20);
pub(crate) const LINE: Color32 = Color32::from_rgb(185, 185, 185);
pub(crate) const TEXT: Color32 = Color32::from_rgb(232, 232, 232);
const CREAM: Color32 = Color32::from_rgb(231, 225, 207);
const LATCHED: Color32 = Color32::from_rgb(255, 36, 36);

// VPK-5 colours (video frames: warm light grey, natural wood cheeks, ivory keys)
const VPK_BODY: Color32 = Color32::from_rgb(196, 194, 184);
const VPK_TOP: Color32 = Color32::from_rgb(208, 206, 196);
const VPK_LIP: Color32 = Color32::from_rgb(180, 178, 168);
const VPK_EDGE: Color32 = Color32::from_rgb(150, 148, 138);
const WOOD: Color32 = Color32::from_rgb(196, 152, 98);
const WOOD_GRAIN: Color32 = Color32::from_rgb(160, 116, 70);
const IVORY: Color32 = Color32::from_rgb(242, 238, 224);

const LOW: u8 = 36; // on-screen keyboard (VPK-5 range the ROM scans: 36..96)
const HIGH: u8 = 96;

struct UiState {
    a440: bool,
    pots: [f32; 16],
    note: Option<u8>,
    last_save: Instant,
    status: String,
    /// VPK-5 joystick position while dragged, and the front buttons held
    joy: (f32, f32),
    vpk_rev: bool,
    vpk_fwd: bool,
    audio_panel: bool,
    zoom: zoom_ui::State,
    skin: Skin,
}

/// What the panel shows that can change without input: displays and LEDs, start-up state, the status line and the
/// host-automatable parameters.
fn fingerprint(shared: &Shared, params: &V8Params) -> u64 {
    let mut h = DefaultHasher::new();
    for d in &shared.display { d.load(Ordering::Relaxed).hash(&mut h); }
    shared.ready.load(Ordering::Relaxed).hash(&mut h);
    if let Ok(s) = shared.status.try_lock() { s.hash(&mut h); }
    if let Some(c) = audio::control() { c.generation().hash(&mut h); }
    for p in [
        &params.master, &params.master_tune, &params.joystick_x, &params.joystick_y, &params.pressure, &params.fc_pedal,
        &params.bend_up, &params.bend_down, &params.pressure_sens,
    ] {
        p.value().to_bits().hash(&mut h);
    }
    h.finish()
}

pub fn create(params: Arc<V8Params>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    let state = UiState { a440: false, pots: [64.0; 16], note: None, last_save: Instant::now(), status: String::new(), joy: (0.0, 0.0), vpk_rev: false, vpk_fwd: false, audio_panel: false, zoom: Default::default(), skin: Skin::default() };
    // The window runs an egui pass only on input, on a requested repaint or when the fingerprint of what it
    // shows changed (vendor/egui-baseview/NEOV8.md): an idle panel costs a hash per screen refresh.
    let shown = Arc::new(AtomicU64::new(0));
    let (check_shared, check_params, check_shown) = (shared.clone(), params.clone(), shown.clone());
    let pictures = Arc::new(AtomicBool::new(false));
    let check_pictures = pictures.clone();
    let check = IdleCheck(Arc::new(move || {
        check_pictures.load(Ordering::Relaxed) || fingerprint(&check_shared, &check_params) != check_shown.load(Ordering::Relaxed)
    }));
    create_egui_editor(params.editor_state.clone(), state, move |ctx, st| {
        zoom_ui::setup(ctx, &mut st.zoom);
        // textures belong to the window
        st.skin = Skin::new(pictures.clone());
        ctx.data_mut(|d| d.insert_temp(idle_check_id(), check.clone()));
    }, move |ctx, setter, st| {
        let ram: [u8; 16] = std::array::from_fn(|i| shared.display[i].load(Ordering::Relaxed));
        let send = |c: Cmd| {
            if let Ok(mut tx) = shared.cmd.lock() { let _ = tx.push(c); }
        };
        if let Ok(s) = shared.status.lock() {
            if st.status != *s { st.status = s.clone(); }
        }
        let fp = fingerprint(&shared, &params);
        if shown.swap(fp, Ordering::Relaxed) != fp {
            // a non-zero delay asks egui for one repaint (zero asks for two); this pass already shows the change
            ctx.request_repaint_after(Duration::from_nanos(1));
        }
        if STANDALONE.load(Ordering::Relaxed)
            && st.last_save.elapsed() > Duration::from_secs(5)
            && shared.bram_dirty.swap(false, Ordering::Relaxed)
        {
            if let Ok(b) = params.bram.lock() { if b.len() == 0x2000 { crate::save_bram_file(&b); } }
            st.last_save = Instant::now();
        }
        zoom_ui::begin(ctx, &params, &mut st.zoom, st.audio_panel);
        egui::CentralPanel::default().frame(egui::Frame::default().fill(Color32::from_rgb(12, 12, 12)).inner_margin(10.0)).show(ctx, |ui| {
            if !shared.ready.load(Ordering::Relaxed) {
                ui.colored_label(TEXT, "Starting (first start: loading the bank and tuning the oscillators)…");
                return;
            }
            let at = st.skin.place(ui, ui.max_rect().min, ui.available_width());
            ui.allocate_exact_size(Vec2::new(ui.available_width(), at.height()), Sense::hover());
            draw_panel(ui, &at, &ram, st, &send, &params, setter);
            ui.add_space(8.0);
            strip(ui, st, &params, &shared, setter);
            if zoom_ui::keys_shown(ctx) {
                ui.add_space(6.0);
                vpk5(ui, st, &send, &params, setter);
            } else {
                release_keyboard(st, &send, &params, setter);
            }
        });
        if st.audio_panel {
            if let Some(c) = audio::control() { st.audio_panel = audio_panel::show(ctx, c); }
        } else {
            zoom_ui::grip(ctx, &params, &mut st.zoom);
        }
    })
}

/// What a click or a drag reaches, in mm: a button with its surroundings, a knob
pub(crate) const BUTTON_AREA: f32 = 12.0;
pub(crate) const KNOB_AREA: f32 = 16.0;

fn draw_panel(ui: &mut egui::Ui, at: &Placed, ram: &[u8; 16], st: &mut UiState, send: &dyn Fn(Cmd), params: &V8Params, setter: &ParamSetter) {
    st.skin.panel(at);
    st.skin.patch(at, "name");
    st.skin.patch(at, "logo");

    for &(id, x, y) in layout::BUTTONS {
        let resp = ui.interact(at.around(x, y, BUTTON_AREA, BUTTON_AREA), ui.id().with(id), Sense::click());
        if id == "a440" {
            // the shift key, latched for the next button
            if resp.clicked() { st.a440 = !st.a440; }
            if st.a440 || resp.is_pointer_button_down_on() { st.skin.patch(at, id); }
            if st.a440 {
                let r = at.around(x, y, 10.0, 10.0);
                ui.painter().rect_stroke(r, r.width() * 0.16, Stroke::new(r.width() * 0.06, LATCHED), StrokeKind::Middle);
            }
            continue;
        }
        if resp.is_pointer_button_down_on() { st.skin.patch(at, id); }
        if resp.clicked() {
            if let Some(b) = panel::GROUPS.iter().flat_map(|g| g.1).find(|b| b.id == id) {
                send(Cmd::Key(if st.a440 { b.code & !0x40 } else { b.code }));
                st.a440 = false;
            }
        }
    }

    let [x, y, w, h] = layout::POWER;
    let power = ui.interact(at.around(x, y, w, h), ui.id().with("power"), Sense::click());
    if power.is_pointer_button_down_on() { st.skin.patch(at, "power"); }
    if power.clicked() { send(Cmd::Power); }

    for &(id, x, y, sweep) in layout::KNOBS {
        let place = |v: f32| sweep * (v / 127.0 - 0.5);
        let area = at.around(x, y, KNOB_AREA, KNOB_AREA);
        let v = match id {
            "master_tune" => {
                let mut v = params.master_tune.unmodulated_normalized_value() * 127.0;
                if turn(ui, id, area, &mut v, true) {
                    setter.begin_set_parameter(&params.master_tune);
                    setter.set_parameter_normalized(&params.master_tune, v / 127.0);
                    setter.end_set_parameter(&params.master_tune);
                }
                v
            }
            "master_volume" => {
                let mut v = params.master.value() * 127.0;
                if turn(ui, id, area, &mut v, false) {
                    setter.begin_set_parameter(&params.master);
                    setter.set_parameter(&params.master, v / 127.0);
                    setter.end_set_parameter(&params.master);
                }
                v
            }
            _ => {
                let Some(ch) = pot(id) else { continue };
                if turn(ui, id, area, &mut st.pots[ch], ch != PHONES) && ch != PHONES {
                    send(Cmd::Pot(ch, st.pots[ch] as f64 * 1023.0 / 127.0));
                }
                st.pots[ch]
            }
        };
        st.skin.knob(at, (x, y), place(v));
    }

    for &(id, x, y, field) in layout::LEDS {
        if led(ram, id) { st.skin.led(at, (x, y), field); }
    }
    for i in 0..3 {
        st.skin.display(at, i, [panel::segments(ram, 2 * i), panel::segments(ram, 2 * i + 1)]);
    }
}

/// Place of the headphone knob among the pots: a channel of the multiplexer without a pot. Nothing listens to it.
const PHONES: usize = 2;

/// The pot behind a knob of the layout: an index into `UiState::pots`, for all but the headphones the channel of the
/// pot multiplexer.
fn pot(id: &str) -> Option<usize> {
    match id {
        "phones" => Some(PHONES),
        "arp_speed" => Some(POT_ARP_SPEED),
        _ => id.strip_prefix("pot")?.parse().ok(),
    }
}

fn led(ram: &[u8; 16], id: &str) -> bool {
    let octave = |leds: &[(usize, u8); 3], i: usize| ram[leds[i].0] & (1 << leds[i].1) != 0;
    match id {
        "up_l" => octave(&OCT_L, 0),
        "normal_l" => octave(&OCT_L, 1),
        "down_l" => octave(&OCT_L, 2),
        "up_r" => octave(&OCT_R, 0),
        "normal_r" => octave(&OCT_R, 1),
        "down_r" => octave(&OCT_R, 2),
        _ => panel::led(ram, id),
    }
}

/// Turn a knob (0..127) by dragging. Returns true when changed.
fn turn(ui: &egui::Ui, id: &str, area: Rect, v: &mut f32, center_reset: bool) -> bool {
    let resp = ui.interact(area, ui.id().with(id), Sense::click_and_drag());
    let old = *v;
    if resp.dragged() {
        let fine = if ui.input(|i| i.modifiers.shift) { 0.1 } else { 1.0 };
        *v = (*v - resp.drag_delta().y * 0.68 * fine).clamp(0.0, 127.0);
    }
    if center_reset && resp.double_clicked() { *v = 64.0; }
    *v != old
}

/// Ask for a bank file and load it. The dialog must not open inside the egui pass: it runs its own event loop, and
/// baseview panics ("RefCell already borrowed") when a mouse or key event reaches the window during a pass. So it
/// opens from the main queue once the pass is over (macOS wants dialogs on the main thread), or on its own thread.
fn pick_bank(params: Arc<V8Params>, shared: Arc<Shared>) {
    if shared.bank_dialog.swap(true, Ordering::Relaxed) { return; } // already open
    let pick = move || {
        if let Some(path) = rfd::FileDialog::new().add_filter("Voyetra banks", &["syx", "wav", "bin"]).pick_file() {
            let msg = load_bank(&path, &params, &shared).unwrap_or_else(|e| e);
            if let Ok(mut s) = shared.status.lock() { *s = msg; }
        }
        shared.bank_dialog.store(false, Ordering::Relaxed);
    };
    #[cfg(target_os = "macos")]
    dispatch2::DispatchQueue::main().exec_async(pick);
    #[cfg(not(target_os = "macos"))]
    std::thread::spawn(pick);
}

/// Put a bank file into the battery RAM and power-cycle the instrument; returns the status line.
fn load_bank(path: &Path, params: &V8Params, shared: &Shared) -> Result<String, String> {
    let b = bank::load(path)?;
    let mut img = params.bram.lock().map(|b| b.clone()).unwrap_or_default();
    if img.len() != 0x2000 { img = crate::default_bram(); }
    b.apply(&mut img);
    if let Ok(mut pb) = params.bram.lock() { *pb = img.clone(); }
    let boxed: Box<[u8; 0x2000]> = img.into_boxed_slice().try_into().unwrap();
    if let Ok(mut tx) = shared.cmd.lock() { let _ = tx.push(Cmd::LoadBram(boxed)); }
    Ok(format!("{}: {} loaded", path.file_name().map(|f| f.to_string_lossy()).unwrap_or_default(), b.summary()))
}

/// Bank loading and the analog performance controls.
fn strip(ui: &mut egui::Ui, st: &mut UiState, params: &Arc<V8Params>, shared: &Arc<Shared>, setter: &ParamSetter) {
    ui.horizontal(|ui| {
        ui.style_mut().visuals.override_text_color = Some(TEXT);
        if ui.button("LOAD BANK…").on_hover_text("SysEx dump (.syx), cassette recording (.wav) or battery image (.bin)").clicked() {
            pick_bank(params.clone(), shared.clone());
        }
        if let Some(c) = audio::control() {
            if ui.button("AUDIO/MIDI…").on_hover_text("Output device, channels, sample rate, buffer size and MIDI input").clicked() {
                c.refresh();
                st.audio_panel = true;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            zoom_ui::menu(ui, params);
            // what is left is for the status
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(&st.status).truncate()));
        });
    });
    ui.horizontal(|ui| {
        ui.style_mut().visuals.override_text_color = Some(TEXT);
        for (label, p) in [("key pressure", &params.pressure), ("Fc pedal", &params.fc_pedal)] {
            ui.label(label);
            ui.add(widgets::ParamSlider::for_param(p, setter).with_width(150.0));
            ui.add_space(12.0);
        }
    });
}

/// The VPK-5 keyboard, after the unit in the Doctor Mix video (QrGLSp1WzzY): warm light-grey body with wooden end
/// cheeks, 61 keys C2..C7 in a black key well, and on the left the chrome joystick between the ← (REV) and → (FWD)
/// buttons, with the three front trimmers below (UM p.61-62: PITCH BEND RANGE UP / DOWN, PRESSURE SENSITIVITY).
/// Geometry in white-key widths `u`.
fn vpk5(ui: &mut egui::Ui, st: &mut UiState, send: &dyn Fn(Cmd), params: &V8Params, setter: &ParamSetter) {
    const W: f32 = 44.0; // cheek, left panel, 36 white keys, right block, cheek
    const H: f32 = 7.4;
    const KX: f32 = 5.0; // first white key
    const KT: f32 = 1.3; // top of the key well
    const KB: f32 = 6.0; // bottom of the white keys
    let avail = ui.available_size();
    let u = (avail.x / W).min(avail.y.max(60.0) / H);
    let (full, _) = ui.allocate_exact_size(Vec2::new(avail.x, u * H), Sense::hover());
    let o = Pos2::new(full.center().x - u * W / 2.0, full.top());
    let pt = |x: f32, y: f32| Pos2::new(o.x + x * u, o.y + y * u);
    let rc = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pt(x, y), Vec2::new(w, h) * u);
    let p = ui.painter().clone();

    // body: top rear surface, front lip, wooden cheeks
    p.rect_filled(rc(0.3, 0.0, W - 0.6, H), 0.15 * u, VPK_BODY);
    p.rect_filled(rc(0.3, 0.0, W - 0.6, KT), 0.15 * u, VPK_TOP);
    p.line_segment([pt(0.5, KT), pt(W - 0.5, KT)], Stroke::new(0.04 * u, VPK_EDGE));
    p.rect_filled(rc(0.3, KB + 0.3, W - 0.6, H - KB - 0.3), 0.1 * u, VPK_LIP);
    p.line_segment([pt(0.5, KB + 0.3), pt(W - 0.5, KB + 0.3)], Stroke::new(0.04 * u, VPK_EDGE));
    for x0 in [0.0, W - 0.6] {
        let r = rc(x0, -0.1, 0.6, H + 0.2);
        p.rect_filled(r, 0.18 * u, WOOD);
        for k in 1..4 {
            let x = r.left() + r.width() * k as f32 / 4.0;
            p.line_segment([Pos2::new(x, r.top() + 0.2 * u), Pos2::new(x + 0.03 * u, r.bottom() - 0.2 * u)], Stroke::new(0.03 * u, WOOD_GRAIN));
        }
        p.rect_stroke(r, 0.18 * u, Stroke::new(0.04 * u, WOOD_GRAIN), StrokeKind::Inside);
    }

    // ← (REV) and → (FWD): held buttons with auto-repeat in the ROM
    for (fwd, x) in [(false, 1.4), (true, 4.0)] {
        let r = Rect::from_center_size(pt(x, 1.95), Vec2::splat(0.55 * u));
        let resp = ui.interact(r, ui.id().with(("vpk_btn", fwd)), Sense::click_and_drag());
        let down = resp.is_pointer_button_down_on();
        let held = if fwd { &mut st.vpk_fwd } else { &mut st.vpk_rev };
        if down != *held {
            *held = down;
            send(Cmd::VpkButton(fwd, down));
        }
        p.rect_filled(r.translate(Vec2::splat(0.04 * u)), 0.06 * u, Color32::from_black_alpha(90));
        p.rect_filled(r, 0.06 * u, if down { CREAM.gamma_multiply(0.75) } else { CREAM });
        p.rect_stroke(r, 0.06 * u, Stroke::new(0.03 * u, Color32::from_rgb(150, 145, 130)), StrokeKind::Inside);
        // the arrow, drawn (the default font has no arrow glyphs)
        let dir = if fwd { 1.0 } else { -1.0 };
        let ink = Color32::from_rgb(60, 55, 45);
        let (cc, a) = (r.center(), 0.15 * u);
        p.line_segment([cc - Vec2::new(dir * a, 0.0), cc + Vec2::new(dir * a * 0.4, 0.0)], Stroke::new(0.05 * u, ink));
        p.add(egui::Shape::convex_polygon(
            vec![cc + Vec2::new(dir * a, 0.0), cc + Vec2::new(dir * a * 0.2, -0.09 * u), cc + Vec2::new(dir * a * 0.2, 0.09 * u)],
            ink,
            Stroke::NONE,
        ));
        let _ = resp.on_hover_text(if fwd { "FWD (→): next program or step" } else { "REV (←): previous program or step" });
    }

    // joystick: X = −X / +X mod controllers, Y = pitch bend (away = up); springs back to the centre
    let c = pt(2.7, 3.85);
    let area = Rect::from_center_size(c, Vec2::splat(2.8 * u));
    let resp = ui.interact(area, ui.id().with("vpk_joystick"), Sense::click_and_drag());
    if resp.drag_started() {
        setter.begin_set_parameter(&params.joystick_x);
        setter.begin_set_parameter(&params.joystick_y);
        st.joy = (0.0, 0.0);
    }
    if resp.dragged() {
        let d = resp.drag_delta() / (1.1 * u);
        let (mut x, mut y) = (st.joy.0 + d.x, st.joy.1 - d.y);
        let len = (x * x + y * y).sqrt();
        if len > 1.0 { x /= len; y /= len; }
        st.joy = (x, y);
        setter.set_parameter(&params.joystick_x, x);
        setter.set_parameter(&params.joystick_y, y);
    }
    if resp.drag_stopped() {
        st.joy = (0.0, 0.0);
        setter.set_parameter(&params.joystick_x, 0.0);
        setter.set_parameter(&params.joystick_y, 0.0);
        setter.end_set_parameter(&params.joystick_x);
        setter.end_set_parameter(&params.joystick_y);
    }
    let (jx, jy) = (params.joystick_x.value(), params.joystick_y.value());
    joystick(&p, c, u, jx, jy);
    let _ = resp.on_hover_text("joystick: left / right = −X / +X modulation, up / down = pitch bend");

    // front trimmers: PITCH BEND RANGE UP, DOWN, PRESSURE SENSITIVITY
    for (k, (x, y, prm, tip)) in [
        (1.55, 6.75, &params.bend_up, "pitch bend range up"),
        (3.75, 6.75, &params.bend_down, "pitch bend range down"),
        (2.65, 7.05, &params.pressure_sens, "pressure sensitivity"),
    ].into_iter().enumerate() {
        let c = pt(x, y);
        let r = 0.26 * u;
        let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(2.4 * r)), ui.id().with(("vpk_trim", k)), Sense::click_and_drag());
        if resp.drag_started() { setter.begin_set_parameter(prm); }
        if resp.dragged() {
            let v = (prm.unmodulated_normalized_value() - resp.drag_delta().y / (6.0 * u)).clamp(0.0, 1.0);
            setter.set_parameter_normalized(prm, v);
        }
        if resp.drag_stopped() { setter.end_set_parameter(prm); }
        if resp.double_clicked() {
            setter.begin_set_parameter(prm);
            setter.set_parameter(prm, prm.default_plain_value());
            setter.end_set_parameter(prm);
        }
        p.circle_filled(c + Vec2::splat(0.05 * u), r, Color32::from_black_alpha(100));
        p.circle_filled(c, r, Color32::from_rgb(20, 20, 20));
        for t in 0..16 {
            let a = t as f32 / 16.0 * std::f32::consts::TAU;
            let d = Vec2::new(a.cos(), a.sin());
            p.line_segment([c + d * r * 0.78, c + d * r], Stroke::new(0.025 * u, Color32::from_rgb(70, 70, 70)));
        }
        p.circle_filled(c, r * 0.62, Color32::from_rgb(200, 200, 195));
        let a = (-225.0 + 270.0 * prm.unmodulated_normalized_value()).to_radians();
        p.line_segment([c, c + Vec2::new(a.cos(), a.sin()) * r * 0.6], Stroke::new(0.05 * u, Color32::from_rgb(30, 30, 30)));
        let _ = resp.on_hover_text(format!("{tip}: {}", prm));
    }

    // keys: 61, C2..C7; velocity from where the key is pressed (further down = harder)
    let whites: Vec<u8> = (LOW..=HIGH).filter(|n| !is_black(*n)).collect();
    p.rect_filled(rc(KX - 0.12, KT - 0.05, whites.len() as f32 + 0.24, KB - KT + 0.35), 0.05 * u, Color32::from_rgb(14, 14, 14));
    let key_rect = |n: u8| -> Rect {
        let wi = whites.iter().position(|&x| x >= n).unwrap_or(0) as f32;
        if is_black(n) { rc(KX + wi - 0.29, KT, 0.58, 2.9) } else { rc(KX + wi + 0.02, KT, 0.96, KB - KT) }
    };
    let kb = rc(KX, KT, whites.len() as f32, KB - KT);
    let resp = ui.interact(kb, ui.id().with("vpk_keys"), Sense::click_and_drag());
    for &n in &whites {
        let r = key_rect(n);
        let down = st.note == Some(n);
        p.rect_filled(r, 0.06 * u, if down { Color32::from_rgb(214, 208, 192) } else { IVORY });
        let front = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 0.22 * u), r.max);
        p.rect_filled(front, 0.06 * u, if down { Color32::from_rgb(190, 184, 168) } else { Color32::from_rgb(222, 216, 200) });
    }
    for n in (LOW..=HIGH).filter(|n| is_black(*n)) {
        let r = key_rect(n);
        let down = st.note == Some(n);
        p.rect_filled(r.translate(Vec2::new(0.04, 0.06) * u), 0.05 * u, Color32::from_black_alpha(110));
        p.rect_filled(r, 0.05 * u, if down { Color32::from_rgb(52, 52, 54) } else { Color32::from_rgb(18, 18, 19) });
        let cap = Rect::from_min_max(r.min + Vec2::new(0.07, 0.05) * u, Pos2::new(r.max.x - 0.07 * u, r.bottom() - 0.35 * u));
        p.rect_filled(cap, 0.04 * u, if down { Color32::from_rgb(64, 64, 66) } else { Color32::from_rgb(40, 40, 42) });
    }
    let hit = resp.interact_pointer_pos().and_then(|pos| {
        (LOW..=HIGH).filter(|n| is_black(*n)).find(|&n| key_rect(n).contains(pos))
            .or_else(|| whites.iter().copied().find(|&n| key_rect(n).contains(pos)))
            .map(|n| {
                let r = key_rect(n);
                let depth = ((pos.y - r.top()) / r.height()).clamp(0.0, 1.0);
                (n, (30.0 + 97.0 * depth).round() as u8)
            })
    });
    let want = if resp.is_pointer_button_down_on() { hit } else { None };
    if want.map(|w| w.0) != st.note {
        if let Some(n) = st.note { send(Cmd::Note(n, false, 64)); }
        if let Some((n, vel)) = want { send(Cmd::Note(n, true, vel)); }
        st.note = want.map(|w| w.0);
    }
}

/// The keyboard has gone while something on it was held (a project loaded meanwhile can do that): let go of it.
fn release_keyboard(st: &mut UiState, send: &dyn Fn(Cmd), params: &V8Params, setter: &ParamSetter) {
    if let Some(n) = st.note.take() { send(Cmd::Note(n, false, 64)); }
    for (fwd, held) in [(false, &mut st.vpk_rev), (true, &mut st.vpk_fwd)] {
        if std::mem::take(held) { send(Cmd::VpkButton(fwd, false)); }
    }
    if std::mem::take(&mut st.joy) != (0.0, 0.0) {
        for p in [&params.joystick_x, &params.joystick_y] {
            setter.set_parameter(p, 0.0);
            setter.end_set_parameter(p);
        }
    }
}

/// Linear blend of two colours.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

/// Grey level 0..1 with a slight cool tint (chrome).
fn chrome(l: f32) -> Color32 {
    let l = l.clamp(0.0, 1.0);
    Color32::from_rgb((l * 236.0 + 8.0) as u8, (l * 240.0 + 9.0) as u8, (l * 246.0 + 10.0) as u8)
}

/// A surface between two ellipses (centre `c`, radii from `r0` to `r1`, `rings` × 72 cells), coloured per vertex by
/// `col(angle, t)` with t = 0 at r0 and 1 at r1; angle 0 = right, π/2 = towards the viewer (down on screen).
fn ellipse_band(p: &egui::Painter, c: Pos2, r0: Vec2, r1: Vec2, rings: usize, col: &dyn Fn(f32, f32) -> Color32) {
    const N: usize = 72;
    let mut m = egui::Mesh::default();
    for i in 0..=rings {
        let t = i as f32 / rings as f32;
        let r = r0 + (r1 - r0) * t;
        for k in 0..N {
            let a = k as f32 / N as f32 * std::f32::consts::TAU;
            m.colored_vertex(c + Vec2::new(a.cos() * r.x, a.sin() * r.y), col(a, t));
        }
    }
    for i in 0..rings as u32 {
        for k in 0..N as u32 {
            let (a, b) = (i * N as u32 + k, i * N as u32 + (k + 1) % N as u32);
            let (c2, d) = (a + N as u32, b + N as u32);
            m.add_triangle(a, b, d);
            m.add_triangle(a, d, c2);
        }
    }
    p.add(egui::Shape::mesh(m));
}

/// The VPK-5 joystick seen from above: a polished chrome funnel (concave, lit from the top left) with the black
/// knob, which moves the way the stick is pushed (`jx` right, `jy` away from the player = up on screen, −1..1).
fn joystick(p: &egui::Painter, c: Pos2, u: f32, jx: f32, jy: f32) {
    use std::f32::consts::FRAC_PI_4;
    let r = 1.2 * u;
    // light from the top left: `toward(a)` is 1 where the surface normal at angle `a` points at it
    let toward = |a: f32| (a + 3.0 * FRAC_PI_4).cos(); // a = −135° (top left) gives 1
    // contact shadow on the panel
    ellipse_band(p, c + Vec2::new(0.08, 0.1) * u, Vec2::ZERO, Vec2::splat(r * 1.1), 6, &|_, t| {
        Color32::from_black_alpha((80.0 * (1.0 - t * t)) as u8)
    });
    // rolled outer lip (convex): bright on the top left, dark on the bottom right
    ellipse_band(p, c, Vec2::splat(r * 0.88), Vec2::splat(r), 4, &|a, t| {
        let roll = (t * std::f32::consts::PI).sin();
        chrome(0.42 + 0.38 * roll * (0.55 + 0.45 * toward(a)) + 0.3 * (-((a + 2.2) / 0.35).powi(2)).exp() * roll)
    });
    // inside (concave): the wall opposite the light catches it, the wall under the light is in shade; reflected
    // rings, a white reflection on the lower right, darker towards the hole
    ellipse_band(p, c, Vec2::splat(r * 0.13), Vec2::splat(r * 0.88), 16, &|a, t| {
        let lit = 0.5 - 0.5 * toward(a);
        let rings = 0.5 + 0.5 * (t * 11.0 + 0.6 * (2.0 * a).sin()).sin();
        let glint = (-((a - 0.75) / 0.45).powi(2)).exp() * (-((t - 0.55) / 0.22).powi(2)).exp();
        chrome((0.2 + 0.45 * t.powf(0.8) * (0.45 + 0.55 * lit) + 0.12 * rings * t + 0.6 * glint).min(1.0))
    });
    ellipse_band(p, c, Vec2::ZERO, Vec2::splat(r * 0.13), 2, &|_, _| Color32::from_rgb(10, 10, 11));
    // stick: the shaft shows between the hole and the knob when pushed; shadow and knob (a domed black cap)
    let knob = c + Vec2::new(jx, -jy) * 0.62 * u;
    let kr = 0.3 * u;
    if (knob - c).length() > 0.05 * u {
        p.line_segment([c, knob], Stroke::new(0.13 * u, Color32::from_rgb(34, 34, 36)));
        p.line_segment([c, knob], Stroke::new(0.04 * u, Color32::from_rgb(80, 80, 84)));
    }
    ellipse_band(p, knob + Vec2::new(0.16, 0.2) * u, Vec2::ZERO, Vec2::splat(kr * 1.15), 5, &|_, t| {
        Color32::from_black_alpha((110.0 * (1.0 - t * t)) as u8)
    });
    ellipse_band(p, knob, Vec2::ZERO, Vec2::splat(kr), 8, &|a, t| {
        // dome: lighter where the normal faces the light, darkest at the rim; a small specular spot
        let n = toward(a) * t;
        let spec = (-(((t - 0.45) / 0.18).powi(2) + ((a + 2.35) / 0.5).powi(2))).exp();
        mix(Color32::from_rgb(12, 12, 13), Color32::from_rgb(92, 92, 98), (0.35 + 0.35 * n - 0.3 * t * t).max(0.0) + 0.9 * spec)
    });
    p.circle_stroke(knob, kr, Stroke::new(0.02 * u, Color32::from_rgb(6, 6, 6)));
}

fn is_black(n: u8) -> bool { matches!(n % 12, 1 | 3 | 6 | 8 | 10) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::{GROUPS, LEDS, POTS_L, POTS_R};

    fn sorted(mut v: Vec<String>) -> Vec<String> { v.sort(); v }

    #[test]
    fn every_control_has_one_place() {
        let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut buttons: Vec<_> = GROUPS.iter().flat_map(|g| g.1).map(|b| b.id.to_string()).collect();
        buttons.push("a440".into());
        assert_eq!(sorted(buttons), sorted(layout::BUTTONS.iter().map(|b| b.0.to_string()).collect()));
        let mut knobs: Vec<_> = POTS_L.iter().chain(&POTS_R).map(|p| format!("pot{}", p.2)).collect();
        knobs.extend(strings(&["arp_speed", "phones", "master_tune", "master_volume"]));
        assert_eq!(sorted(knobs), sorted(layout::KNOBS.iter().map(|k| k.0.to_string()).collect()));
        let mut leds: Vec<_> = LEDS.iter().map(|l| l.0.to_string()).collect();
        leds.extend(strings(&["up_l", "normal_l", "down_l", "up_r", "normal_r", "down_r"]));
        assert_eq!(sorted(leds), sorted(layout::LEDS.iter().map(|l| l.0.to_string()).collect()));
    }

    #[test]
    fn the_trimmers_are_in_the_order_of_the_table() {
        for row in [&POTS_L, &POTS_R] {
            let x: Vec<f32> = row.iter().map(|p| layout::KNOBS.iter().find(|k| k.0 == format!("pot{}", p.2)).unwrap().1).collect();
            assert!(x.windows(2).all(|w| w[0] < w[1]));
        }
    }

    #[test]
    fn every_pot_has_its_own_channel() {
        let mut all: Vec<_> = layout::KNOBS.iter().filter_map(|k| pot(k.0)).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!((all.len(), n), (16, 16));
    }

    #[test]
    fn every_led_lights_up_alone() {
        for &(id, ..) in layout::LEDS {
            let lit = (0..16 * 8).filter(|b| led(&std::array::from_fn(|i| if i == b / 8 { 1 << (b % 8) } else { 0 }), id)).count();
            assert_eq!(lit, 1, "{id}");
        }
    }

    #[test]
    fn nothing_to_click_overlaps() {
        let square = |id, x, y, a| (id, Rect::from_center_size(Pos2::new(x, y), Vec2::splat(a)));
        let mut all: Vec<_> = layout::BUTTONS.iter().map(|b| square(b.0, b.1, b.2, BUTTON_AREA)).collect();
        all.extend(layout::KNOBS.iter().map(|k| square(k.0, k.1, k.2, KNOB_AREA)));
        let [x, y, w, h] = layout::POWER;
        all.push(("power", Rect::from_center_size(Pos2::new(x, y), Vec2::new(w, h))));
        let front = Rect::from_min_size(Pos2::ZERO, Vec2::new(layout::FRONT.0, layout::FRONT.1));
        for (i, a) in all.iter().enumerate() {
            assert!(front.contains_rect(a.1), "{}", a.0);
            for b in &all[i + 1..] { assert!(!a.1.intersects(b.1), "{} and {}", a.0, b.0); }
        }
    }
}
