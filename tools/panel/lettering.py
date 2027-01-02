"""The name, its subtitle and the maker's mark, drawn by hand as strokes and polygons. Coordinates are arbitrary units,
scaled to the width asked for."""


def path(pts, r=0.0, closed=False):
    """Points as an SVG path with round corners of radius r (or a list of radii, one per point)."""
    n, d = len(pts), []
    rs = r if isinstance(r, (list, tuple)) else [r] * n
    def toward(a, b, q):
        l = ((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2) ** .5; t = min(q, l / 2) / l
        return a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t
    for i, p in enumerate(pts):
        if not rs[i] or (not closed and i in (0, n - 1)):
            d.append(f'{"L" if d else "M"}{p[0]:g} {p[1]:g}'); continue
        a, b = toward(p, pts[i - 1], rs[i]), toward(p, pts[(i + 1) % n], rs[i])
        # a cubic close to a circle's quarter
        k = .55
        c1 = (a[0] + (p[0] - a[0]) * k, a[1] + (p[1] - a[1]) * k); c2 = (b[0] + (p[0] - b[0]) * k, b[1] + (p[1] - b[1]) * k)
        d.append(f'{"L" if d else "M"}{a[0]:g} {a[1]:g}C{c1[0]:g} {c1[1]:g} {c2[0]:g} {c2[1]:g} {b[0]:g} {b[1]:g}')
    return "".join(d) + ("Z" if closed else "")


def strokes(ds, w): return f'<path d="{"".join(ds)}" fill="none" stroke="currentColor" stroke-width="{w}"/>'
def shapes(ds): return f'<path d="{"".join(ds)}" fill="currentColor" fill-rule="evenodd"/>'


def capitals():
    t, m, b = 57, 132, 207  # middles of the horizontal strokes
    def e(x, x2): return [path([(x2, t), (x, t), (x, b), (x2, b)], 62), path([(x, m), (x2, m)])]
    lines = [path([(216, t), (354, t), (354, b), (216, b)], 62, True), *e(516, 640), *e(1273, 1397),
             path([(643, t), (800, t)]), path([(720, t), (720, 226)]),
             path([(824, 38), (824, 226)]), path([(824, t), (946, t), (946, 150), (824, 150)], 46),
             path([(1435, 38), (1435, 226)]),
             path([(1634, t), (1488, t), (1488, b), (1616, b), (1616, 137), (1545, 137)], [0, 62, 62, 14, 0, 0]),
             path([(1667, 38), (1667, 226)]), path([(1771, 38), (1771, 226)]), path([(1667, 137), (1771, 137)]),
             path([(1808, t), (1960, t)]), path([(1880, t), (1880, 226)])]
    fills = [path([(30, 38), (74, 38), (122, 172), (170, 38), (214, 38), (144, 226), (100, 226)], 0, True),
             path([(348, 38), (394, 38), (437, 112), (478, 38), (522, 38), (456, 146), (456, 226), (417, 226), (417, 146)], 0, True),
             path([(884, 150), (930, 150), (970, 226), (924, 226)], 0, True),
             path([(1044, 38), (1088, 38), (1160, 226), (1116, 226), (1100, 184), (1033, 184), (1017, 226), (973, 226)], 0, True)
             + path([(1066, 92), (1088, 151), (1045, 151)], 0, True)]
    return strokes(lines, 38) + shapes(fills)


def subtitle():
    t, m, b, up, dn, r = 278.5, 307, 334.5, 248, 366, 20
    h = 9.5  # half a stroke
    out = []
    def glyph(c, x, x2):
        l, q = x + h, x2 - h
        ring = [(l, t), (q, t), (q, b), (l, b)]
        o = out.append
        if c == "o": o(path(ring, r, True))
        elif c == "p": o(path([(l, 268), (l, dn)])); o(path([(l, t), (q, t), (q, b), (l, b)], r))
        elif c == "d": o(path([(q, up), (q, 345)])); o(path([(q, t), (l, t), (l, b), (q, b)], r))
        elif c == "l": o(path([(l, up), (l, 345)]))
        elif c == "i": o(path([(l, 270), (l, 345)])); o(path([(l, up), (l, 262)]))
        elif c == "y": o(path([(l, 268), (l, b), (q, b)], r)); o(path([(q, 268), (q, dn - h), (x + 6, dn - h)], 16))
        elif c == "u": o(path([(l, 268), (l, b), (q, b)], r)); o(path([(q, 268), (q, 345)]))
        elif c in "nh": o(path([(l, 268 if c == "n" else up), (l, 345)])); o(path([(l, t), (q, t), (q, 345)], r))
        elif c == "m":
            o(path([(l, 268), (l, 345)])); o(path([(l, t), (q, t), (q, 345)], r)); o(path([((l + q) / 2, t), ((l + q) / 2, 345)]))
        elif c == "c": o(path([(x2, t), (l, t), (l, b), (x2, b)], r))
        elif c == "e": o(path([(x2, t), (l, t), (l, b), (x2, b)], r)); o(path([(l, m), (x2 - 2, m)]))
        elif c == "s": o(path([(x2 - 2, t), (l, t), (l, m), (q, m), (q, b), (x, b)], 12))
        elif c == "z": o(path([(x, t), (x2 - 8, t), (x + 10, b), (x2, b)], [0, 3, 3, 0]))
        elif c == "r": o(path([(l, 268), (l, 345)])); o(path([(l, t), (q, t), (q, 296)], 14))
        elif c == "t": o(path([(l + 9, up), (l + 9, b), (x2, b)], 12)); o(path([(x, t), (x2, t)]))
    at = {"polyphonic": ((110, 178), (184, 249), (255, 276), (283, 347), (355, 420), (426, 486), (493, 558), (566, 626), (635, 656), (664, 715)),
          "synthesizer": ((783, 842), (850, 913), (921, 983), (987, 1031), (1039, 1102), (1110, 1164), (1171, 1229), (1237, 1258), (1264, 1321), (1328, 1382), (1389, 1435)),
          "module": ((1510, 1605), (1613, 1679), (1686, 1749), (1758, 1819), (1827, 1848), (1856, 1907))}
    for word, cells in at.items():
        for c, (x, x2) in zip(word, cells, strict=True): glyph(c, x, x2)
    return strokes(out, 2 * h)


def name(x, y, w, colour):
    """Left edge, top of the capitals, width of the capitals."""
    k = w / 1930
    return f'<g transform="translate({x} {y}) scale({k:.6f}) translate(-30 -38)" color="{colour}">{capitals()}{subtitle()}</g>'


def logo(x, y, w, colour):
    k = w / 1030
    rect = lambda a, b, c, d, r=0: path([(a, b), (c, b), (c, d), (a, d)], r, True)
    O = rect(150, 70, 545, 540, 84) + path([(290, 178), (328, 178), (328, 330), (338, 345), (338, 435), (290, 435)], 0, True) + \
        path([(404, 178), (366, 178), (366, 330), (356, 345), (356, 435), (404, 435)], 0, True)
    E = path([(556, 72), (856, 72), (856, 186), (692, 186), (692, 250), (856, 250), (856, 366), (692, 366), (692, 430), (856, 430),
              (856, 540), (556, 540)], [0, 0, 0, 9, 9, 0, 0, 9, 9, 0, 0, 0], True)
    I = path([(866, 72), (1006, 72), (1006, 540), (866, 540)], [0, 48, 48, 0], True)
    # the slots of the E run up to the I, which closes them
    tabs = [path([(a, c), (b, c), (b, d), (a, d)], q, True) for a, b, c, d, q in
            ((57, 140, 205, 301, [22, 0, 0, 0]), (57, 140, 309, 405, [0, 0, 0, 22]), (1016, 1087, 205, 301, [0, 22, 0, 0]), (1016, 1087, 309, 405, [0, 0, 22, 0]))]
    frame = [path([(86, 205), (86, 52), (1068, 52), (1068, 205)]), path([(86, 405), (86, 560), (1068, 560), (1068, 405)])]
    return f'<g transform="translate({x} {y}) scale({k:.6f}) translate(-57 -43)" color="{colour}">{shapes([O, E, I, *tabs])}{strokes(frame, 18)}</g>'
