//! The pictures of the panel (tools/panel), at exactly the size they have on screen. A worker decodes the smaller image
//! set that is large enough and resamples it; until it is done, and while the window is being resized, the previous
//! textures are stretched. Drawing order: panel, patches (pressed buttons, name, mark), knobs, light.

use crate::layout::{self as l, DIGITS, FRONT, KNOB_COLUMNS, KNOB_EDGE, KNOB_FRAMES, KNOB_PX, LIGHT_MAX, LIGHT_PX, PANEL, PATCHES};
use crate::resample::{decode, reach, resample, Image, Map};
use nih_plug_egui::egui::{self, Color32, ColorImage, Mesh, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// sizes must rest this long before the pictures are made anew
const REST: Duration = Duration::from_millis(150);

struct Set { panel: &'static [u8], patches: &'static [u8], knobs: &'static [u8], light: &'static [u8] }
macro_rules! set {
    ($d:literal) => {
        Set {
            panel: include_bytes!(concat!("../assets/panel/", $d, "/panel.webp")),
            patches: include_bytes!(concat!("../assets/panel/", $d, "/patches.webp")),
            knobs: include_bytes!(concat!("../assets/panel/", $d, "/knobs.webp")),
            light: include_bytes!(concat!("../assets/panel/", $d, "/light.webp")),
        }
    };
}
static LARGE: Set = set!("large");
static SMALL: Set = set!("small");

/// Size of the panel on screen in pixels.
type Size = (usize, usize);

/// Input pixels per output pixel, and the image set as a fraction of the large one.
fn source(size: Size) -> (&'static Set, usize) { if size.0 * 2 <= PANEL.0 { (&SMALL, 2) } else { (&LARGE, 1) } }

pub fn panel_size(width: usize) -> Size { (width, ((width as f64 * PANEL.1 as f64 / PANEL.0 as f64).round() as usize).max(1)) }

/// A picture and its place: pixels from the panel's corner, or from a knob's or light's centre.
struct Piece { at: (i32, i32), image: Image }

/// Everything for one size.
struct Pictures {
    size: Size,
    panel: Image,
    patches: Vec<Piece>,
    knobs: Vec<Piece>,
    light: Vec<Image>,
}

fn make(size: Size, stop: &AtomicBool) -> Option<Pictures> {
    let (set, part) = source(size);
    let step = (PANEL.0 as f64 / (part * size.0) as f64, PANEL.1 as f64 / (part * size.1) as f64);
    // the files are ours and tests decode every one of them
    let open = |data| decode(data).expect("panel picture");
    std::thread::scope(|s| {
        let panel = s.spawn(|| {
            let src = open(set.panel);
            resample(&src, [0, 0, src.w, src.h], Map { at: (0.0, 0.0), step }, size, stop)
        });
        let patches = s.spawn(|| {
            let src = open(set.patches);
            PATCHES.iter().map(|&(_, [x, y, w, h], (ax, ay))| {
                let [x, y, w, h, ax, ay] = [x, y, w, h, ax, ay].map(|v| v / part);
                // only the pixels that the surroundings outside the cut-out have no part in
                let span = |at: usize, len: usize, step: f64| {
                    let (a, b) = ((at as f64 + reach(step)) / step, ((at + len) as f64 - reach(step)) / step);
                    (a.ceil() as usize, (b.floor() - a.ceil()).max(0.0) as usize)
                };
                let ((ox, ow), (oy, oh)) = (span(x, w, step.0), span(y, h, step.1));
                let at = (ox as f64 * step.0 - x as f64 + ax as f64, oy as f64 * step.1 - y as f64 + ay as f64);
                Some(Piece { at: (ox as i32, oy as i32), image: resample(&src, [ax, ay, w, h], Map { at, step }, (ow, oh), stop)? })
            }).collect::<Option<Vec<_>>>()
        });
        let knobs = s.spawn(|| {
            let src = open(set.knobs);
            let side = KNOB_PX / part;
            let n = (side as f64 / step.0).floor() as usize;
            let edge = (KNOB_EDGE as f64 * size.0 as f64 / FRONT.0 as f64).round() as i32;
            // the axis falls between two pixels, as in the file
            let shift = edge as f64 * step.0 - KNOB_EDGE as f64 * (PANEL.0 / part) as f64 / FRONT.0 as f64;
            (0..KNOB_FRAMES).map(|i| {
                let (x, y) = (i % KNOB_COLUMNS * side, i / KNOB_COLUMNS * side);
                let map = Map { at: (x as f64 + shift, y as f64 + shift), step };
                Some(Piece { at: (edge, edge), image: resample(&src, [x, y, side, side], map, (n, n), stop)? })
            }).collect::<Option<Vec<_>>>()
        });
        let light = s.spawn(|| {
            let src = open(set.light);
            let side = LIGHT_PX / part;
            // an odd number of pixels, so that the middle is one
            let n = ((side as f64 / step.0) as usize / 2 * 2).max(2) - 1;
            let edge = (side as f64 - n as f64 * step.0) / 2.0;
            (0..9).map(|i| resample(&src, [i * side, 0, side, side], Map { at: ((i * side) as f64 + edge, edge), step }, (n, n), stop)).collect::<Option<Vec<_>>>()
        });
        let all = (panel.join(), patches.join(), knobs.join(), light.join());
        Some(Pictures { size, panel: all.0.ok()??, patches: all.1.ok()??, knobs: all.2.ok()??, light: all.3.ok()?? })
    })
}

/// One size being made in the background.
struct Job {
    size: Size,
    stop: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Pictures>>>,
    thread: Option<JoinHandle<()>>,
}

impl Job {
    fn start(size: Size, ready: Arc<AtomicBool>) -> Self {
        let (stop, result) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        let (s, r) = (stop.clone(), result.clone());
        let thread = std::thread::Builder::new().name("panel".into()).spawn(move || {
            if let Some(p) = make(size, &s) {
                if let Ok(mut r) = r.lock() { *r = Some(p); }
                ready.store(true, Ordering::Release);
            }
        }).ok();
        Self { size, stop, result, thread }
    }

    fn take(&self) -> Option<Pictures> { self.result.lock().ok()?.take() }
}

impl Drop for Job {
    /// Waits for the worker: a host may unload the plugin right after closing its window.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

/// A picture on the graphics card, in tiles where it is larger than the card allows.
struct Texture { at: (i32, i32), tiles: Vec<([usize; 4], TextureHandle)> }

fn upload(ctx: &egui::Context, piece: &Piece) -> Texture {
    let max = ctx.input(|i| i.max_texture_side).max(1);
    let Image { w, h, px } = &piece.image;
    let mut tiles = vec![];
    for y in (0..*h).step_by(max) {
        for x in (0..*w).step_by(max) {
            let (tw, th) = (max.min(w - x), max.min(h - y));
            let pixels = (y..y + th).flat_map(|r| &px[r * w + x..][..tw]).map(|p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3])).collect();
            tiles.push(([x, y, tw, th], ctx.load_texture("panel", ColorImage { size: [tw, th], pixels }, TextureOptions::LINEAR)));
        }
    }
    Texture { at: piece.at, tiles }
}

/// The parts of a pair of digits that are lit, and the picture of their light.
type Shown = Option<([u8; 2], Texture)>;

struct Textures {
    size: Size,
    panel: Texture,
    patches: Vec<Texture>,
    knobs: Vec<Texture>,
    led: [Texture; 2],
    light: Vec<Image>,
    displays: [Shown; 3],
}

impl Textures {
    fn new(ctx: &egui::Context, p: Pictures) -> Self {
        // an unlit LED is a dark dot, also on the light part of the panel
        let dot = l::LED_RADIUS * p.size.0 as f32 / FRONT.0;
        let led = [(l::DARK, l::DARK), (l::FIELD, l::FIELD_LED)].map(|(ground, led)| {
            upload(ctx, &shine(&p.light, &[(8, 0)], |x, y| if x.hypot(y) < dot { led } else { ground }))
        });
        Self {
            size: p.size,
            panel: upload(ctx, &Piece { at: (0, 0), image: p.panel }),
            patches: p.patches.iter().map(|p| upload(ctx, p)).collect(),
            knobs: p.knobs.iter().map(|p| upload(ctx, p)).collect(),
            led,
            light: p.light,
            displays: [None, None, None],
        }
    }
}

fn to_linear(v: f32) -> f32 { if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }
fn to_srgb(v: f32) -> f32 { if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 } }

