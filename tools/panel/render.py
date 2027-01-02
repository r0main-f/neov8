"""Builds the panel from layout.json and renders it, seen straight on.

usage: blender -b --factory-startup -P render.py -- <what> <folder with the artwork> <pixels per mm> <samples>

what   up      the panel without knobs, name and mark -> up.png
       down    the same with every button pressed, name and mark printed -> down.png
       all     everything at once, to look at -> all.png
       knob    a knob in KNOB_FRAMES positions with its shadow, on nothing -> knob-00.png ..."""
import json, math, sys
from pathlib import Path
import bpy
from mathutils import Vector

WHAT, OUT, PPMM, SAMPLES = sys.argv[-4], Path(sys.argv[-3]), float(sys.argv[-2]), int(sys.argv[-1])
L = json.loads((Path(__file__).parent / "layout.json").read_text())
X0, Y0 = L["front"]["x"], L["front"]["y"]
X1, Y1 = X0 + L["front"]["w"], Y0 + L["front"]["h"]
M = L["mylar"]; MX0, MX1 = M["x"], M["x"] + M["w"]
# what the caps look like in an evenly lit photo, sRGB
CAPS = {"cream": "efddba", "red": "bb0a0c", "blue": "31868b", "grey": "514e4a"}

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene


def rgb(h):
    c = [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]
    return tuple((v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4) for v in c) + (1.0,)


def material(name, colour=None, rough=.5, coat=0.0, image=None, grain=0.0, grain_size=8.0, tint=None, shine=.5):
    """image: laid over the whole proof area by position. grain: depth of the surface texture in mm."""
    m = bpy.data.materials.new(name); m.use_nodes = True
    n, k = m.node_tree.nodes, m.node_tree.links
    b = n["Principled BSDF"]
    b.inputs["Roughness"].default_value = rough
    b.inputs["Coat Weight"].default_value = coat
    b.inputs["Coat Roughness"].default_value = .18
    b.inputs["Specular IOR Level"].default_value = shine
    if colour: b.inputs["Base Color"].default_value = colour
    pos = n.new("ShaderNodeNewGeometry")
    if image:
        mp = n.new("ShaderNodeMapping"); mp.vector_type = "TEXTURE"
        mp.inputs["Location"].default_value = (X0, -Y1, 0); mp.inputs["Scale"].default_value = (X1 - X0, Y1 - Y0, 1)
        t = n.new("ShaderNodeTexImage"); t.image = bpy.data.images.load(str(OUT / image)); t.interpolation = "Cubic"; t.extension = "EXTEND"
        k.new(pos.outputs["Position"], mp.inputs["Vector"]); k.new(mp.outputs["Vector"], t.inputs["Vector"])
        src = t.outputs["Color"]
        if tint:
            x = n.new("ShaderNodeMix"); x.data_type = "RGBA"; x.blend_type = "MULTIPLY"; x.inputs["Factor"].default_value = 1
            k.new(src, x.inputs["A"]); x.inputs["B"].default_value = tint; src = x.outputs["Result"]
        k.new(src, b.inputs["Base Color"])
    if grain:
        z = n.new("ShaderNodeTexNoise"); z.inputs["Scale"].default_value = grain_size; z.inputs["Detail"].default_value = 3
        k.new(pos.outputs["Position"], z.inputs["Vector"])
        u = n.new("ShaderNodeBump"); u.inputs["Distance"].default_value = grain; u.inputs["Strength"].default_value = 1
        k.new(z.outputs["Fac"], u.inputs["Height"]); k.new(u.outputs["Normal"], b.inputs["Normal"])
    return m


def add(name, data, mat, loc=(0, 0, 0), rot=0.0):
    o = bpy.data.objects.new(name, data); data.materials.append(mat) if not data.materials else None
    o.location = loc; o.rotation_euler = (0, 0, rot); scene.collection.objects.link(o)
    return o


def outline(curve, pts):
    s = curve.splines.new("POLY"); s.points.add(len(pts) - 1); s.use_cyclic_u = True
    for p, q in zip(s.points, pts): p.co = (*q, 0, 1)


def round_rect(cx, cy, w, h, r, n=8):
    out = []
    for qx, qy, a0 in ((1, 1, 0), (-1, 1, 90), (-1, -1, 180), (1, -1, 270)):
        for i in range(n + 1):
            a = math.radians(a0 + 90 * i / n)
            out.append((cx + qx * (w / 2 - r) + r * math.cos(a), cy + qy * (h / 2 - r) + r * math.sin(a)))
    return out


