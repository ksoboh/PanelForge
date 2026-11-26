"""Builds the three PanelForge logo concepts (black, 256 grid) + rough lockups.

    py -3 make_concepts.py

Concept lockups use live <text> (Bahnschrift) for exploration only; the final wordmark gets outlined.
"""
import math, os

HERE = os.path.dirname(os.path.abspath(__file__))
S2 = math.sqrt(2)

def poly(pts):
    return "M" + " L".join(f"{x:.2f} {y:.2f}" for x, y in pts) + "Z"

def chamfer_rect(x0, y0, x1, y1, tl=0, tr=0, br=0, bl=0):
    """Rectangle with 45-degree corner cuts (leg lengths per corner), clockwise."""
    pts = []
    pts += [(x0, y0 + tl), (x0 + tl, y0)] if tl else [(x0, y0)]
    pts += [(x1 - tr, y0), (x1, y0 + tr)] if tr else [(x1, y0)]
    pts += [(x1, y1 - br), (x1 - br, y1)] if br else [(x1, y1)]
    pts += [(x0 + bl, y1), (x0, y1 - bl)] if bl else [(x0, y1)]
    return poly(pts)

def inset_leg(c, t):
    """Chamfer leg of a 45-degree chamfered rect after insetting all sides by t (parallel offset)."""
    return max(0.0, c - t * (2 - S2)) if c else 0

def svg(body, w=256, h=256):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">'
            f'{body}</svg>\n')

def path(d, fill="#000"):
    return f'<path fill="{fill}" fill-rule="evenodd" d="{d}"/>'

marks = {}

def rect_pts(x0, y0, x1, y1, tl=0, tr=0, br=0, bl=0):
    pts = []
    pts += [(x0, y0 + tl), (x0 + tl, y0)] if tl else [(x0, y0)]
    pts += [(x1 - tr, y0), (x1, y0 + tr)] if tr else [(x1, y0)]
    pts += [(x1, y1 - br), (x1 - br, y1)] if br else [(x1, y1)]
    pts += [(x0 + bl, y1), (x0, y1 - bl)] if bl else [(x0, y1)]
    return pts

def fit(polys, box=(16, 240), deg=0):
    """Rotate polygons by deg (clockwise) and scale/centre them into the square box."""
    a = math.radians(deg)
    rot = [[(x * math.cos(a) - y * math.sin(a), x * math.sin(a) + y * math.cos(a)) for x, y in p] for p in polys]
    xs = [x for p in rot for x, _ in p]; ys = [y for p in rot for _, y in p]
    s = (box[1] - box[0]) / max(max(xs) - min(xs), max(ys) - min(ys))
    cx, cy = (max(xs) + min(xs)) / 2, (max(ys) + min(ys)) / 2
    return [[(128 + (x - cx) * s, 128 + (y - cy) * s) for x, y in p] for p in rot]

def inset(pts, d):
    """Offset a convex clockwise polygon inward; d = one inset per edge (edge i = pts[i] -> pts[i+1])."""
    n, lines = len(pts), []
    for i in range(n):
        (x1, y1), (x2, y2) = pts[i], pts[(i + 1) % n]
        L = math.hypot(x2 - x1, y2 - y1); nx, ny = -(y2 - y1) / L, (x2 - x1) / L   # inward for clockwise (y down)
        lines.append(((x1 + nx * d[i], y1 + ny * d[i]), (x2 - x1, y2 - y1)))
    out = []
    for i in range(n):
        (p, r), (q, s) = lines[i - 1], lines[i]
        t = ((q[0] - p[0]) * s[1] - (q[1] - p[1]) * s[0]) / (r[0] * s[1] - r[1] * s[0])
        out.append((p[0] + t * r[0], p[1] + t * r[1]))
    return out

# A "Strike": a forge hammer whose head is a small smart screen (frame + display), held at 45 degrees.
head = rect_pts(0, 0, 200, 120, tl=28, br=28)
hole = inset(head, [38] * len(head))
handle = rect_pts(76, 120, 124, 320, bl=16)
a_head, a_hole, a_handle = fit([head, hole, handle], deg=45)
marks["a"] = path(poly(a_head) + poly(a_hole)) + path(poly(a_handle))

# B "Mount": a P that is a smart screen on its bracket: the bowl is the display (counter = screen),
# the stem is the mount, cut off at 45 degrees like a forged blade.
W = 36
bx0, by0, bx1, by1, bc = 52, 16, 204, 152, 44
# one outline (no seam where stem meets bowl) + the screen counter as an evenodd hole
outline = poly([(bx0, by0), (bx1 - bc, by0), (bx1, by0 + bc), (bx1, by1), (bx0 + W, by1), (bx0 + W, 240 - W), (bx0, 240)])
counter = chamfer_rect(bx0 + W, by0 + W, bx1 - W, by1 - W, tr=inset_leg(bc, W))
marks["b"] = path(outline + counter)

# C "Forged Gem": PanelForge's six-sided turning gem, frozen; its front facet is a 2:3 screen.
F0, F1, Y0g, Y1g, g = 94, 162, 77, 179, 5                     # front facet 68x102 (2:3)
L, R = F0 - 36, F1 + 36
TOP, BOT = Y0g - 34 * math.sqrt(3), Y1g + 34 * math.sqrt(3)       # inner cap edges at exactly 60 degrees
facets = [  # each clockwise, with per-edge inset (g on shared edges, 0 on the silhouette)
    ([(F0, Y0g), (F1, Y0g), (F1, Y1g), (F0, Y1g)], [g, g, g, g]),                 # front = screen
    ([(128, TOP), (F1, Y0g), (F0, Y0g)], [g, g, g]),                                # top front
    ([(F0, Y1g), (F1, Y1g), (128, BOT)], [g, g, g]),                                # bottom front
    ([(L, Y0g), (F0, Y0g), (F0, Y1g), (L, Y1g)], [g, g, g, 0]),                    # left side
    ([(F1, Y0g), (R, Y0g), (R, Y1g), (F1, Y1g)], [g, 0, g, g]),                    # right side
    ([(128, TOP), (F0, Y0g), (L, Y0g)], [g, g, 0]),                                 # top left
    ([(128, TOP), (R, Y0g), (F1, Y0g)], [0, g, g]),                                 # top right
    ([(L, Y1g), (F0, Y1g), (128, BOT)], [g, g, 0]),                                 # bottom left
    ([(F1, Y1g), (R, Y1g), (128, BOT)], [g, 0, g]),                                 # bottom right
]
marks["c"] = path("".join(poly(inset(p, d)) for p, d in facets))

names = {"a": "Strike", "b": "Mount", "c": "Forged Gem"}
ink = {"a": (16, 240), "b": (52, 204), "c": (58, 198)}   # symbol ink left/right (svg_audit margins)
for k, body in marks.items():
    open(os.path.join(HERE, f"{k}-symbol.svg"), "w").write(svg(body))
    x0, x1 = ink[k]
    # exploration only: live text; cap height ~0.7 em, so baseline = 128 + 0.35 * size centres the caps
    word = (f'<text x="{x1 + 48}" y="{128 + 0.35 * 120:.0f}" font-family="Bahnschrift" font-weight="600" '
            f'font-size="120" fill="#000">PanelForge</text>')
    w = x1 + 48 + 628 - x0
    open(os.path.join(HERE, f"{k}-lockup.svg"), "w").write(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} 256" width="{w}" height="256">'
        f'<g transform="translate({-x0} 0)">{body}{word}</g></svg>\n')
print("ok")