/// What to add to a ground of this colour (by the distance from the middle, in pixels) so that it looks lit by these
/// parts, each with its offset in pixels. Light
/// adds up as light, not as pixel values: seven glowing segments would be far too bright otherwise.
fn shine(light: &[Image], parts: &[(usize, i32)], ground: impl Fn(f32, f32) -> [u8; 3]) -> Piece {
    let n = light[0].w;
    let (min, max) = parts.iter().fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let w = n + (max - min) as usize;
    let linear: Vec<f32> = (0..256).map(|v| to_linear(v as f32 / 255.0) * LIGHT_MAX).collect();
    const FINE: f32 = 4096.0;
    let encoded: Vec<f32> = (0..=FINE as usize).map(|v| to_srgb(v as f32 / FINE) * 255.0).collect();
    let mut sum = vec![[0f32; 3]; w * n];
    for &(part, dx) in parts {
        for (row, out) in light[part].px.chunks(n).zip(sum.chunks_mut(w)) {
            for (p, s) in row.iter().zip(&mut out[(dx - min) as usize..]) { for c in 0..3 { s[c] += linear[p[c] as usize]; } }
        }
    }
    let at = |v: f32| encoded[(v.min(1.0) * FINE) as usize];
    let (left, top) = (min - n as i32 / 2, -(n as i32) / 2);
    let px = sum.iter().enumerate().map(|(i, s)| {
        let g = ground((left + (i % w) as i32) as f32, (top + (i / w) as i32) as f32);
        let c = |c: usize| {
            let g = linear[g[c] as usize] / LIGHT_MAX;
            (at(g + s[c]) - at(g) + 0.5) as u8
        };
        // no alpha: added to what is there
        [c(0), c(1), c(2), 0]
    }).collect();
    Piece { at: (left, top), image: Image { w, h: n, px } }
}