def loft(name, rings, smooth=40):
    """A closed body through rings of equally many points, from the bottom up."""
    n = len(rings[0]); v = [p for r in rings for p in r]
    f = [(i * n + k, i * n + (k + 1) % n, (i + 1) * n + (k + 1) % n, (i + 1) * n + k) for i in range(len(rings) - 1) for k in range(n)]
    f.append(tuple(range((len(rings) - 1) * n, len(rings) * n)))
    m = bpy.data.meshes.new(name); m.from_pydata(v, [], f); m.validate()
    m.shade_smooth(); m.set_sharp_from_angle(angle=math.radians(smooth))
    return m


def flat(name, mat, z, half, bevel, outlines, segments=3):
    """A sheet: the first outline, with the others cut out of it. half = half its thickness."""
    c = bpy.data.curves.new(name, "CURVE"); c.dimensions = "2D"; c.fill_mode = "BOTH"
    c.extrude = half; c.bevel_depth = bevel; c.bevel_resolution = segments
    for o in outlines: outline(c, o)
    return add(name, c, mat, (0, 0, z))


def circle(x, y, r, n=64): return [(x + r * math.cos(2 * math.pi * i / n), y + r * math.sin(2 * math.pi * i / n)) for i in range(n)]
def rect(x0, y0, x1, y1): return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def body(name, mat, x, y, sections, rot=0.0):
    """A turned or prismatic part from (outline points, z) sections."""
    return add(name, loft(name, [[(px, py, z) for px, py in pts] for pts, z in sections]), mat, (x, y, 0), rot)


# the panel leaves out the things that move
PANEL = WHAT != "knob"
# a finger would cover the button: seen from above it takes some shade, too, to show that it went down
PRESSED, SHADE = (2.9, .8) if WHAT == "down" else (0.0, 1.0)
black = material("knob", rgb("0c0c0e"), .34, grain=.006, grain_size=4)
# seen from straight above, steep sides would mirror the light panel and look like glass
black.node_tree.nodes["Principled BSDF"].inputs["IOR"].default_value = 1.14
white = material("line", rgb("efeae0"), .5)


