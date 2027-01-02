"""Silk-screen artwork from layout.json: print.svg (the mylar), named.svg (the same with name and maker's mark), caps.svg
(digits on the key caps), light-*.svg (everything that can light up, white on black). Text becomes outlines, so the result does not depend on installed fonts.

usage: artwork.py <output folder>      needs fonttools"""
import json, math, sys
from pathlib import Path
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
import lettering

HERE = Path(__file__).parent
L = json.loads((HERE / "layout.json").read_text())
WHITE, INK, BLACK, FIELD = "#f4f4f6", "#1a191d", "#131418", "#d3d4bf"
WINDOW, SEGMENT = "#250609", "#4a0c12"  # display behind the red window: off
FONTS = {"futura": ("Jost.ttf", 800), "helvetica": ("Arimo.ttf", 650), "eurostile": ("Michroma.ttf", None)}
_fonts = {}


def font(name, weight=None):
    file, default = FONTS[name]
    key = (file, weight or default)
    if key not in _fonts:
        f = TTFont(HERE / "fonts" / file)
        if key[1]: f = instantiateVariableFont(f, {"wght": key[1]})
        _fonts[key] = f
    return _fonts[key]


def text(s, x, y, cap, name, colour, weight=None, track=0.0, width=None, bold=0.0):
    """Centred at x, capitals centred at y. cap = height of a capital, track = extra space per letter, in mm."""
    f = font(name, weight)
    gs, cmap = f.getGlyphSet(), f.getBestCmap()
    bp = BoundsPen(gs); gs[cmap[ord("H")]].draw(bp)
    k = cap / bp.bounds[3]
    glyphs, at = [], 0.0
    for c in s:
        g = gs[cmap[ord(c)]]
        glyphs.append((g, at)); at += g.width * k + track
    total = at - track
    sx = width / total if width else 1.0
    out = []
    for g, gx in glyphs:
        pen = SVGPathPen(gs)
        g.draw(TransformPen(pen, (k * sx, 0, 0, -k, x + (gx - total / 2) * sx, y + cap / 2)))
        out.append(pen.getCommands())
    stroke = f' stroke="{colour}" stroke-width="{bold}" stroke-linejoin="round"' if bold else ""
    return f'<path d="{"".join(out)}" fill="{colour}"{stroke}/>'


def rounded(pts, r, closed):
    """A path through pts with round corners."""
    n, d = len(pts), []
    def toward(a, b):
        l = math.dist(a, b); t = min(r, l / 2) / l
        return a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t
    for i, p in enumerate(pts):
        if not closed and i in (0, n - 1):
            d.append(f'{"M" if i == 0 else "L"}{p[0]:.3f} {p[1]:.3f}'); continue
        a, b = toward(p, pts[i - 1]), toward(p, pts[(i + 1) % n])
        d.append(f'{"L" if d else "M"}{a[0]:.3f} {a[1]:.3f}Q{p[0]:.3f} {p[1]:.3f} {b[0]:.3f} {b[1]:.3f}')
    return "".join(d) + ("Z" if closed else "")


# a 0.56 inch digit: 14.2 x 7.6 mm, leaning 8 degrees, origin at its centre
SLANT = math.tan(math.radians(8))
def segments():
    h, w, t, gap = 14.2 / 2, 7.3 / 2, 1.35, 0.14
    def bar(x0, x1, y):
        e = t / 2
        return [(x0 + gap, y), (x0 + e + gap, y - e), (x1 - e - gap, y - e), (x1 - gap, y), (x1 - e - gap, y + e), (x0 + e + gap, y + e)]
    def post(x, y0, y1):
        return [(py, px) for px, py in bar(y0, y1, x)]
    l, r, top, bot = -w + t / 2, w - t / 2, -h + t / 2, h - t / 2
    s = {"a": bar(l, r, top), "b": post(r, top, 0), "c": post(r, 0, bot), "d": bar(l, r, bot), "e": post(l, 0, bot), "f": post(l, top, 0), "g": bar(l, r, 0)}
    return {k: [(x - y * SLANT, y) for x, y in v] for k, v in s.items()}
SEG = segments()
DIGIT = {"0": "abcdef", "1": "bc", "2": "abdeg", "3": "abcdg", "4": "bcfg", "5": "acdfg", "6": "acdefg", "7": "abc", "8": "abcdefg", "9": "abcdfg", " ": ""}


def digit(cx, cy, on, point, colour):
    out = [f'<polygon points="{" ".join(f"{cx + x:.3f},{cy + y:.3f}" for x, y in SEG[s])}" fill="{colour}" stroke="{colour}" stroke-width=".12" stroke-linejoin="round"/>' for s in on]
    if point: out.append(f'<circle cx="{cx + 4.2:.3f}" cy="{cy + 6.35:.3f}" r=".78" fill="{colour}"/>')
    return "".join(out)


