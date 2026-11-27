"""Draws docs/screenshots/supported-screens.svg: every supported screen family at true relative
scale (from its diagonal and resolution), shown landscape, with a tiny PanelForge-style theme on
each display. Original drawing (no vendor art). System font stack only, so GitHub renders it.
Usage: py -3 scripts/make-screens-image.py   (stdlib only)
Keep the list in step with the README's "Supported screens" table."""
import math
import pathlib

S = 44  # px per inch of display
WIDTH, MARGIN, GAP_Y = 1280, 48, 44
NEON, RED, ASH, GREY, DIM, BODY, EDGE, INK = "#3DFF7A", "#FF4D4D", "#F2EEE9", "#9A9AA5", "#6A6A75", "#1C1C23", "#45454F", "#0E0E12"
FONT = "Segoe UI, -apple-system, BlinkMacSystemFont, Helvetica, Arial, sans-serif"

# (diagonal inches, portrait resolution, round?, model line(s), tested?)
ROWS = [
    [(12.3, (720, 1920), False, ["Turing 12.3\""], False),
     (8.0, (800, 1280), False, ["Turing 8.0\""], False),
     (5.2, (720, 1280), False, ["Turing 5.2\""], False)],
    [(9.2, (462, 1920), False, ["Turing 9.2\""], False),
     (8.8, (480, 1920), False, ["Turing 8.8\" (rev C, USB v1.x)"], False),
     (5.0, (480, 800), False, ["Turing 5\" (rev C), UsbPCMonitor 5\""], False)],
    [(4.6, (320, 960), False, ["Turing 4.6\""], False),
     (3.5, (320, 480), False, ["Turing 3.5\" rev A"], True),
     (2.8, (480, 480), True, ["Turing 2.8\" round"], False),
     (2.1, (480, 480), True, ["Turing 2.1\" round"], False),
     (0.96, (80, 160), False, ["WeAct FS 0.96\""], False)],
]
ALSO_35 = ["Same size, untested:", "XuanFang rev B, Kipye rev D,", "WeAct FS 3.5\""]


def size_px(diag, res, rnd):
    if rnd:
        return diag * S, diag * S
    a, b = max(res), min(res)
    h = math.hypot(a, b)
    return diag * a / h * S, diag * b / h * S


def txt(x, y, s, size, fill, weight=400, anchor="middle", extra=""):
    s = s.replace("&", "&amp;").replace("<", "&lt;")
    return f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" font-weight="{weight}" fill="{fill}" text-anchor="{anchor}"{extra}>{s}</text>'


def ring(cx, cy, r, sw, frac, color):
    c = 2 * math.pi * r
    return (f'<circle cx="{cx:.1f}" cy="{cy:.1f}" r="{r:.1f}" fill="none" stroke="#24262C" stroke-width="{sw:.1f}"/>'
            f'<circle cx="{cx:.1f}" cy="{cy:.1f}" r="{r:.1f}" fill="none" stroke="{color}" stroke-width="{sw:.1f}" '
            f'stroke-dasharray="{c * frac:.1f} {c:.1f}" transform="rotate(-90 {cx:.1f} {cy:.1f})"/>')


def bar(x, y, w, h, frac, color):
    return (f'<rect x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" rx="{h / 2:.1f}" fill="#24262C"/>'
            f'<rect x="{x:.1f}" y="{y:.1f}" width="{w * frac:.1f}" height="{h:.1f}" rx="{h / 2:.1f}" fill="{color}"/>')


def mini_theme(x, y, w, h, rnd, seed):
    """A tiny stand-in theme: ring gauges, bars and 'text' lines, tiled along long displays."""
    out = [f'<rect x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" fill="#08090B"/>' if not rnd else
           f'<circle cx="{x + w / 2:.1f}" cy="{y + h / 2:.1f}" r="{w / 2:.1f}" fill="#08090B"/>']
    if rnd:
        cx, cy, r = x + w / 2, y + h / 2, w / 2
        out.append(ring(cx, cy, r * 0.78, r * 0.12, 0.68, NEON))
        out.append(f'<rect x="{cx - r * 0.32:.1f}" y="{cy - r * 0.16:.1f}" width="{r * 0.64:.1f}" height="{r * 0.2:.1f}" rx="{r * 0.04:.1f}" fill="{ASH}"/>')
        out.append(f'<rect x="{cx - r * 0.2:.1f}" y="{cy + r * 0.16:.1f}" width="{r * 0.4:.1f}" height="{r * 0.08:.1f}" rx="{r * 0.04:.1f}" fill="{NEON}"/>')
        return out
    if h < 30:  # the 0.96": one value and one bar
        out.append(f'<rect x="{x + w * 0.1:.1f}" y="{y + h * 0.2:.1f}" width="{w * 0.4:.1f}" height="{h * 0.25:.1f}" fill="{ASH}"/>')
        out.append(bar(x + w * 0.1, y + h * 0.62, w * 0.8, h * 0.18, 0.6, NEON))
        return out
    n = max(1, round(w / h / 1.6))
    pw = w / n
    for i in range(n):
        px = x + i * pw
        color = (NEON, RED)[(i + seed) % 2]
        r = min(pw * 0.2, h * 0.3)
        cx, cy = px + pw * 0.08 + r, y + h / 2
        out.append(ring(cx, cy, r, r * 0.22, (0.55, 0.72, 0.4, 0.83)[(i + seed) % 4], color))
        out.append(f'<rect x="{cx - r * 0.45:.1f}" y="{cy - r * 0.14:.1f}" width="{r * 0.9:.1f}" height="{r * 0.28:.1f}" rx="{r * 0.05:.1f}" fill="{ASH}"/>')
        bx = cx + r * 1.45
        bw = px + pw - bx - pw * 0.08
        bh = h * 0.07
        for j, f in enumerate((0.78, 0.52, 0.34)):
            by = y + h * (0.26 + j * 0.2)
            out.append(f'<rect x="{bx:.1f}" y="{by - bh * 1.6:.1f}" width="{bw * 0.35:.1f}" height="{bh * 0.7:.1f}" rx="{bh * 0.2:.1f}" fill="{DIM}"/>')
            out.append(bar(bx, by, bw, bh, f, color if j == 0 else NEON))
    return out