def panel():
    void = material("back", (.004, .004, .004, 1), .8)
    back = bpy.data.meshes.new("back"); back.from_pydata([(X0 - 30, 30, -5.5), (X1 + 30, 30, -5.5), (X1 + 30, -160, -5.5), (X0 - 30, -160, -5.5)], [], [(3, 2, 1, 0)])
    add("back", back, void)

    # mylar on its metal plate, with the cut-outs
    plate = bpy.data.curves.new("plate", "CURVE"); plate.dimensions = "2D"; plate.fill_mode = "BOTH"
    plate.extrude = .9; plate.bevel_depth = .05; plate.bevel_resolution = 2
    outline(plate, rect(MX0, -M["h"] - 1, MX1, 1))
    for b in L["buttons"]: outline(plate, round_rect(b["x"], -b["y"], L["cutout"], L["cutout"], .25, 4))
    add("plate", plate, material("mylar", rough=.38, image="print.png" if WHAT == "up" else "named.png", grain=.010, grain_size=3.5, shine=.28), (0, 0, -.95))

    # painted steel: lips above and below, rack ears with their holes
    steel = material("steel", rgb("c9c8bf"), .45, grain=.03, grain_size=1.6)
    for y in (3.4 / 2 + .05, -M["h"] - 3.4 / 2 - .05): flat("lip", steel, .6, 2, .7, [rect(MX0 + .2, y - 1.0, MX1 - .2, y + 1.0)], 5)
    for e in L["ears"]:
        holes = [round_rect(e["slot_x"], -y, 11.8, 10.0, 4.99, 12) for y in e["slots"]] + [circle(e["hole_x"], -y, 2.85) for y in e["holes"]]
        flat("ear", steel, .3, 1.1, .35, [rect(e["x"] + .35, -Y1 + .35, e["x2"] - .35, -Y0 - .35)] + holes, 4)
        # behind the slots: the rack, dark but not black
        r0 = bpy.data.meshes.new("rack"); r0.from_pydata([(e["x"] - 5, 10, -3), (e["x2"], 10, -3), (e["x2"], -140, -3), (e["x"] - 5, -140, -3)], [], [(3, 2, 1, 0)])
        add("rack", r0, material("rack", (.012, .012, .013, 1), .7))

    metal = material("metal", rgb("b9b3a9"), .33); metal.node_tree.nodes["Principled BSDF"].inputs["Metallic"].default_value = .85
    dull = material("dull", rgb("1b1b1d"), .5, grain=.03, grain_size=2); hole = material("hole", (.002, .002, .002, 1), 1)

    # headphone jack: washer, nut, sleeve, hole
    x, y = L["jack"]["x"], -L["jack"]["y"]
    ring = lambda r, n=72: circle(0, 0, r, n)
    body("washer", metal, x, y, [(ring(7.7), 0), (ring(7.7), .6), (ring(7.5), .8)])
    hexa = lambda r: [(r * math.cos(t) * s, r * math.sin(t) * s) for t, s in ((2 * math.pi * i / 72, math.cos(math.pi / 6) / math.cos((2 * math.pi * i / 72 + math.pi / 6) % (math.pi / 3) - math.pi / 6)) for i in range(72))]
    body("nut", metal, x, y, [(hexa(7.5), .8), (hexa(7.5), 2.7), (hexa(7.0), 3.1), (ring(5.6), 3.2)], .12)
    body("sleeve", dull, x, y, [(ring(5.0), 3), (ring(5.0), 4.1), (ring(4.7), 4.4)])
    body("rim", material("rim", rgb("2a2a2c"), .35), x, y, [(ring(3.9), 4.3), (ring(3.7), 4.8)])
    body("bore", hole, x, y, [(ring(3.1), 4.7), (ring(3.1), 4.83)])

    # keyboard socket: a 3-pin XLR with its latch
    s = L["socket"]; x, y = s["x"], -s["y"]
    body("socket", dull, x, y, [(round_rect(0, 0, s["w"], s["h"], .8, 6), 0), (round_rect(0, 0, s["w"], s["h"], .8, 6), 1.5), (round_rect(0, 0, s["w"] - .7, s["h"] - .7, .6, 6), 1.8)])
    body("well", hole, x, y, [(ring(9.9), 1.7), (ring(9.9), 1.84)])
    slot = bpy.data.meshes.new("slot"); slot.from_pydata([(x + 8, y - 2.6, 1.85), (x + 13, y - 2.6, 1.85), (x + 13, y + 2.6, 1.85), (x + 8, y + 2.6, 1.85)], [], [(0, 1, 2, 3)]); add("slot", slot, hole)
    body("shell", metal, x, y, [(ring(7.9), 1.8), (ring(7.9), 3.2), (ring(7.6), 3.5), (ring(6.9), 3.5), (ring(6.7), 3.2), (ring(6.7), 1.95)])
    insert = [(min(px, 4.6), py) for px, py in ring(6.6)]
    body("insert", dull, x, y, [(insert, 1.9), (insert, 2.9), ([(px * .97, py * .97) for px, py in insert], 3.0)])
    for px, py in ((-.2, 4.1), (-4.1, .1), (-.2, -4.0)): body("pin", hole, x + px, y + py, [(ring(1.25, 32), 3.0), (ring(1.25, 32), 3.06)])
    latch = lambda g: [(px, py) for px, py in round_rect(0, 0, 5.9 - g, 9.5 - g, 1.2, 6)]
    body("latch", material("latch", rgb("3d4042"), .42, grain=.02, grain_size=3), x + 14.2, y - .2, [(latch(0), 1.8), (latch(0), 3.1), (latch(.8), 3.6)])
    for px, py, a in ((12.7, 8.6, .78), (-13.2, -8.0, 1.05)):
        body("screw", metal, x + px, y + py, [(ring(2.5), 1.8), (ring(2.45), 2.2), (ring(1.6), 2.6), (ring(.8), 2.7)])
        for t in (0, math.pi / 2):
            m = bpy.data.meshes.new("cross"); m.from_pydata([(-1.25, -.3, 2.74), (1.25, -.3, 2.74), (1.25, .3, 2.74), (-1.25, .3, 2.74)], [], [(0, 1, 2, 3)]); add("cross", m, hole, (x + px, y + py, 0), a + t)

    # power switch: a white frame, and a rocker that is on with its lower half down
    p = L["power"]; x, y = p["x"], -p["y"]
    frame = lambda g: round_rect(0, 0, p["w"] - g, p["h"] - g, .5, 6)
    inner = lambda g: round_rect(0, 0, p["rw"] + .7 + g, p["rh"] + .7 + g, .3, 6)
    body("frame", material("frame", rgb("ece8dc"), .4), x, y, [(frame(0), 0), (frame(0), .9), (frame(1.6), 2.2), (inner(.5), 2.3), (inner(0), 2.0), (inner(0), .1)])
    w, h = p["rw"] / 2, p["rh"] / 2
    hi, lo = (2.6, 4.6) if WHAT == "down" else (5.4, 1.9)
    prof = [(h, hi), (h * .97, hi + .15)] + [(h * (1 - 2 * i / 24), (hi * (1 - i / 24) + lo * i / 24) - 1.1 * math.sin(math.pi * i / 24)) for i in range(1, 24)] + [(-h * .97, lo + .15), (-h, lo)]
    v = [(sx * w, yy, z) for yy, z in prof for sx in (-1, 1)] + [(sx * w, yy, -1) for yy, _ in prof for sx in (-1, 1)]
    n = len(prof); f = [(2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1) for i in range(n - 1)]
    f += [(2 * i + o, 2 * n + 2 * i + o, 2 * n + 2 * i + 2 + o, 2 * i + 2 + o) for i in range(n - 1) for o in (0, 1)] + [(0, 1, 2 * n + 1, 2 * n), (2 * n - 2, 4 * n - 2, 4 * n - 1, 2 * n - 1)]
    m = bpy.data.meshes.new("rocker"); m.from_pydata(v, [], f); m.validate(); m.shade_smooth(); m.set_sharp_from_angle(angle=math.radians(40))
    o = add("rocker", m, material("rocker", rgb("c3121c"), .3, shine=.5), (x, y, 0))
    b = o.modifiers.new("soft", "BEVEL"); b.width = .25; b.segments = 3; b.limit_method = "ANGLE"

    for b in L["buttons"]:
        add(b["id"], cap_mesh(), mats[b["colour"]], (b["x"], -b["y"], -PRESSED))


