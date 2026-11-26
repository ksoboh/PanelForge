"""Builds every PanelForge logo file from code (the gem, the constructed wordmark, lockups, mono versions).

    py -3 make_brand.py          # SVG masters into svg/
    py -3 make_brand.py --all    # + PNGs, panelforge.ico and the web/favicon set (needs the logo-design skill's
                                 #   render_png.py / export_variants.py and Chrome; Pillow for the .ico)

Change a colour or a measurement here and re-run; never hand-edit the outputs.
"""
import math, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
SVG = os.path.join(HERE, "svg")
SKILL = os.path.expanduser("~/.claude/skills/logo-design/scripts")
R3 = math.sqrt(3)

# ---- palette (neon green on forge black; one hue, six facet tones lit from above) ----
NEON = "#3DFF7A"                  # primary accent = the dash-green theme's neon; the screen facet
TONES = {"top_front": "#B8FFD0", "top_side": "#7DFFA6", "front": NEON,
         "side": "#1FCC5A", "bottom_front": "#14A046", "bottom_side": "#0B7332"}
FORGE_BLACK = "#0E0E12"           # dark backgrounds, wordmark on light
ASH = "#F2EEE9"                   # wordmark on dark

# ---- geometry helpers (y down) ----
def fmt(v):
    return f"{v:.2f}".rstrip("0").rstrip(".")

def poly(pts):
    return "M" + " L".join(f"{fmt(x)} {fmt(y)}" for x, y in pts) + "Z"

def rect_pts(x0, y0, x1, y1, tl=0, tr=0, br=0, bl=0):
    """Rectangle with 45-degree corner cuts, clockwise. Edge order: [tl] top [tr] right [br] bottom [bl] left."""
    pts = []
    pts += [(x0, y0 + tl), (x0 + tl, y0)] if tl else [(x0, y0)]
    pts += [(x1 - tr, y0), (x1, y0 + tr)] if tr else [(x1, y0)]
    pts += [(x1, y1 - br), (x1 - br, y1)] if br else [(x1, y1)]
    pts += [(x0 + bl, y1), (x0, y1 - bl)] if bl else [(x0, y1)]
    return pts

def inset(pts, d):
    """Offset a convex clockwise polygon inward; d[i] = inset of edge pts[i] -> pts[i+1]. out[i] matches pts[i]."""
    n, lines = len(pts), []
    for i in range(n):
        (x1, y1), (x2, y2) = pts[i], pts[(i + 1) % n]
        L = math.hypot(x2 - x1, y2 - y1); nx, ny = -(y2 - y1) / L, (x2 - x1) / L
        lines.append(((x1 + nx * d[i], y1 + ny * d[i]), (x2 - x1, y2 - y1)))
    out = []
    for i in range(n):
        (p, r), (q, s) = lines[i - 1], lines[i]
        t = ((q[0] - p[0]) * s[1] - (q[1] - p[1]) * s[0]) / (r[0] * s[1] - r[1] * s[0])
        out.append((p[0] + t * r[0], p[1] + t * r[1]))
    return out

def bbox(polys):
    xs = [x for p in polys for x, _ in p]; ys = [y for p in polys for _, y in p]
    return min(xs), min(ys), max(xs), max(ys)

def move(polys, dx, dy, s=1.0):
    return [[(x * s + dx, y * s + dy) for x, y in p] for p in polys]