/// The frame for an angle (-150 to +150 degrees), and what is left to turn it by.
fn frame(degrees: f32) -> (usize, f32) {
    let apart = 300.0 / (KNOB_FRAMES - 1) as f32;
    let i = ((degrees + 150.0) / apart).round().clamp(0.0, (KNOB_FRAMES - 1) as f32);
    (i as usize, degrees + 150.0 - i * apart)
}

#[derive(Default)]
pub struct Skin {
    textures: Option<Textures>,
    job: Option<Job>,
    /// the size last asked for, and since when
    wanted: Option<(Size, Instant)>,
    /// set by the worker; the window looks at it while idle
    ready: Arc<AtomicBool>,
}

impl Skin {
    pub fn new(ready: Arc<AtomicBool>) -> Self { Self { ready, ..Self::default() } }

    /// The panel with its upper left corner at `corner`, `width` points wide. Nothing is drawn before the first
    /// pictures are ready.
    pub fn place(&mut self, ui: &egui::Ui, corner: Pos2, width: f32) -> Placed {
        let ctx = ui.ctx();
        let ppp = ctx.pixels_per_point();
        let size = panel_size(((width * ppp).round() as usize).max(1));
        if self.ready.swap(false, Ordering::Acquire) {
            if let Some(p) = self.job.as_ref().and_then(Job::take) {
                self.job = None;
                self.textures = Some(Textures::new(ctx, p));
                // as in editor.rs: one repaint, to have this pass drawn
                ctx.request_repaint_after(Duration::from_nanos(1));
            }
        }
        if self.wanted.is_none_or(|w| w.0 != size) { self.wanted = Some((size, Instant::now())); }
        let since = self.wanted.map_or(Duration::ZERO, |w| w.1.elapsed());
        let have = self.job.as_ref().map(|j| j.size).or(self.textures.as_ref().map(|t| t.size));
        if have != Some(size) {
            // nothing to show yet: no reason to wait
            if since >= REST || (self.textures.is_none() && self.job.is_none()) {
                self.job = None; // stops the previous one
                self.ready.store(false, Ordering::Relaxed);
                self.job = Some(Job::start(size, self.ready.clone()));
            } else {
                ctx.request_repaint_after(REST - since);
            }
        }
        let origin = (corner.to_vec2() * ppp).round();
        Placed { origin, size, ppp, painter: ui.painter().clone() }
    }

