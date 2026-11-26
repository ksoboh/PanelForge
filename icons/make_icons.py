"""Builds icons/icons.svg: PanelForge's original hardware icon set (generic shapes, no brand logos).

    py make_icons.py

Every icon is a <symbol viewBox="0 0 24 24"> made of filled paths (fill-rule evenodd), drawn on a
24 px grid with 2 px lines on whole pixels, so it is crisp at 24 and 48 px and still clean at 16 and 32 px.
Colour comes from the <use> element: fill="#fff", or fill="currentColor" + color="...".

  <id>         outline icon (all 15)
  <id>-solid   filled variant (cpu, gpu, ram, ssd, nvme, hdd, drive)
  <id>-fill    the area that fills up, for the fill-level recipe (all 15); see docs/THEME-GUIDE-FOR-AI.md
"""
import math, os

def R(x, y, w, h):                      # rectangle, clockwise
    return f"M{x} {y}h{w}v{h}h{-w}z"
def RING(x, y, w, h, t=2):              # rectangular frame t px thick (evenodd hole)
    return R(x, y, w, h) + R(x + t, y + t, w - 2 * t, h - 2 * t)
def C(cx, cy, r):                       # circle as two arcs
    return f"M{cx - r} {cy}a{r} {r} 0 1 0 {2 * r} 0a{r} {r} 0 1 0 {-2 * r} 0z"
def CRING(cx, cy, r, t=2):
    return C(cx, cy, r) + C(cx, cy, r - t)
def P(*pts):                            # polygon
    return "M" + " L".join(f"{x:g} {y:g}" for x, y in pts) + "z"

def pins_tb(xs, y, h):                  # pins along top/bottom: 2 px wide
    return "".join(R(x, y, 2, h) for x in xs)
def pins_lr(ys, x, w):
    return "".join(R(x, y, w, 2) for y in ys)

icons = {}   # value: path data (evenodd) or a list of (d, fill-rule) when parts overlap

# CPU: package 5..19, three pins a side, die in the middle
cpu_pins = pins_tb((8, 11, 14), 2, 3) + pins_tb((8, 11, 14), 19, 3) + pins_lr((8, 11, 14), 2, 3) + pins_lr((8, 11, 14), 19, 3)
icons["cpu"] = RING(5, 5, 14, 14) + R(9, 9, 6, 6) + cpu_pins
icons["cpu-solid"] = R(5, 5, 14, 14) + R(7, 7, 2, 2) + cpu_pins          # pin-1 mark as a hole
icons["cpu-fill"] = R(7, 7, 10, 10)

# GPU: card body with two fans, bracket on the left, contacts underneath
gpu_fans = CRING(9, 11.5, 3.5, 1.5) + C(9, 11.5, 1) + CRING(16.5, 11.5, 3.5, 1.5) + C(16.5, 11.5, 1)
gpu_rest = R(1, 4, 2, 17) + R(7, 18, 10, 3)
icons["gpu"] = RING(3, 6, 19, 12) + gpu_fans + gpu_rest
icons["gpu-solid"] = R(3, 6, 19, 12) + C(9, 11.5, 3.5) + C(9, 11.5, 1.5) + C(16.5, 11.5, 3.5) + C(16.5, 11.5, 1.5) + gpu_rest
icons["gpu-fill"] = R(5, 8, 15, 8)

# RAM: stick with four chips and a keyed contact strip
ram_chips = "".join(R(x, 9, 3, 3) for x in (5, 9, 13, 17))
ram_pins = R(3, 17, 9, 2) + R(14, 17, 7, 2)
icons["ram"] = RING(2, 6, 20, 10) + ram_chips + ram_pins
icons["ram-solid"] = R(2, 6, 20, 10) + ram_chips + ram_pins            # chips become holes
icons["ram-fill"] = R(4, 8, 16, 6)

# SSD (2.5"): case, label, connector
icons["ssd"] = RING(4, 2, 16, 20) + R(7, 6, 10, 5) + R(7, 16, 4, 2) + R(13, 16, 4, 2)
icons["ssd-solid"] = R(4, 2, 16, 20) + R(7, 6, 10, 5) + R(7, 16, 4, 2) + R(13, 16, 4, 2)
icons["ssd-fill"] = R(6, 4, 12, 16)

# HDD (3.5"): case, platter, spindle, head arm
hdd_arm = P((17, 19), (18.5, 17.6), (13.4, 11.2), (12, 12.6))
icons["hdd"] = [(RING(4, 2, 16, 20) + CRING(12, 10, 5, 1.5) + C(12, 10, 1), "evenodd"), (hdd_arm, "nonzero")]
icons["hdd-solid"] = R(4, 2, 16, 20) + CRING(12, 10, 5, 1.5) + C(12, 10, 1) + hdd_arm   # arm cuts through as a hole
icons["hdd-fill"] = R(6, 4, 12, 16)

# NVMe (M.2): long thin board, screw notch, two chips, keyed contacts
nvme_parts = R(5, 10, 5, 4) + R(12, 10, 4, 4) + R(2, 11, 2, 2) + R(20, 11, 2, 2)   # chips, screw notch, key notch
icons["nvme"] = RING(2, 7, 20, 10) + nvme_parts
icons["nvme-solid"] = R(2, 7, 20, 10) + nvme_parts
icons["nvme-fill"] = R(4, 9, 16, 6)