def digits(d, shown, colour):
    """shown: two entries like "3" or "3."; None = all segments"""
    cx, cy = d["x"] + d["w"] / 2, d["y"] + d["h"] / 2
    return "".join(digit(cx + o, cy, DIGIT["8"] if s is None else DIGIT[s[0]], s is None or "." in s, colour)
                   for o, s in zip((-6.7, 6.0), shown or (None, None)))


def svg(body, box=None):
    f = L["front"]
    x0, y0, w, h = box or (f["x"], f["y"], f["w"], f["h"])
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x0} {y0} {w} {h}" width="{w}mm" height="{h}mm">{body}</svg>\n'


def scale_marks(k):
    """The dots around a knob. Numbers or signs depend on the scale."""
    col, kind, out = INK if k["ink"] == "black" else WHITE, k["scale"], []
    n, first = (9, -210) if kind == "nine" else (11, -240)
    for i in range(n):
        a = math.radians(first + 30 * i); c, s = math.cos(a), math.sin(a)
        out.append(f'<circle cx="{k["x"] + 8.75 * c:.3f}" cy="{k["y"] + 8.75 * s:.3f}" r=".62" fill="{col}"/>')
        if kind == "ten":
            r = 11.25 if i == 10 else 10.85
            out.append(text(str(i), k["x"] + r * c, k["y"] + r * s, 1.25, "futura", col, 700))
    if kind == "bipolar": out.append(text("0", k["x"], k["y"] - 10.85, 1.25, "futura", col, 700))
    if kind in ("bipolar", "plusminus"):
        for s, dx in (("−", -6.4), ("+", 6.5)): out.append(text(s, k["x"] + dx, k["y"] + 7.75, 1.9, "helvetica", col, 700))
    return "".join(out)


def print_layer(named):
    m, f = L["mylar"], L["field"]
    o = [f'<rect x="-40" y="-10" width="{m["w"] + 80}" height="{m["h"] + 20}" fill="{BLACK}"/>',
         f'<rect x="{f["x"]}" y="{f["y"]}" width="{f["x2"] - f["x"]}" height="{f["y2"] - f["y"]}" rx="{f["r"]}" fill="{FIELD}"/>']
    o += [f'<path d="{rounded(l["pts"], l["r"], l["closed"])}" fill="none" stroke="{WHITE}" stroke-width="{l["w"]}"/>' for l in L["lines"]]
    for d in L["displays"]:
        o.append(f'<rect x="{d["x"]}" y="{d["y"]}" width="{d["w"]}" height="{d["h"]}" fill="{WINDOW}"/>' + digits(d, None, SEGMENT))
    for l in L["leds"]:
        o.append(f'<circle cx="{l["x"]}" cy="{l["y"]}" r="1.3" fill="{"#35141c" if l.get("field") else "#26141a"}"/>')
    for l in L["labels"]:
        # the line between LEFT and RIGHT breaks around the octave labels
        if l["text"] in ("UP", "NORMAL", "DOWN"):
            o.append(f'<rect x="{l["x"] - .9}" y="{l["y"] - 1.25}" width="1.8" height="2.5" fill="{BLACK}"/>')
    for l in L["labels"]:
        o.append(text(l["text"], l["x"], l["y"], l["cap"], l["font"], INK if l.get("ink") == "black" else WHITE, l.get("weight"),
                      l.get("track", 0.0), l.get("width"), .42 if l["font"] == "eurostile" else 0.0))
    o += [scale_marks(k) for k in L["knobs"]]
    if named:
        o.append(lettering.name(L["name"]["x"], L["name"]["y"], L["name"]["w"], WHITE))
        o.append(lettering.logo(L["logo"]["x"], L["logo"]["y"], L["logo"]["w"], WHITE))
    return svg("".join(o))


def caps_layer():
    return svg('<rect x="-50" y="-50" width="600" height="300" fill="#fff"/>' +
               "".join(text(b["digit"], b["x"], b["y"] + .1, 3.55, "helvetica", "#211d1a", 560) for b in L["buttons"] if b.get("digit")))


if __name__ == "__main__":
    out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
    (out / "print.svg").write_text(print_layer(False))
    (out / "named.svg").write_text(print_layer(True))
    (out / "caps.svg").write_text(caps_layer())
    # what can light up, each alone in a square of LIGHT mm: the parts of a digit, its point, an LED
    half = L["light"] / 2
    for i, k in enumerate("abcdefg."):
        (out / f"light-{i}.svg").write_text(svg('<rect x="-50" y="-50" width="100" height="100" fill="#000"/>' + digit(0, 0, k.strip("."), k == ".", "#fff"), (-half, -half, 2 * half, 2 * half)))
    (out / "light-8.svg").write_text(svg('<rect x="-50" y="-50" width="100" height="100" fill="#000"/><circle r="1.2" fill="#fff"/>', (-half, -half, 2 * half, 2 * half)))