    fn draw(&self, at: &Placed, texture: &Texture, centre: (i32, i32), turn: f32) {
        let Some(t) = &self.textures else { return };
        // sizes differ while resizing
        let k = Vec2::new(at.size.0 as f32 / t.size.0 as f32, at.size.1 as f32 / t.size.1 as f32);
        for ([x, y, w, h], handle) in &texture.tiles {
            let min = at.origin + Vec2::new(centre.0 as f32, centre.1 as f32)
                + Vec2::new((texture.at.0 + *x as i32) as f32, (texture.at.1 + *y as i32) as f32) * k;
            let r = Rect::from_min_size((min / at.ppp).to_pos2(), Vec2::new(*w as f32, *h as f32) * k / at.ppp);
            let mut m = Mesh::with_texture(handle.id());
            m.add_rect_with_uv(r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            if turn != 0.0 {
                let c = ((at.origin + Vec2::new(centre.0 as f32, centre.1 as f32)) / at.ppp).to_pos2();
                m.rotate(egui::emath::Rot2::from_angle(turn.to_radians()), c);
            }
            at.painter.add(m);
        }
    }

    pub fn panel(&self, at: &Placed) {
        if let Some(t) = &self.textures { self.draw(at, &t.panel, (0, 0), 0.0); }
    }

    pub fn patch(&self, at: &Placed, id: &str) {
        let Some(t) = &self.textures else { return };
        if let Some(i) = PATCHES.iter().position(|p| p.0 == id) { self.draw(at, &t.patches[i], (0, 0), 0.0); }
    }

    pub fn knob(&self, at: &Placed, (x, y): (f32, f32), degrees: f32) {
        let Some(t) = &self.textures else { return };
        let (i, rest) = frame(degrees);
        self.draw(at, &t.knobs[i], at.pixel(x, y), rest);
    }

    pub fn led(&self, at: &Placed, (x, y): (f32, f32), field: bool) {
        if let Some(t) = &self.textures { self.draw(at, &t.led[field as usize], at.pixel(x, y), 0.0); }
    }

    /// Two digits, each bit 0..6 = segments a..g, bit 7 = point.
    pub fn display(&mut self, at: &Placed, i: usize, on: [u8; 2]) {
        let Some(t) = &mut self.textures else { return };
        if t.displays[i].as_ref().is_none_or(|d| d.0 != on) {
            let px = t.size.0 as f32 / FRONT.0;
            let parts: Vec<_> = (0..16).filter(|b| on[b / 8] & 1 << (b % 8) != 0).map(|b| (b % 8, (DIGITS[b / 8] * px).round() as i32)).collect();
            let texture = if parts.is_empty() { Texture { at: (0, 0), tiles: vec![] } } else { upload(at.painter.ctx(), &shine(&t.light, &parts, |_, _| l::WINDOW)) };
            t.displays[i] = Some((on, texture));
        }
        if let Some((_, texture)) = self.textures.as_ref().and_then(|t| t.displays[i].as_ref()) {
            self.draw(at, texture, at.pixel(l::DISPLAYS[i].0, l::DISPLAYS[i].1), 0.0);
        }
    }
}

/// Where the panel is on screen.
pub struct Placed { origin: Vec2, size: Size, ppp: f32, painter: Painter }

impl Placed {
    /// Nearest pixel, from the panel's corner.
    fn pixel(&self, x: f32, y: f32) -> (i32, i32) {
        ((x * self.size.0 as f32 / FRONT.0).round() as i32, (y * self.size.1 as f32 / FRONT.1).round() as i32)
    }
    /// A rectangle around a point, in mm.
    pub fn around(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let k = self.size.0 as f32 / FRONT.0 / self.ppp;
        Rect::from_center_size((self.origin / self.ppp + Vec2::new(x, y) * k).to_pos2(), Vec2::new(w, h) * k)
    }
    pub fn height(&self) -> f32 { self.size.1 as f32 / self.ppp }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zoom;