# ---- the gem: six-sided crystal, front facet = 2:3 screen, inner cap edges at exactly 60 degrees ----
def gem(g=5.0, hw=34, side=36, cy=128, cx=128, screen_h=102):
    """Returns [(tone, polygon)]. g = half of the gap between facets (0 = no gaps, for small sizes)."""
    F0, F1, Y0, Y1 = cx - hw, cx + hw, cy - screen_h / 2, cy + screen_h / 2
    L, R, TOP, BOT = F0 - side, F1 + side, Y0 - hw * R3, Y1 + hw * R3
    f = [("front", [(F0, Y0), (F1, Y0), (F1, Y1), (F0, Y1)], [g] * 4),
         ("top_front", [(cx, TOP), (F1, Y0), (F0, Y0)], [g] * 3),
         ("bottom_front", [(F0, Y1), (F1, Y1), (cx, BOT)], [g] * 3),
         ("side", [(L, Y0), (F0, Y0), (F0, Y1), (L, Y1)], [g, g, g, 0]),
         ("side", [(F1, Y0), (R, Y0), (R, Y1), (F1, Y1)], [g, 0, g, g]),
         ("top_side", [(cx, TOP), (F0, Y0), (L, Y0)], [g, g, 0]),
         ("top_side", [(cx, TOP), (R, Y0), (F1, Y0)], [0, g, g]),
         ("bottom_side", [(L, Y1), (F0, Y1), (cx, BOT)], [g, g, 0]),
         ("bottom_side", [(F1, Y1), (R, Y1), (cx, BOT)], [g, 0, g])]
    return [(t, inset(p, d) if g else p) for t, p, d in f]

# pixel grids for the small cuts: (canvas, front half-width, side width, front height, cap height, top y)
# every edge on whole pixels; front facet is 2:3; 32 and 48 px reuse the 16 grid at 2x / 3x
SMALL = {16: (16, 2, 3, 6, 4, 1), 20: (20, 3, 3, 9, 4, 1), 24: (24, 4, 4, 12, 5, 1)}

def gem_small(n=16):
    """Small-size cut (no gaps, tones only), first entry = silhouette underlay that hides facet seams."""
    size, hw, side, fh, cap, TOP = SMALL[n]
    cx = size / 2
    F0, F1, Y0 = cx - hw, cx + hw, TOP + cap
    Y1, L, R = Y0 + fh, F0 - side, F1 + side
    BOT = Y1 + cap
    return [("side", [(cx, TOP), (R, Y0), (R, Y1), (cx, BOT), (L, Y1), (L, Y0)]),
            ("front", [(F0, Y0), (F1, Y0), (F1, Y1), (F0, Y1)]),
            ("top_front", [(cx, TOP), (F1, Y0), (F0, Y0)]),
            ("bottom_front", [(F0, Y1), (F1, Y1), (cx, BOT)]),
            ("side", [(L, Y0), (F0, Y0), (F0, Y1), (L, Y1)]),
            ("side", [(F1, Y0), (R, Y0), (R, Y1), (F1, Y1)]),
            ("top_side", [(cx, TOP), (F0, Y0), (L, Y0)]),
            ("top_side", [(cx, TOP), (R, Y0), (F1, Y0)]),
            ("bottom_side", [(L, Y1), (F0, Y1), (cx, BOT)]),
            ("bottom_side", [(F1, Y1), (R, Y1), (cx, BOT)])]

def gem_paths(facets, mono=None):
    if mono:   # one colour: every facet in one evenodd-free path (facets never overlap)
        return f'<path fill="{mono}" d="{"".join(poly(p) for _, p in facets)}"/>'
    by = {}
    for t, p in facets:
        by.setdefault(t, []).append(poly(p))
    return "".join(f'<path fill="{TONES[t]}" d="{"".join(ds)}"/>' for t, ds in by.items())

# ---- the wordmark: constructed letters, cap height 100, x-height 74, 45-degree cuts echo the gem ----
S, SH, C = 16, 14, 14            # vertical stroke, horizontal stroke (thinner: horizontals look heavier), corner cut
CH = (S + SH) / 2                # inset of a 45-degree cut edge
XT, B = 26, 100                  # x-height top, baseline

def ins(tl, tr, br, bl, top=SH, right=S, bottom=SH, left=S):
    d = ([CH] if tl else []) + [top] + ([CH] if tr else []) + [right] + ([CH] if br else []) + [bottom] \
        + ([CH] if bl else []) + [left]
    return d

def counter(x0, y0, x1, y1, tl=0, tr=0, br=0, bl=0, **k):
    return inset(rect_pts(x0, y0, x1, y1, tl, tr, br, bl), ins(tl, tr, br, bl, **k))

def g_P():
    w = 60
    return w, [[(0, 0), (w - C, 0), (w, C), (w, 58 - C), (w - C, 58), (S, 58), (S, B), (0, B)],
               counter(0, 0, w, 58, tr=C, br=C)]

