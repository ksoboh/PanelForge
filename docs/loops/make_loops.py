"""Builds the three example moving backgrounds (original art) for the PanelForge example themes.

    py make_loops.py            (needs ffmpeg on PATH; Python stdlib only)

Every loop is seamless: whatever moves is a function of the frame number n that returns to
its start at n = N (sin(2*pi*n/N), positions that wrap by a whole period, rotation by a
symmetry angle). Frames are opaque and painted on the theme's own background colour.

  glow  -> themes/dash-green/anim/glow.png   APNG, 100x40, 24 frames: soft green pulse behind the clock
  snow  -> themes/moderno-nero/anim/snow/    60 numbered PNGs, 320x480: sparse slow snow, two layers
  gem   -> themes/hud-yellow/anim/gem.png    APNG, 40x34, 30 frames: low-poly gem turning 60 degrees (its symmetry)
"""
import math, os, subprocess, tempfile

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "themes")


def save(frames, w, h, out, apng):
    """frames: list of bytearray RGB (w*h*3). Writes an APNG file or a folder of 000.png, 001.png ..."""
    raw = tempfile.NamedTemporaryFile(delete=False, suffix=".rgb")
    for f in frames:
        assert len(f) == w * h * 3
        raw.write(f)
    raw.close()
    src = ["ffmpeg", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-r", "6", "-i", raw.name]
    if apng:
        os.makedirs(os.path.dirname(out), exist_ok=True)
        subprocess.run(src + ["-f", "apng", "-plays", "0", "-pix_fmt", "rgb24", out], check=True)
    else:
        os.makedirs(out, exist_ok=True)
        for old in os.listdir(out):
            if old.endswith(".png"):
                os.remove(os.path.join(out, old))
        subprocess.run(src + ["-start_number", "0", os.path.join(out, "%03d.png")], check=True)
    os.remove(raw.name)


def glow():
    W, H, N = 100, 40, 24
    bg, col = (4, 8, 6), (61, 255, 122)          # dash-green background and green
    frames = []
    for n in range(N):
        k = 0.30 + 0.22 * (0.5 - 0.5 * math.cos(2 * math.pi * n / N))   # 0.30 .. 0.52, smooth in and out
        f = bytearray()
        for y in range(H):
            for x in range(W):
                d = ((x - W / 2 + 0.5) / 46) ** 2 + ((y - H / 2 + 0.5) / 17) ** 2   # ellipse around the clock
                a = k * math.exp(-3.2 * d)
                f += bytes(round(bg[i] + a * (col[i] - bg[i])) for i in range(3))
        frames.append(f)
    save(frames, W, H, os.path.join(ROOT, "dash-green", "anim", "glow.png"), apng=True)


def snow():
    W, H, N = 320, 480, 60
    rnd = __import__("random").Random(7)       # fixed seed: same art every run
    # layer: (flakes per band, band height P, speed px/frame, size, brightness). speed * N must equal P so the loop closes.
    layers = [(6, 120, 2, 2, 150), (8, 60, 1, 1, 90)]   # sparse: about 15% of 16 px tiles change per frame
    flakes = []
    for count, P, v, size, lum in layers:
        for _ in range(count):
            flakes.append((rnd.uniform(0, W), rnd.uniform(0, P), P, v, size, lum, rnd.uniform(3, 7), rnd.uniform(0, 2 * math.pi)))
    frames = []
    for n in range(N):
        f = bytearray(W * H * 3)                 # black, like the theme
        for x0, y0, P, v, size, lum, sway, ph in flakes:
            x = x0 + sway * math.sin(2 * math.pi * n / N + ph)
            for band in range(0, H + P, P):      # the same flake repeats every P px down the screen
                y = (y0 + v * n) % P + band - P
                for dy in range(size):
                    for dx in range(size):
                        px, py = int(x) + dx, int(y) + dy
                        if 0 <= px < W and 0 <= py < H:
                            i = (py * W + px) * 3
                            f[i:i + 3] = bytes((lum, lum, min(255, lum + 12)))   # cool white
        frames.append(f)
    save(frames, W, H, os.path.join(ROOT, "moderno-nero", "anim", "snow"), apng=False)


def gem():
    W, H, N, SS = 40, 34, 30, 4                  # SS = supersampling for smooth edges
    bg, col = (5, 5, 4), (245, 224, 0)          # hud-yellow background and yellow
    # hexagonal bipyramid: girdle radius 1 at y=0, crown apex y=+0.55, pavilion apex y=-1.25 (y up)
    ring = [(math.cos(math.radians(60 * i)), 0.0, math.sin(math.radians(60 * i))) for i in range(6)]
    top, bot = (0.0, 0.55, 0.0), (0.0, -1.25, 0.0)
    faces = [(top, ring[i], ring[(i + 1) % 6]) for i in range(6)] + [(bot, ring[(i + 1) % 6], ring[i]) for i in range(6)]
    light = (-0.45, 0.6, 0.66)
    tilt = math.radians(18)                      # lean toward the viewer so the crown shows
    frames = []
    for n in range(N):
        a = math.radians(60) * n / N             # 60 degrees per loop = one symmetry step, so frame N == frame 0
        def tf(p):
            x, y, z = p
            x, z = x * math.cos(a) - z * math.sin(a), x * math.sin(a) + z * math.cos(a)
            y, z = y * math.cos(tilt) - z * math.sin(tilt), y * math.sin(tilt) + z * math.cos(tilt)
            return x, y, z
        big = [[bg] * (W * SS) for _ in range(H * SS)]
        scale, cx, cy = 14 * SS, W * SS / 2, 12.3 * SS     # gem spans y about 5.6..29 of 34
        polys = []
        for f3 in faces:
            p = [tf(v) for v in f3]
            u = [p[1][i] - p[0][i] for i in range(3)]; w = [p[2][i] - p[0][i] for i in range(3)]
            nrm = (u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0])
            ln = math.sqrt(sum(c * c for c in nrm)) or 1
            nrm = tuple(c / ln for c in nrm)
            if nrm[2] <= 0:                      # back face (camera looks down -z from +z)
                continue
            shade = 0.28 + 0.72 * max(0.0, sum(nrm[i] * light[i] for i in range(3)) / math.sqrt(sum(c * c for c in light)))
            pts = [(cx + q[0] * scale, cy - q[1] * scale) for q in p]
            polys.append((sum(q[2] for q in p) / 3, pts, tuple(round(bg[i] + shade * (col[i] - bg[i])) for i in range(3))))
        for _, pts, c in sorted(polys):          # far to near
            ys = [q[1] for q in pts]
            for py in range(max(0, int(min(ys))), min(H * SS, int(max(ys)) + 1)):
                yc, xs = py + 0.5, []
                for i in range(3):
                    (x1, y1), (x2, y2) = pts[i], pts[(i + 1) % 3]
                    if (y1 <= yc < y2) or (y2 <= yc < y1):
                        xs.append(x1 + (yc - y1) * (x2 - x1) / (y2 - y1))
                if len(xs) == 2:
                    for px in range(max(0, int(min(xs) + 0.5)), min(W * SS, int(max(xs) + 0.5))):
                        big[py][px] = c
        f = bytearray()
        for y in range(H):                       # box filter SS x SS down to the real size
            for x in range(W):
                acc = [0, 0, 0]
                for yy in range(y * SS, y * SS + SS):
                    for xx in range(x * SS, x * SS + SS):
                        p = big[yy][xx]
                        acc[0] += p[0]; acc[1] += p[1]; acc[2] += p[2]
                f += bytes(round(v / (SS * SS)) for v in acc)
        frames.append(f)
    save(frames, W, H, os.path.join(ROOT, "hud-yellow", "anim", "gem.png"), apng=True)


if __name__ == "__main__":
    glow(); snow(); gem()
    print("done")