    static GO: AtomicBool = AtomicBool::new(false);

    /// Width of the panel in points at 100 %: the window without its margins.
    const AT_100: f32 = zoom::DESIGN_W - 20.0;

    #[test]
    fn the_pictures_match_the_table() {
        for (set, part) in [(&LARGE, 1), (&SMALL, 2)] {
            for (data, (w, h)) in [(set.panel, PANEL), (set.patches, l::PATCH_ATLAS), (set.knobs, l::KNOB_ATLAS), (set.light, (LIGHT_PX * 9, LIGHT_PX))] {
                let i = decode(data).unwrap();
                assert_eq!((i.w, i.h), (w / part, h / part));
            }
        }
    }

    #[test]
    fn the_pictures_stay_small() {
        let bytes: usize = [&LARGE, &SMALL].iter().map(|s| s.panel.len() + s.patches.len() + s.knobs.len() + s.light.len()).sum();
        assert!(bytes < 15_000_000, "{bytes}");
    }

    #[test]
    fn never_enlarged() {
        for percent in zoom::STEPS {
            for density in [1.0, 2.0] {
                let size = panel_size((AT_100 * percent as f32 / 100.0 * density) as usize);
                let (_, part) = source(size);
                assert!(size.0 * part <= PANEL.0, "{percent} % at {density}x");
            }
        }
    }

    /// The smallest window loses the most at the edges of a patch: a pressed button and its cut-out must still fit.
    #[test]
    fn patches_cover_the_buttons() {
        let size = panel_size((AT_100 * 0.6) as usize);
        let p = make(size, &GO).unwrap();
        let mm = FRONT.0 / size.0 as f32;
        for &(id, x, y) in l::BUTTONS {
            let piece = &p.patches[PATCHES.iter().position(|q| q.0 == id).unwrap()];
            let (left, top) = (piece.at.0 as f32 * mm, piece.at.1 as f32 * mm);
            let (right, bottom) = (left + piece.image.w as f32 * mm, top + piece.image.h as f32 * mm);
            assert!(left <= x - 4.13 && top <= y - 4.13 && right >= x + 6.0 && bottom >= y + 6.0, "{id}");
        }
    }

    /// Both renders show the same where nothing is pressed: a shifted patch would differ at its edges. (The
    /// frame of the power switch reflects its rocker, which makes 2 of 255.)
    #[test]
    fn patches_continue_the_panel() {
        for width in [1333, 2760] {
            let p = make(panel_size(width), &GO).unwrap();
            for (piece, (id, ..)) in p.patches.iter().zip(PATCHES) {
                let Image { w, h, px } = &piece.image;
                let (mut sum, mut n) = (0u64, 0);
                for y in 0..*h {
                    for x in (0..*w).filter(|x| y == 0 || y == h - 1 || *x == 0 || x + 1 == *w) {
                        let there = p.panel.px[(piece.at.1 as usize + y) * p.size.0 + piece.at.0 as usize + x];
                        for c in 0..3 { sum += px[y * w + x][c].abs_diff(there[c]) as u64; n += 1; }
                    }
                }
                assert!((sum as f64) < 2.5 * n as f64, "{id} at {width}: {}", sum as f64 / n as f64);
            }
        }
    }