def g_a():
    """Two-storey a: arm with the n's cut corner, right stem, lower bowl with cut left corners."""
    w, bowl, arm_x = 52, 54, 4
    c = inset(rect_pts(0, XT, w, B, tr=C), [SH, CH, S, 0, S])
    out = [(arm_x, XT), (w - C, XT), (w, XT + C), (w, B), (C, B), (0, B - C), (0, bowl + C), (C, bowl),
           (w - S, bowl), c[2], c[1], (arm_x, XT + SH)]
    return w, [out, counter(0, bowl, w, B, tl=C, bl=C)]

def g_n(w=54):
    o = rect_pts(0, XT, w, B, tr=C)
    c = inset(o, [SH, CH, S, 0, S])
    return w, [o[:4] + [c[3], c[2], c[1], c[0], c[4]] + o[4:]]

def g_e():
    w, bar0, bar1, et = 54, 56, 70, 50
    up = inset(rect_pts(0, XT, w, bar1, tl=C, tr=C), [CH, SH, CH, S, SH, S])
    lo = inset(rect_pts(0, bar0, w, B, bl=C), [SH, 0, SH, CH, S])
    out = [(0, XT + C), (C, XT), (w - C, XT), (w, XT + C), (w, bar1), lo[0], lo[4], lo[3],
           (et, B - SH), (et, B), (C, B), (0, B - C)]
    return w, [out, up]

def g_o():
    w = 56
    return w, [rect_pts(0, XT, w, B, C, C, C, C), counter(0, XT, w, B, C, C, C, C)]

def g_l():
    return S, [rect_pts(0, -4, S, B)]

def g_F():
    w = 48
    return w, [[(0, 0), (w, 0), (w, SH), (S, SH), (S, 44), (42, 44), (42, 58), (S, 58), (S, B), (0, B)]]

def g_r():
    w, stub = 44, 52
    o = rect_pts(0, XT, w, B, tr=C)
    c = inset(o, [SH, CH, S, 0, S])
    return w, [o[:3] + [(w, stub), (w - S, stub), c[2], c[1], c[0], (S, B), (0, B)]]

def g_g():
    w, D, tail = 54, 130, 6
    hook = inset(rect_pts(0, 60, w, D, br=C), [0, S, CH, SH, 0])
    out = [(0, XT + C), (C, XT), (w, XT), (w, D - C), (w - C, D), (tail, D), (tail, D - SH),
           hook[3], hook[2], (w - S, B), (C, B), (0, B - C)]
    return w, [out, counter(0, XT, w, B, tl=C, bl=C)]

#            glyph   left/right side bearing (straight 8, cut 6, open 2-4)
WORD = [(g_P, 8, 6), (g_a, 6, 8), (g_n, 8, 8), (g_e, 6, 4), (g_l, 8, 8),
        (g_F, 8, 2), (g_o, 6, 6), (g_r, 8, 2), (g_g, 6, 8), (g_e, 6, 4)]
KERN = {(0, 1): -6, (5, 6): -6, (7, 8): -2}   # P-a, F-o, r-g: arms overhang the next letter

def wordmark():
    polys, x = [], 0
    for i, (fn, lsb, rsb) in enumerate(WORD):
        w, ps = fn()
        x += lsb
        polys += move(ps, x, 0)
        x += w + rsb + KERN.get((i, i + 1), 0)
    x0, _, _, _ = bbox(polys)
    return move(polys, -x0, 0)   # ink starts at x = 0; cap top y = 0, baseline y = 100

# ---- files ----
def write(name, w, h, body, title="PanelForge logo"):
    os.makedirs(SVG, exist_ok=True)
    with open(os.path.join(SVG, name), "w", encoding="utf-8") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {fmt(w)} {fmt(h)}" '
                f'width="{fmt(w)}" height="{fmt(h)}"><title>{title}</title>{body}</svg>\n')