# Fan: frame, four curved blades, hub
blades = ""
for k in range(4):
    a = math.radians(90 * k)
    def rot(x, y):
        return (12 + x * math.cos(a) - y * math.sin(a), 12 + x * math.sin(a) + y * math.cos(a))
    p0, p1, p2, p3 = rot(0.8, -2.2), rot(6.6, -4.2), rot(6.2, 0.2), rot(2.2, -0.4)
    blades += f"M{p0[0]:.2f} {p0[1]:.2f}Q{rot(3, -5.2)[0]:.2f} {rot(3, -5.2)[1]:.2f} {p1[0]:.2f} {p1[1]:.2f}L{p2[0]:.2f} {p2[1]:.2f}Q{rot(4.6, -1.4)[0]:.2f} {rot(4.6, -1.4)[1]:.2f} {p3[0]:.2f} {p3[1]:.2f}z"
icons["fan"] = [(RING(2, 2, 20, 20) + "".join(C(x, y, 1) for x in (5, 19) for y in (5, 19)), "evenodd"), (blades + C(12, 12, 2), "nonzero")]
icons["fan-fill"] = C(12, 12, 9)

# Motherboard: board, CPU socket, two memory slots, an expansion slot, a chip
icons["motherboard"] = RING(2, 2, 20, 20) + RING(5, 5, 7, 7) + R(14, 5, 1.5, 8) + R(17, 5, 1.5, 8) + R(5, 15, 10, 2) + R(16, 16, 3, 3)
icons["motherboard-fill"] = R(4, 4, 16, 16)

# Network: three linked boxes
icons["network"] = [(RING(9, 2, 6, 6) + RING(2, 16, 6, 6) + RING(16, 16, 6, 6), "evenodd"), (R(11, 8, 2, 4) + R(4, 11, 16, 2) + R(4, 13, 2, 3) + R(18, 13, 2, 3), "nonzero")]
icons["network-fill"] = R(9, 2, 6, 6) + R(2, 16, 6, 6) + R(16, 16, 6, 6)

# Thermometer: tube, bulb, three ticks; the fill area is the mercury column
icons["thermometer"] = (f"M10 4a2 2 0 0 1 4 0v10.4a5 5 0 1 1 -4 0z" + "M11.5 4.2v11.2a3.5 3.5 0 1 0 1 0v-11.2a0.5 0.5 0 0 0 -1 0z"
                        + R(15, 5, 3, 1.5) + R(15, 8.5, 2, 1.5) + R(15, 12, 3, 1.5))
icons["thermometer-fill"] = "M10.5 4a1.5 1.5 0 0 1 3 0v11a4.5 4.5 0 1 1 -3 0z"

# Power: lightning bolt (solid by nature)
icons["power"] = P((14, 1), (5, 13.5), (11, 13.5), (9.5, 23), (19, 10), (13, 10))
icons["power-fill"] = icons["power"]

# Clock: face and hands
icons["clock"] = [(CRING(12, 12, 10), "evenodd"), (R(11, 6, 2, 7) + R(11, 11, 6, 2), "nonzero")]
icons["clock-fill"] = C(12, 12, 8)

# FPS: half-dial with ticks and a needle
icons["fps"] = [("M2 18a10 10 0 0 1 20 0h-2a8 8 0 0 0 -16 0z" + R(2, 18, 20, 2), "evenodd"),
                (P((11, 18), (16.6, 9.4), (17.6, 10.4), (13, 18)) + C(12, 18, 1.8), "nonzero")]
icons["fps-fill"] = "M4 18a8 8 0 0 1 16 0z"

# Drive (a volume, like C:): flat box with slot and activity light
icons["drive"] = RING(2, 7, 20, 10) + R(5, 11, 8, 2) + C(18, 12, 1.5)
icons["drive-solid"] = R(2, 7, 20, 10) + R(5, 11, 8, 2) + C(18, 12, 1.5)
icons["drive-fill"] = R(4, 9, 16, 6)

# Cooler: tower of fins, two heat pipes, base plate
icons["cooler"] = [("".join(R(5, y, 14, 2) for y in (3, 6, 9, 12, 15)) + R(8, 2, 2, 18) + R(14, 2, 2, 18) + R(6, 19, 12, 3), "nonzero")]
icons["cooler-fill"] = R(5, 3, 14, 14)

TITLES = {"cpu": "Processor", "gpu": "Graphics card", "ram": "Memory stick", "ssd": "SSD (2.5 inch)", "hdd": "Hard disk",
          "nvme": "NVMe M.2 drive", "fan": "Fan", "motherboard": "Motherboard", "network": "Network", "thermometer": "Temperature",
          "power": "Power", "clock": "Clock", "fps": "Frame rate", "drive": "Drive / volume", "cooler": "CPU cooler"}

out = ['<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0" style="display:none">',
       '  <!-- PanelForge hardware icons (original, GPL-3.0 with the app). Built by icons/make_icons.py.',
       '       Use: copy the <symbol>s you need into your theme\'s <defs>, then <use href="#cpu" x="10" y="10" width="24" height="24" fill="#fff"/>.',
       '       <id> outline, <id>-solid filled, <id>-fill the area for the fill-level recipe. -->']
for base in TITLES:
    for suffix in ("", "-solid", "-fill"):
        k = base + suffix
        if k in icons:
            parts = icons[k] if isinstance(icons[k], list) else [(icons[k], "evenodd")]
            paths = "".join(f'<path fill-rule="{rule}" d="{d}"/>' for d, rule in parts)
            out.append(f'  <symbol id="{k}" viewBox="0 0 24 24"><title>{TITLES[base]}{" (" + suffix[1:] + ")" if suffix else ""}</title>{paths}</symbol>')
out.append("</svg>\n")
open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "icons.svg"), "w", encoding="utf-8").write("\n".join(out))
print(len(icons), "symbols")