    /// The patch of the mark reaches over the frame of the power switch, which must look as it does on the panel.
    #[test]
    fn the_mark_leaves_the_power_switch_alone() {
        for width in [1333, 2760, 5520] {
            let p = make(panel_size(width), &GO).unwrap();
            let mark = &p.patches[PATCHES.iter().position(|q| q.0 == "logo").unwrap()];
            let frame = ((l::POWER[1] - l::POWER[3] / 2.0) * width as f32 / FRONT.0) as usize;
            for y in frame..mark.at.1 as usize + mark.image.h {
                for x in 0..mark.image.w {
                    let there = p.panel.px[y * width + mark.at.0 as usize + x];
                    let here = mark.image.px[(y - mark.at.1 as usize) * mark.image.w + x];
                    assert!((0..3).all(|c| here[c].abs_diff(there[c]) <= 6), "{x}, {y} at {width}: {here:?} {there:?}");
                }
            }
        }
    }

    #[test]
    fn a_tiny_window_is_no_reason_to_panic() {
        for width in [1, 2, 5, 20, 31, 60] { assert!(make(panel_size(width), &GO).is_some(), "{width}"); }
    }

    #[test]
    fn frames_cover_the_turn() {
        assert_eq!(frame(-150.0), (0, 0.0));
        assert_eq!(frame(150.0), (KNOB_FRAMES - 1, 0.0));
        let (i, rest) = frame(1.0);
        assert!((i as f32 * 300.0 / (KNOB_FRAMES - 1) as f32 - 150.0 + rest - 1.0).abs() < 1e-3);
        for d in -150..=150 { assert!(frame(d as f32).1.abs() <= 2.001); }
    }

    #[test]
    fn light_adds_up_as_light() {
        let grey = |v| Image { w: 3, h: 3, px: vec![[v, v, v, 255]; 9] };
        let light = vec![grey(100); 9];
        let one = shine(&light, &[(0, 0)], |_, _| [0; 3]).image.px[0][0] as f32;
        let eight: Vec<_> = (0..8).map(|i| (i, 0)).collect();
        let all = shine(&light, &eight, |_, _| [0; 3]).image.px[0][0] as f32;
        // eight times the light is about 2.4 times the pixel value
        assert!(all > 2.0 * one && all < 2.8 * one, "{one} {all}");
        // less to add on a bright ground, and never beyond white
        assert!((shine(&light, &[(0, 0)], |_, _| [220; 3]).image.px[0][0] as f32) < one / 2.0);
        assert!(shine(&vec![grey(255); 9], &eight, |_, _| [220; 3]).image.px[0][0] <= 35);
        // a dark spot on a bright ground takes more
        let spot = shine(&light, &[(0, 0)], |x, _| if x == 0.0 { [0; 3] } else { [220; 3] }).image.px;
        assert!(spot[1][0] > 2 * spot[0][0] && spot[0] == spot[2]);
        // two digits side by side
        let p = shine(&light, &[(0, -4), (0, 3)], |_, _| [0; 3]);
        assert_eq!((p.image.w, p.at), (10, (-5, -1)));
        assert!(p.image.px[3][0] == 0 && p.image.px[0][0] > 0 && p.image.px[9][0] > 0);
    }

    /// Prints what the targets of the design are about: `cargo test --release speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        for (percent, density) in [(100, 1), (100, 2), (200, 2)] {
            let size = panel_size(AT_100 as usize * percent / 100 * density);
            let t = Instant::now();
            let p = make(size, &GO).unwrap();
            let took = t.elapsed();
            let px = |i: &Image| i.px.len() * 4;
            let bytes = px(&p.panel) + p.patches.iter().chain(&p.knobs).map(|q| px(&q.image)).sum::<usize>();
            let t = Instant::now();
            let lit: Vec<_> = (0..16).map(|b| (b % 8, if b < 8 { 0 } else { 40 })).collect();
            let shine = (px(&shine(&p.light, &lit, |_, _| l::WINDOW).image), t.elapsed());
            println!("{percent} % at {density}x: {took:?}, {:.1} MB, a display {:?}", (bytes + 3 * shine.0) as f64 / 1e6, shine.1);
        }
    }

    #[test]
    fn a_job_can_be_dropped_at_any_time() {
        for wait in [0, 5, 40] {
            let job = Job::start(panel_size(2760), Default::default());
            std::thread::sleep(Duration::from_millis(wait));
            let t = Instant::now();
            drop(job);
            assert!(t.elapsed() < Duration::from_secs(2));
        }
    }
}
