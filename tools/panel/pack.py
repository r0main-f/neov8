"""Turns the renders into the plugin's two image sets and writes the table of positions.

usage: pack.py <folder with the renders> <crate folder>      needs numpy, pillow, cwebp

Every image is in the pixels of the large set; the small set is exactly half of it, so one table serves both."""
import json, math, subprocess, sys
from pathlib import Path
import numpy as np
from PIL import Image, ImageFilter

IN, CRATE = Path(sys.argv[1]), Path(sys.argv[2])
L = json.loads((Path(__file__).parent / "layout.json").read_text())
F = L["front"]
K = 6240 / F["w"]  # pixels per mm
LIGHT_MAX = 1.5    # brightest stored light, 1 = white

lin = lambda a: np.where(a <= .04045, a / 12.92, ((np.maximum(a, 0) + .055) / 1.055) ** 2.4)
srgb = lambda a: np.where(a <= .0031308, a * 12.92, 1.055 * np.maximum(a, 0) ** (1 / 2.4) - .055)
to8 = lambda a: (np.clip(a, 0, 1) * 255 + .5).astype("uint8")


def even(v): return 2 * round(v / 2)


jobs = []
def save(img, name, *options):
    """Both sizes. options: cwebp's, lossless unless told otherwise."""
    for folder, im in (("large", img), ("small", half(img))):
        d = CRATE / "assets/panel" / folder; d.mkdir(parents=True, exist_ok=True)
        tmp = IN / f"{folder}-{name}.png"; im.save(tmp)
        jobs.append(subprocess.Popen(["cwebp", "-quiet", "-metadata", "none", "-m", "6", *(options or ("-lossless", "-q", "100", "-exact")), str(tmp), "-o", str(d / f"{name}.webp")]))