def lockup(name, gap_g, text_fill, mono=None):
    """Gem + wordmark: cap height = 42% of the gem's ink height, caps centred on the gem, gap = 0.55 cap."""
    gx0, gy0, gx1, gy1 = bbox([p for _, p in gem(g=5)])   # same layout for every gap width
    fac = gem(g=gap_g)
    gh = gy1 - gy0
    cap = 0.42 * gh
    s = cap / 100
    wx = gx1 - gx0 + 0.55 * cap
    wy = gh / 2 - cap / 2                       # cap top so the caps' centre sits on the gem's centre
    word = move(wordmark(), wx, wy, s)
    _, _, wx1, wy1 = bbox(word)
    fac = [(t, [(x - gx0, y - gy0) for x, y in p]) for t, p in fac]
    body = gem_paths(fac, mono) + f'<path fill="{mono or text_fill}" fill-rule="evenodd" ' \
                                  f'd="{"".join(poly(p) for p in word)}"/>'
    write(name, wx1, max(gh, wy1), body)
    return wx1, max(gh, wy1)

def build_svgs():
    full = gem(g=5)
    write("panelforge-mark.svg", 256, 256, gem_paths(full))
    write("panelforge-mark-small.svg", 16, 16, gem_paths(gem_small(16)), "PanelForge logo (16, 32, 48 px)")
    for n in (20, 24):
        write(f"panelforge-mark-small-{n}.svg", n, n, gem_paths(gem_small(n)), f"PanelForge logo ({n} px)")
    write("panelforge-mark-black.svg", 256, 256, gem_paths(full, "#000000"))
    write("panelforge-mark-white.svg", 256, 256, gem_paths(gem(g=6), "#FFFFFF"))   # wider gaps: light-on-dark
    write("panelforge-mark-green.svg", 256, 256, gem_paths(full, NEON))
    word = wordmark()
    _, _, ww, wh = bbox(word)
    write("panelforge-wordmark-on-light.svg", ww, wh,
          f'<path fill="{FORGE_BLACK}" fill-rule="evenodd" d="{"".join(poly(p) for p in word)}"/>')
    sizes = {"on-light": lockup("panelforge-lockup-on-light.svg", 5, FORGE_BLACK),
             "on-dark": lockup("panelforge-lockup-on-dark.svg", 6, ASH)}
    lockup("panelforge-lockup-black.svg", 5, None, mono="#000000")
    lockup("panelforge-lockup-white.svg", 6, None, mono="#FFFFFF")
    return sizes

def run(*a):
    subprocess.run([sys.executable, *a], check=True, cwd=HERE)

def build_rasters(sizes):
    from PIL import Image
    png, web = os.path.join(HERE, "png"), os.path.join(HERE, "web")
    os.makedirs(png, exist_ok=True); os.makedirs(web, exist_ok=True)
    rp = os.path.join(SKILL, "render_png.py")
    small, big = [16, 20, 24, 32, 48], [64, 128, 256, 512, 1024]
    for n in small:
        src = f"svg/panelforge-mark-small-{n}.svg" if n in (20, 24) else "svg/panelforge-mark-small.svg"
        run(rp, src, "--size", str(n), "-o", f"png/panelforge-mark-{n}.png")
    for n in big:
        run(rp, "svg/panelforge-mark.svg", "--size", str(n), "-o", f"png/panelforge-mark-{n}.png")
    for k, (w, h) in sizes.items():
        run(rp, f"svg/panelforge-lockup-{k}.svg", "--width", "1200", "--height", str(round(1200 * h / w)),
            "-o", f"png/panelforge-lockup-{k}-1200.png")
    ico = [16, 20, 24, 32, 48, 64, 128, 256]
    imgs = [Image.open(os.path.join(png, f"panelforge-mark-{n}.png")).convert("RGBA") for n in ico]
    imgs[-1].save(os.path.join(HERE, "panelforge.ico"), sizes=[(n, n) for n in ico], append_images=imgs[:-1])
    run(os.path.join(SKILL, "export_variants.py"), "svg/panelforge-mark.svg", "--out-dir", "web",
        "--name", "panelforge", "--title", "PanelForge", "--only", "favicon", "app-icon",
        "--favicon-source", "svg/panelforge-mark-small.svg", "--icon-bg", FORGE_BLACK, "--icon-fg", "keep",
        "--web-icons")

if __name__ == "__main__":
    sizes = build_svgs()
    if "--all" in sys.argv:
        build_rasters(sizes)
    print("ok", sizes)