# --- key caps: slightly smaller towards the top, soft edges, a barely hollow top
def cap_mesh():
    w, r, h, e, rings = L["cap"], .95, 3.4, .42, []
    def ring(size, rad, z): rings.append([(x, y, z) for x, y in round_rect(0, 0, size, size, rad, 8)])
    ring(w, r, -4); ring(w - .12, r, h - e)
    for i in range(1, 7):
        a = math.radians(15 * i); ring(w - .12 - 2 * e * (1 - math.cos(a)), r - e * (1 - math.cos(a)), h - e + e * math.sin(a))
    ring(w - 1.8, .5, h - .05); ring(w - 3.4, .3, h - .09)
    return loft("cap", rings, 60)
mats = {} if not PANEL else {c: material(c, rough=.44, image="caps.png", tint=tuple(SHADE * v for v in rgb(h)[:3]) + (1,), grain=.022, grain_size=5) for c, h in CAPS.items()}


# --- pointer knob
def teardrop(r, tip, z, n=72, rt=.55):
    """A circle of radius r drawn out to a slightly blunt point at distance tip; the point is up (+y)."""
    d = tip - rt; a = math.acos((r - rt) / d); pts = []  # the tangents touch the circles at this angle from the axis
    for i in range(n + 1):
        t = math.pi / 2 + a + (2 * math.pi - 2 * a) * i / n; pts.append((r * math.cos(t), r * math.sin(t), z))
    for i in range(13):
        t = math.pi / 2 - a + 2 * a * i / 12; pts.append((rt * math.cos(t), d + rt * math.sin(t), z))
    return pts
BASE, TOP, H = (5.6, 7.6), (4.8, 6.35), 12.5
def knob_mesh():
    rings = [teardrop(*BASE, .25), teardrop(BASE[0], BASE[1], 1.0)]
    for i in range(1, 9):
        t = i / 8; rings.append(teardrop(BASE[0] + (TOP[0] - BASE[0]) * t, BASE[1] + (TOP[1] - BASE[1]) * t, 1 + (H - 1.35) * t))
    for i in range(1, 7):
        a = math.radians(15 * i); e = .35 * (1 - math.cos(a)); rings.append(teardrop(TOP[0] - e, TOP[1] - e, H - .35 + .35 * math.sin(a)))
    return loft("knob", rings, 35)
def line_mesh():
    """The white line: along the top, then down the pointed edge."""
    w = .33; path = [(-1.1, H + .03), (TOP[1] - .3, H + .03), (TOP[1] + .03, H - .05), (TOP[1] + .08, H - .4)]
    path += [(TOP[1] + .08 + (BASE[1] - TOP[1]) * t, H - .4 - (H - 1.2) * t) for t in (.5, 1)]
    v = [(s * w, y, z) for y, z in path for s in (-1, 1)]
    m = bpy.data.meshes.new("line"); m.from_pydata(v, [], [(2 * i, 2 * i + 1, 2 * i + 3, 2 * i + 2) for i in range(len(path) - 1)]); return m