def half(img):
    size = (img.width // 2, img.height // 2)
    if img.mode != "RGBA": return img.resize(size, Image.LANCZOS)
    a = np.asarray(img, float) / 255; a[..., :3] *= a[..., 3:]  # no colour from transparent pixels
    b = np.stack([np.asarray(Image.fromarray(a[..., i].astype("float32")).resize(size, Image.LANCZOS)) for i in range(4)], -1)
    b = np.clip(b, 0, 1); b[..., :3] /= np.maximum(b[..., 3:], 1e-4)
    return Image.fromarray(to8(b), "RGBA")


def load(name): return Image.open(IN / f"{name}.png").convert("RGB")


NEAR = ("-near_lossless", "60", "-q", "100")
up, down = load("up"), load("down")
assert up.size == down.size == (6240, round(F["h"] * K)), up.size
# an even number of rows, so that the small set is exactly half
up, down = (i.crop((0, 0, i.width, i.height // 2 * 2)) for i in (up, down))
save(up, "panel", *NEAR)

# --- what the second render shows differently: pressed buttons, name, mark, power switch. With 2 mm around each, because
# the plugin cannot use the outermost pixels when it makes the picture smaller. Only the rocker of the switch moves; its
# frame is not part of the patch, which would reach into the mark above
def region(x0, y0, x1, y1):
    x, y = even((x0 - F["x"]) * K), even((y0 - F["y"]) * K)
    return x, y, even((x1 - F["x"]) * K) - x, even((y1 - F["y"]) * K) - y
regions = [(b["id"], region(b["x"] - 9.5, b["y"] - 9.5, b["x"] + 10, b["y"] + 10)) for b in L["buttons"]]
p, n, g = L["power"], L["name"], L["logo"]
regions.append(("power", region(p["x"] - 8.5, p["y"] - 9.6, p["x"] + 10, p["y"] + 11.5)))
regions.append(("name", region(n["x"] - 2.1, n["y"] - 2.1, n["x"] + n["w"] + 2.1, n["y"] + 13.7)))
regions.append(("logo", region(g["x"] - 2.1, g["y"] - 2.1, g["x"] + g["w"] + 2.1, g["y"] + 13.7)))
WIDTH, patches, x, y, row = 2048, [], 0, 0, 0
for id, (px, py, w, h) in sorted(regions, key=lambda r: -r[1][3]):
    if x + w > WIDTH: x, y, row = 0, y + row, 0
    patches.append((id, px, py, w, h, x, y)); x += w; row = max(row, h)
atlas = Image.new("RGB", (WIDTH, y + row))
for id, px, py, w, h, ax, ay in patches:
    # into the other picture at the rim, because a raised button shades more of the panel than the patch covers. It starts
    # further in than the plugin may cut off; the switch has no room for that, name and mark do not need it
    start = {"power": .7, "name": -1, "logo": -1}.get(id, 1.8)
    edge = lambda n: np.clip(np.minimum(np.arange(n), np.arange(n)[::-1]) / K - start, 0, 1)
    rim = Image.fromarray(to8(np.minimum(edge(h)[:, None], edge(w)[None])))
    if id == "logo":  # it reaches over the frame of the switch, which reflects the pressed rocker in the second picture
        rim.paste(0, (0, int((p["y"] - p["h"] / 2 - .5 - F["y"]) * K) - py, w, h))
    box = (px, py, px + w, py + h)
    atlas.paste(Image.composite(down.crop(box), up.crop(box), rim), (ax, ay))
save(atlas, "patches", *NEAR)

# --- knob frames. Shadows were computed for linear light and are blended with gamma-encoded values
N, COLS = L["knob_frames"], 10
# the shading around a knob never quite ends and would show as a square, so it fades out towards the edges. What is solid
# stays as it is: the pointer nearly reaches the left and the top one
def ease(d, a, b): t = np.clip((d - a) / (b - a), 0, 1); return t * t * (3 - 2 * t)
def soften(a):
    d = np.arange(len(a)) / K; w = ease(d, 0, 6.5) * ease(d[::-1], 0, 5.5)
    solid = ease(a, .5, .95)
    return a * (solid + (1 - solid) * np.outer(w, w))
frames = [Image.open(IN / f"knob-{i:02}.png") for i in range(N)]
S = even(frames[0].width)
knobs = Image.new("RGBA", (S * COLS, S * math.ceil(N / COLS)))
for i, f in enumerate(frames):
    a = np.asarray(f.convert("RGBA").crop((0, 0, S, S)), float) / 255
    a[..., 3] = 1 - (1 - soften(a[..., 3])) ** (1 / 2.2)
    a[a[..., 3] < 1.5 / 255] = 0
    knobs.paste(Image.fromarray(to8(a), "RGBA"), (i % COLS * S, i // COLS * S))
save(knobs, "knobs", "-near_lossless", "60", "-q", "100", "-alpha_q", "100")

# --- light: a sharp core, the glow in the window, and a faint wide one
E = even(L["light"] * K)
def light(i):
    img = Image.open(IN / f"light-{i}.png").convert("L").resize((E, E), Image.LANCZOS)
    blur = lambda mm: np.asarray(img.filter(ImageFilter.GaussianBlur(mm * K)), float)[..., None] / 255
    a = blur(.06) * [.95, .016, .010] + blur(.35) * [.30, .008, .005] + blur(1.6) * [.13, .002, .002] + blur(5) * [.04, .0005, .0005]
    return Image.fromarray(to8(srgb(a / LIGHT_MAX)))
lights = Image.new("RGB", (E * 9, E))
for i in range(9): lights.paste(light(i), (E * i, 0))
save(lights, "light")

# --- what the light falls on: the window of a display, the black and the light part of the panel
def under(x0, y0, x1, y1):
    x, y, w, h = region(x0, y0, x1, y1)
    return ", ".join(str(int(v)) for v in np.median(np.asarray(up.crop((x, y, x + w, y + h))).reshape(-1, 3), 0))
d = L["displays"][0]
grounds = (under(d["x"] + 1, d["y"] + .8, d["x"] + d["w"] - 1, d["y"] + 1.3), under(60, 52, 66, 56), under(225, 105, 285, 111),
           under(162.9, 55.7, 163.9, 56.7))

# --- the table
def pos(o): return f'{o["x"] - F["x"]:.2f}, {o["y"] - F["y"]:.2f}'
def rows(items): return "".join(f"    ({i}),\n" for i in items)
flag = lambda v: "true" if v else "false"
out = f'''//! Written by tools/panel/pack.py from layout.json: do not edit. Positions are millimetres from the top left of the
//! front, sizes of images are pixels of the large set (the small one has half of them).
#![cfg_attr(rustfmt, rustfmt_skip)]

pub const FRONT: (f32, f32) = ({F["w"]:.1f}, {up.height / K:.2f});
pub const PANEL: (usize, usize) = ({up.width}, {up.height});
/// Cut out of a second picture of the panel: id, place on the panel (x, y, w, h), place in the atlas.
pub const PATCHES: &[(&str, [usize; 4], (usize, usize))] = &[
{rows(f'"{i}", [{a}, {b}, {w}, {h}], ({ax}, {ay})' for i, a, b, w, h, ax, ay in patches)}];
pub const PATCH_ATLAS: (usize, usize) = ({atlas.width}, {atlas.height});

/// A knob's picture: a square, its left and top edge from the axis in mm, the frames from -150 to +150 degrees.
pub const KNOB_PX: usize = {S};
pub const KNOB_EDGE: f32 = {L["knob_sprite"][0]:.1f};
pub const KNOB_FRAMES: usize = {N};
pub const KNOB_COLUMNS: usize = {COLS};
pub const KNOB_ATLAS: (usize, usize) = ({knobs.width}, {knobs.height});

/// Light: squares side by side, centred on a digit (segments a to g, point) or on an LED. Full scale is LIGHT_MAX.
pub const LIGHT_PX: usize = {E};
pub const LIGHT_MAX: f32 = {LIGHT_MAX};
/// What it falls on: a display's window, the black and the light part of the panel.
pub const WINDOW: [u8; 3] = [{grounds[0]}];
pub const DARK: [u8; 3] = [{grounds[1]}];
pub const FIELD: [u8; 3] = [{grounds[2]}];
/// An unlit LED on the light part, and its size in mm.
pub const FIELD_LED: [u8; 3] = [{grounds[3]}];
pub const LED_RADIUS: f32 = 1.3;
/// From the middle of a display to the middles of its two digits.
pub const DIGITS: [f32; 2] = [-6.7, 6.0];

/// Centres: left, right, step.
pub const DISPLAYS: [(f32, f32); 3] = [{", ".join(f"({(d['x'] + d['w'] / 2 - F['x']):.2f}, {(d['y'] + d['h'] / 2 - F['y']):.2f})" for d in L["displays"])}];
pub const BUTTONS: &[(&str, f32, f32)] = &[
{rows(f'"{b["id"]}", {pos(b)}' for b in L["buttons"])}];
/// The last field: on the light trimmer section.
pub const LEDS: &[(&str, f32, f32, bool)] = &[
{rows(f'"{l["id"]}", {pos(l)}, {flag(l.get("field"))}' for l in L["leds"])}];
/// The last field: how far it turns, in degrees.
pub const KNOBS: &[(&str, f32, f32, f32)] = &[
{rows(f'"{k["id"]}", {pos(k)}, {240 if k["scale"] == "nine" else 300}.0' for k in L["knobs"])}];
/// Centre and size.
pub const POWER: [f32; 4] = [{pos(p)}, {p["w"]:.1f}, {p["h"]:.1f}];
'''
(CRATE / "src/layout.rs").write_text(out)
assert not any(j.wait() for j in jobs), "cwebp"