def bezel(w, h):
    return min(10, max(3, 0.06 * min(w, h)))


def device(x, y, w, h, rnd, seed, tested):
    pad = bezel(w, h)
    edge = NEON if tested else EDGE
    if rnd:
        cx, cy = x + w / 2, y + h / 2
        out = [f'<circle cx="{cx:.1f}" cy="{cy:.1f}" r="{w / 2 + pad:.1f}" fill="{BODY}" stroke="{edge}" stroke-width="1.5"/>']
    else:
        out = [f'<rect x="{x - pad:.1f}" y="{y - pad:.1f}" width="{w + 2 * pad:.1f}" height="{h + 2 * pad:.1f}" '
               f'rx="{pad * 1.3:.1f}" fill="{BODY}" stroke="{edge}" stroke-width="1.5"/>']
    return out + mini_theme(x, y, w, h, rnd, seed)


def pill(cx, y, tested):
    label, size = ("TESTED ON HARDWARE", 10) if tested else ("untested · help wanted", 10.5)
    w = len(label) * (6.6 if tested else 5.6) + 18
    if tested:
        return [f'<rect x="{cx - w / 2:.1f}" y="{y:.1f}" width="{w:.1f}" height="19" rx="9.5" fill="{NEON}"/>',
                txt(cx, y + 13.2, label, size, INK, 700, extra=' letter-spacing="0.6"')]
    return [f'<rect x="{cx - w / 2:.1f}" y="{y:.1f}" width="{w:.1f}" height="19" rx="9.5" fill="none" stroke="{EDGE}"/>',
            txt(cx, y + 13.2, label, size, GREY)]


def main():
    body, y = [], 136
    seed = 0
    for row in ROWS:
        sizes = [size_px(d, r, rd) for d, r, rd, _, _ in row]
        # a cell is the device's outer body, or its label block when that is wider
        cells = [max(w + 2 * bezel(w, h), 210 if t else 170) for (w, h), (_, _, _, _, t) in zip(sizes, row)]
        gap = (WIDTH - 2 * MARGIN - sum(cells)) / (len(row) - 1)
        assert gap >= 24, f"row too wide by {24 - gap:.0f} px: lower S"
        base = y + max(h + 2 * bezel(w, h) for w, h in sizes)  # shared bottom of every device body in this row
        x = MARGIN
        extra = 0
        for (w, h), cell, (diag, res, rnd, model, tested) in zip(sizes, cells, row):
            cx = x + cell / 2
            pad = bezel(w, h)
            body += device(cx - w / 2, base - pad - h, w, h, rnd, seed, tested)
            seed += 1
            ty = base + 26  # one label baseline per row
            size = ("8.0\"" if diag == 8 else f"{diag:g}\"") + (" round" if rnd else "")  # vendors say 8.0"
            body.append(f'<text x="{cx:.1f}" y="{ty:.1f}" font-size="15" text-anchor="middle">'
                        f'<tspan font-weight="700" fill="{ASH}">{size}</tspan>'
                        f'<tspan fill="{GREY}" font-size="12.5">  {res[0]} × {res[1]}</tspan></text>')
            for i, line in enumerate(model):
                body.append(txt(cx, ty + 19 + i * 15, line, 12, "#C4C4CC"))
            body += pill(cx, ty + 29 + 15 * (len(model) - 1), tested)
            if tested:
                for i, line in enumerate(ALSO_35):
                    body.append(txt(cx, ty + 66 + i * 14, line, 11, DIM))
                extra = 14 * len(ALSO_35) + 4
            x += cell + gap
        y = base + 26 + 29 + 19 + extra + GAP_Y
    height = y - GAP_Y + 40
    head = [
        f'<rect width="{WIDTH}" height="{height:.0f}" rx="18" fill="{INK}"/>',
        txt(MARGIN, 58, "Supported screens", 24, ASH, 700, "start"),
        txt(MARGIN, 84, f"Drawn to scale ({S} px = 1 inch of display), shown landscape. Every screen also works portrait.", 13, GREY, 400, "start"),
        # legend left-aligned under the subtitle: no guessing text widths on other platforms' fonts
        f'<circle cx="{MARGIN + 6:.1f}" cy="104" r="6" fill="{NEON}"/>',
        txt(MARGIN + 18, 108.5, "tested on hardware", 13, ASH, 400, "start"),
        f'<circle cx="{MARGIN + 196:.1f}" cy="104" r="5.5" fill="none" stroke="{GREY}" stroke-width="1.5"/>',
        txt(MARGIN + 208, 108.5, "untested, help wanted", 13, ASH, 400, "start"),
    ]
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height:.0f}" viewBox="0 0 {WIDTH} {height:.0f}" '
           f'font-family="{FONT}" role="img" aria-label="PanelForge supported screens drawn to scale">\n'
           + "\n".join(head + body) + "\n</svg>\n")
    out = pathlib.Path(__file__).resolve().parent.parent / "docs" / "screenshots" / "supported-screens.svg"
    out.write_text(svg, encoding="utf-8")
    print(f"wrote {out} ({WIDTH}x{height:.0f}, {len(svg) // 1024} KB)")


if __name__ == "__main__":
    main()