def knob(x, y, degrees):
    a = -math.radians(degrees)
    return add("knob", knob_mesh(), black, (x, -y, 0), a), add("line", line_mesh(), white, (x, -y, 0), a)


SPRITE = L["knob_sprite"]  # the square a knob's picture covers, around its axis
if PANEL: panel()
if WHAT == "all":
    for i, k in enumerate(L["knobs"]): knob(k["x"], k["y"], (0, -60, 35, -110, 80)[i * 7 % 5])
if WHAT == "knob":
    # where most knobs are; the light is far enough away to look the same elsewhere
    kx, ky = 325.0, 75.0
    parts = knob(kx, ky, 0)
    m = bpy.data.meshes.new("floor"); m.from_pydata([(kx - 99, -ky - 99, 0), (kx + 99, -ky - 99, 0), (kx + 99, -ky + 99, 0), (kx - 99, -ky + 99, 0)], [], [(0, 1, 2, 3)])
    add("floor", m, material("floor", (.5, .5, .5, 1), .9)).is_shadow_catcher = True


# --- one large soft light from the upper left, a weak one opposite, even surroundings
def area(loc, size, power, target):
    d = bpy.data.lights.new("area", "AREA"); d.shape = "DISK"; d.size = size; d.energy = power
    o = bpy.data.objects.new("area", d); o.location = loc; scene.collection.objects.link(o)
    o.rotation_euler = (Vector(target) - Vector(loc)).to_track_quat("-Z", "Y").to_euler()
cx, cy = ((X0 + X1) / 2, -(Y0 + Y1) / 2) if PANEL else (kx, -ky)
# far away, so that both ends of the front get the same light and a knob's picture fits anywhere
FAR = 5
def lamp(dx, dy, dz, size, power, far=FAR):
    area((cx + dx * far, cy + dy * far, dz * far), size * far, power * far * far, (cx, cy, 0))
lamp(-420, 520, 620, 260, 5.9e6)
lamp(500, -100, 700, 500, 7e5)
# its faint reflection keeps the black from looking flat
lamp(-130, 170, 420, 120, 1.1e5)
w = bpy.data.worlds.new("w"); scene.world = w; w.use_nodes = True
n, k = w.node_tree.nodes, w.node_tree.links
bg = n["Background"]; bg.inputs["Color"].default_value = (.95, .97, 1, 1)
# bright enough to fill the shadows, dimmer in reflections: a white room would turn black plastic grey
ray, mix = n.new("ShaderNodeLightPath"), n.new("ShaderNodeMapRange")
mix.inputs["To Min"].default_value, mix.inputs["To Max"].default_value = .5, .16
k.new(ray.outputs["Is Glossy Ray"], mix.inputs["Value"]); k.new(mix.outputs["Result"], bg.inputs["Strength"])

box = (X0, Y0, X1, Y1) if PANEL else (kx + SPRITE[0], ky + SPRITE[0], kx + SPRITE[1], ky + SPRITE[1])
cam = bpy.data.cameras.new("cam"); cam.type = "ORTHO"; cam.ortho_scale = max(box[2] - box[0], box[3] - box[1]); cam.clip_end = 2000
o = bpy.data.objects.new("cam", cam); o.location = ((box[0] + box[2]) / 2, -(box[1] + box[3]) / 2, 500); scene.collection.objects.link(o); scene.camera = o
r = scene.render
r.resolution_x, r.resolution_y, r.resolution_percentage = round((box[2] - box[0]) * PPMM), round((box[3] - box[1]) * PPMM), 100
r.engine = "CYCLES"; r.image_settings.file_format = "PNG"; r.image_settings.color_depth = "16"
r.image_settings.color_mode = "RGB" if PANEL else "RGBA"; r.film_transparent = not PANEL
scene.view_settings.view_transform = "Standard"; scene.view_settings.look = "None"
c = scene.cycles; c.samples = SAMPLES; c.use_denoising = True; c.max_bounces = 6; c.pixel_filter_type = "BLACKMAN_HARRIS"; c.filter_width = 1.2
p = bpy.context.preferences.addons["cycles"].preferences
p.compute_device_type = "METAL"; p.get_devices()
for d in p.devices: d.use = d.type == "METAL"
c.device = "GPU"
r.use_persistent_data = True
if PANEL:
    r.filepath = str(OUT / f"{WHAT}.png"); bpy.ops.render.render(write_still=True)
else:
    n = L["knob_frames"]
    for i in range(n):
        for p in parts: p.rotation_euler[2] = -math.radians(-150 + 300 * i / (n - 1))
        r.filepath = str(OUT / f"knob-{i:02}.png"); bpy.ops.render.render(write_still=True)
