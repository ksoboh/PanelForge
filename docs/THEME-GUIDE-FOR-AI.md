# PanelForge theme guide (for AI theme writers)

Read all of this before you write a theme. A theme is one SVG + one TOML + bundled fonts.
The renderer fills in live values and draws the SVG with resvg. Whatever the browser
preview shows is what the screen shows, as long as you stay inside these rules.

Working examples: `themes/moderno-nero`, `themes/dash-green`, `themes/hud-yellow`.

Licence: the theme you make belongs to its maker, under any licence they choose. Only pieces
copied from PanelForge (symbols from `icons/icons.svg`, parts of the bundled themes) stay
CC BY-NC-SA 4.0 (see `LICENSE-ASSETS.md`). Tell the owner if you used any.

## 1. Canvas size

Make the SVG exactly the panel's size in the orientation you design for.

| Screen | Portrait (w x h) | Landscape |
|---|---|---|
| Turing / TURZX 3.5", XuanFang 3.5", Kipye 3.5", WeAct 3.5" | 320 x 480 | 480 x 320 |
| Turing 5" | 480 x 800 | 800 x 480 |
| Turing 8.8" | 480 x 1920 | 1920 x 480 |
| Turing 2.1" (round) | 480 x 480 (draw inside the circle) | same |
| WeAct 0.96" | 80 x 160 | 160 x 80 |
| Window mode | any size | |

Unsure of a size? Run `panelforge --list-panels`. The owner's screen is a 3.5" at 320 x 480 portrait.

## 2. Files

```
themes/<name>/
  theme.toml
  theme.svg
  fonts/<font files>  + their licence text (OFL.txt or LICENSE-Apache-2.0.txt)
  images/<png or svg> (optional)
  (icons: copy <symbol>s from icons/icons.svg into theme.svg, section 7)
  anim/<gif, apng or numbered pngs> (optional moving background, section 8)
```

`theme.toml`:
```toml
name = "My Theme"
author = "Your name"
width = 320            # must equal the SVG's width
height = 480           # must equal the SVG's height
refresh_ms = 1000      # how often values update (default 1000)
history = 60           # samples kept for graphs (default 60)
fonts = ["fonts/Roboto-Regular.ttf", "fonts/Roboto-Bold.ttf"]
rgb_profile = "Teal"   # optional: OpenRGB profile for the case lights, used only if the user turns on "Use theme's RGB profile"
```

`theme.svg` starts like this:
```xml
<svg xmlns="http://www.w3.org/2000/svg" width="320" height="480" viewBox="0 0 320 480">
  <rect width="320" height="480" fill="#000"/>   <!-- always paint a background -->
```

## 3. Live text: `{{key}}` and `{{key:format}}`

Put placeholders inside `<text>` or `<tspan>`. Everything else in the text stays as written.
```xml
<text x="298" y="107" font-family="Roboto" font-size="15" text-anchor="end">{{cpu.load}}<tspan font-size="11">&#160;%</tspan></text>
```
- A missing sensor shows `--`.
- Units are never added for you. Write them as static text (a smaller `<tspan>` looks best).
- One placeholder must sit inside one text node: don't split `{{` and `}}` across tspans.

Number formats, `[conversion][.decimals]`:

| Format | Does | 12.46 GB / 4950 MHz / 1536 MB shows as |
|---|---|---|
| (none) | 0 decimals | `12` |
| `.1` `.2` | 1 or 2 decimals | `12.5` |
| `gb` `gb.0` `gb.2` | convert B/KB/MB/GB/TB (also per second) to GB, 1 decimal by default | `{{gpu.vram_used:gb.1}}` gives `1.5` |
| `mb` | convert to MB, 1 decimal by default | `{{net.down:mb.1}}` 5600000 B/s gives `5.3` |
| `ghz` | MHz to GHz, 1 decimal by default | `{{cpu.clock:ghz.2}}` gives `4.95` |
| `k` | divide by 1000 (e.g. RPM to thousands) | `{{cpu.fan:k.1}}` 1807 gives `1.8` |

1024-based for bytes (1 GB = 1024 MB). Ties round half away from zero.

Hardware names are text: `{{cpu.name}}` `{{gpu.name}}` `{{ram.name}}` (e.g. `32GB DDR4`) `{{board.name}}` `{{disk.c.name}}` `{{net.name}}`.
Never hard-code a model name like "Ryzen 5 5600X": use the key, so the theme works on any PC.
Real names are long ("NVIDIA GeForce RTX 3060", "AMD Ryzen 5 5600X") and differ from PC to PC; the renderer never shrinks or clips text. So:
- `:short` drops vendor and marketing words: `{{gpu.name:short}}` gives `RTX 3060`, `{{cpu.name:short}}` gives `Ryzen 5 5600X` (Intel: `i7-10700K`).
- `.N` caps the length at N characters, cut with `…`; combine them: `{{gpu.name:short.16}}`.
- Leave room for N characters of your font next to the name, or put the name on its own line.

Time keys use strftime: `{{time:%H:%M}}` `{{time:%-I:%M %p}}` `{{date:%d.%m.%Y}}` `{{day}}` (`Thu`) `{{day:%A}}` (`Thursday`).
Codes: `%H %M %S %I %p %P %d %m %y %Y %a %A %b %B` (`%p` = AM/PM, `%P` = am/pm); `%-H` drops the leading zero.
Defaults: time `%H:%M`, date `%d.%m.%Y`, day `%a`.
`{{uptime}}` is a duration: `%d` days, `%H` hours (total hours if no `%d`), `%M`, `%S`; default `%H:%M`. Example `{{uptime:%-Hh %Mm}}` gives `4h 23m`.

## 4. Bound elements: `data-bind` + `data-kind`

Common attributes on any element:
`data-bind="cpu.load"` (sensor key), `data-min="0"` and `data-max="100"` (defaults 0 and 100).
The fill fraction is `(value - min) / (max - min)`, kept between 0 and 1. A missing sensor gives fraction 0.
One element can have several kinds, separated by spaces: `data-kind="arc color-steps"`.
Draw the empty track as a separate static element underneath.

**bar-x**: a `<rect>`; its `width` is the full length, filled from the left.
```xml
<rect x="150" y="113" width="148" height="6" rx="3" fill="#2e2e2e"/>
<rect x="150" y="113" width="148" height="6" rx="3" fill="#fff" data-bind="cpu.load" data-kind="bar-x"/>
```
**bar-y**: a `<rect>`; its `height` is the full length, filled from the bottom (the bottom edge stays put).
```xml
<rect x="23" y="66" width="12" height="100" fill="#3dff7a" data-bind="cpu.load" data-kind="bar-y"/>
```
**arc**: a `<path>` or `<circle>` with `pathLength="100"`, `fill="none"` and a stroke. It is drawn from the path's start up to the fraction. Use `stroke-linecap="butt"` (round caps leave a dot at 0).
A 270 degree ring, centre (cx,cy), radius r, gap at the bottom: `M cx-0.7071r cy+0.7071r A r r 0 1 1 cx+0.7071r cy+0.7071r`.
A `<circle>` starts at 3 o'clock and goes clockwise; prefer a path so you choose the start.
```xml
<path d="M39.473 178.527 A46 46 0 1 1 104.527 178.527" pathLength="100" fill="none" stroke="#fff" stroke-width="8"
      data-bind="cpu.temp" data-min="0" data-max="100" data-kind="arc"/>
```
**rotate**: a needle. Draw it pointing straight UP (12 o'clock). It turns from `data-from` to `data-to` degrees (clockwise is positive) around `data-cx data-cy`. The rotation is added after the element's own `transform`.
```xml
<path d="M156.5 132 L160 46 L163.5 132 Z" fill="#ff6a3d"
      data-bind="cpu.temp" data-kind="rotate" data-from="-120" data-to="120" data-cx="160" data-cy="132"/>
```
**graph**: a `<polyline>` with `data-w` and `data-h`. Points go from (0,0) to (w,h) in the polyline's own coordinates, so place it with a parent `<g transform="translate(x y)">`. Newest value at the right edge (x = w); the last `history` samples are kept.
```xml
<g transform="translate(20 346)">
  <polyline points="" fill="none" stroke="#f5e000" stroke-width="1.5" data-bind="gpu.load" data-kind="graph" data-w="280" data-h="46"/>
</g>
```
**show-if**: shown only while value > `data-above` and/or value < `data-below`; hidden when the sensor is missing. Works on a `<g>` too (a warning lamp):
```xml
<g data-bind="cpu.temp" data-kind="show-if" data-above="85"> ...lit lamp... </g>
```
**color-steps**: `data-steps="60:#ffcc00,80:#ff3030"` uses the colour of the highest threshold the value has reached; below the first, the element keeps its own colour. It sets `fill`, or `stroke` when the element has `fill="none"`; force it with `data-target="fill"` or `"stroke"`.

**segments**: a `<g>` whose children are the segments (LED strip, dot meter, equaliser). The first `round(fraction x count)` children are lit, in document order, so write the child that lights first first (the bottom one for a vertical meter). `data-off` and `data-on` are each a colour or an opacity from 0 to 1. A colour sets each child's `fill` (or `stroke` when the child has `fill="none"`); an opacity sets its `opacity`. Unset `data-on` keeps each child's own colour (so the top segments can be red); unset `data-off` means opacity 0.15.
```xml
<g data-bind="cpu.load" data-kind="segments" data-off="0.15">
  <rect x="23" y="163" width="12" height="4" fill="#3dff7a"/>   <!-- lights first -->
  <rect x="23" y="158" width="12" height="4" fill="#3dff7a"/>
  <!-- ... -->
  <rect x="23" y="68" width="12" height="4" fill="#ff3b30"/>    <!-- lights last -->
</g>
```

**Fill-level icon** (a chip or graphics card that fills up with temperature): no special kind, see section 7.

Put fill, stroke, font and size as **attributes**, not in a `<style>` block or `style=""`.

## 5. Sensor keys

| Key | Unit | Notes |
|---|---|---|
| `cpu.temp cpu.load cpu.clock cpu.power cpu.fan cpu.voltage` | °C % MHz W RPM V | |
| `cpu.core0.load` ... `cpu.coreN.load` | % | N depends on the PC |
| `gpu.temp gpu.hotspot gpu.load gpu.clock gpu.mem_clock gpu.power gpu.fan gpu.voltage` | °C °C % MHz MHz W RPM V | |
| `gpu.vram_used gpu.vram_total gpu.vram_load` | MB MB % | |
| `ram.used ram.total ram.load` | GB GB % | |
| `disk.c.used disk.c.free disk.c.load disk.c.temp disk.c.read disk.c.write` | GB GB % °C B/s B/s | any drive letter instead of `c` |
| `net.down net.up` | B/s | use `:mb.1` for MB/s |
| `fps fps.low1` | FPS | 1% low |
| `fan.<name>.rpm` | RPM | e.g. `fan.sys1.rpm` |
| `cpu.name gpu.name ram.name board.name disk.c.name net.name` | text | hardware names, see section 3 |
| `time date day uptime` | | built in, see section 3 |
| `lhm:<identifier>` `hwinfo:<label>` | as given | escape hatches |

Rates (`disk.*.read/write`, `net.*`) need two samples, so a single `--once` frame shows `--` for them; the running app fills them.
Run `panelforge --detect` to list every key that exists on this PC, with its value and where it comes from. Use only canonical keys in shared themes; the app finds the right sensor on each PC by itself.
Core counts differ (6, 8, 16...): a per-core row for 12 cores just shows empty bars on a 6-core CPU.

Pick sensible `data-min`/`data-max`: temps 0..100, loads 0..100, clocks 0..max boost, power 0..TDP.

## 6. Fonts

- Bundle every font in `fonts/` and list it in `theme.toml`. System fonts are never used.
- Free licences only: SIL OFL 1.1 or Apache 2.0. Ship the licence text next to the fonts.
- `font-family` must be the family name stored inside the font file (e.g. `Roboto`, `Bebas Neue`, `Rubik`), and `font-weight` must match a bundled file (400, 500, 700...). Don't use generic families like `sans-serif`.
- Put `font-family` on the root `<svg>` or on every `<text>`.
- Avoid `letter-spacing` on centred or right-aligned text (it shifts the text by the trailing space). Avoid `dominant-baseline`; place text by its baseline (`y`).

## 7. Hardware icons

`icons/icons.svg` holds an original icon set as `<symbol>`s on a 24 px grid: `cpu gpu ram ssd hdd nvme fan motherboard network thermometer power clock fps drive cooler`.
- `<id>` outline, `<id>-solid` filled (cpu, gpu, ram, ssd, hdd, nvme, drive), `<id>-fill` the area that fills up (all).
- See them all, at every size and with a live fill level: `tools/preview/icons.html` (same http server). "Copy recipe" puts the symbols plus the recipe below on the clipboard.
- **Copy** the symbols you use into your theme's `<defs>` (themes stay self-contained), then place them:
  ```xml
  <use href="#ram" x="148.5" y="165.59" width="18" height="18" fill="#ffffff"/>
  ```
  Colour with `fill` (or `fill="currentColor"` + `color`). Sizes 16, 24, 32 or 48 are pixel-crisp; 18, 20, 64 are fine.
- **Align by the visible shape, not the 24 px box.** Centre an icon on a text line: icon centre y = baseline - capHeight x fontSize / 2. Visible extents on the 24 grid (x0..x1, y0..y1): cpu 2..22, 2..22; gpu 1..22, 4..21; ram 2..22, 6..19; drive 2..22, 7..17; fps 2..22, 8..20; network 2..22, 2..22; thermometer 7..18, 2..22; power 5..19, 1..23. So `y = centre - (y0 + y1) / 2 x size / 24`, and for a shared left edge `x = edge - x0 x size / 24`. Leave 4-7 px between icon and text.
- Generic shapes only: never draw brand logos (AMD, Intel, NVIDIA, MSI...).

**Fill-level recipes** (both render on the device). Use a `<mask>`: a `<use>` inside a `<clipPath>` is **not** drawn on the device.

A. Fill inside the outline (thermometer, RAM, drives, GPU card):
```xml
<defs><mask id="lvlT" maskUnits="userSpaceOnUse" x="20" y="100" width="48" height="48">
  <use href="#thermometer-fill" x="20" y="100" width="48" height="48" fill="#fff"/></mask></defs>
<use href="#thermometer-fill" x="20" y="100" width="48" height="48" fill="#333333"/>       <!-- empty -->
<g mask="url(#lvlT)">
  <rect x="20" y="100" width="48" height="48" fill="#ff4040" data-bind="cpu.temp" data-kind="bar-y"/>
</g>
<use href="#thermometer" x="20" y="100" width="48" height="48" fill="#ffffff"/>             <!-- outline on top -->
```
B. The whole silhouette fills (a chip turning red as it heats up): same, but mask and empty layer use `#cpu-solid`, and no outline on top. Draw small details (the die) on top in the background colour. Example: `themes/hud-yellow` (CPU chip and GPU card).

## 8. Moving background (optional)

A looping GIF, APNG or folder of numbered PNGs (`000.png`, `001.png`...) drawn **under** the SVG:
```toml
[animation]
file = "anim/glow.png"      # or "anim/snow" for a folder of PNGs
fps = 6                     # default 6, allowed 2-12
area = [110, 0, 100, 40]    # x, y, w, h; frames are exactly w x h. Leave out for full screen.
```
- The SVG covers the animation wherever it paints. Leave the area see-through: cut a hole in your background (`fill-rule="evenodd"` with a second rectangle in the same path), or leave out the background rect for a full-screen loop, and draw nothing opaque over it.
- Cost is the pixels that **change** per frame, not the area: USB is slow and the app lowers fps by itself. The preview prints "about N% of the screen changes per frame" (counted in 16 px tiles); stay under 25%. A small box can change completely; a full-screen loop must be sparse (snow: a few dozen flakes).
- The theme must look right with animation off (the user can switch it off). Frame 0 must be a calm, complete picture.
- Style: simple, slow, retro. A soft glow pulsing, sparse snow falling, a small low-poly object turning slowly. The numbers stay the star.
- Original art only. Examples, all built by `docs/loops/make_loops.py`:
  `themes/dash-green/anim/glow.png` (glow pulse behind the clock), `themes/moderno-nero/anim/snow/` (full-screen snow), `themes/hud-yellow/anim/gem.png` (turning gem in the header).

### Making a loop (recipe for any AI)
1. **Pick size and count.** Frames exactly the `area` size. 6 fps; 24-36 frames for something that turns or pulses (4-6 s), up to 60 for snow.
2. **Make every motion periodic in the frame number** `n = 0..N-1`, so frame N would equal frame 0 and the loop never jumps:
   - pulse: brightness `k = lo + (hi - lo) * (0.5 - 0.5*cos(2*pi*n/N))`
   - falling: `y = (y0 + v*n) % P`, with `v*N == P` (P = repeat height, e.g. v=2 px, N=60, P=120); sideways sway `A*sin(2*pi*n/N + phase)`
   - turning: angle `= step * n/N`, where `step` is the object's symmetry (60 degrees for a 6-sided gem, 90 for a cube), so it only needs part of a turn.
3. **Paint each frame on the theme's background colour** (opaque pixels). For soft edges, draw at 4x size and average 4x4 blocks down.
4. **3D without a 3D program:** list the vertices and triangles, rotate them (y axis for the turn, a fixed x tilt to show the top), drop back faces (normal z <= 0), sort far to near, fill each triangle with `base_colour * (0.3 + 0.7 * max(0, normal . light))`. Flat shading looks right for retro.
5. **Write raw RGB bytes and let ffmpeg pack them** (no image library needed):
   ```
   ffmpeg -f rawvideo -pix_fmt rgb24 -s 100x40 -r 6 -i frames.rgb -f apng -plays 0 anim/glow.png
   ffmpeg -f rawvideo -pix_fmt rgb24 -s 320x480 -r 6 -i frames.rgb -start_number 0 anim/snow/%03d.png
   ```
6. **Check** in the preview: the loop has no jump, "changes per frame" is under 25%, and the theme still looks right with **Moving background** unticked.

## 9. Design rules for small screens

- **Alignment is measured, not eyeballed.** Pick a grid first (outer margin, inner text edges, column x) and write it in an SVG comment. Every left-aligned text in a column uses the same `x`; right-aligned values use `text-anchor="end"` on the same `x`.
- **Centre numbers by maths.** To centre text vertically on a line `cy`: `y = cy + capHeight * fontSize / 2`. Cap heights: Roboto 0.711, Bebas Neue 0.70, Rubik 0.70 (other fonts: OS/2 `sCapHeight / unitsPerEm`). Horizontally: `text-anchor="middle"` at the box centre.
- **Readable from a desk.** A 3.5" screen is about 5 x 7.5 cm and usually sits inside the PC case, 60-100 cm from the owner's eyes. Design for that distance, not for a screenshot on a monitor. Owner feedback on a dense 25-value theme: "very small, can barely see it".
  - Main numbers (temperatures, loads): **32 px or more**. Hero numbers 48-64 px.
  - Labels and names: **16 px or more**.
  - **Nothing below 14 px.** The preview warns about smaller text.
  - **At most about 8 live values per screen.** Pick the owner's top readings and drop the rest (clocks, RPM, watts, disk read/write) rather than shrinking them.
  - Strong contrast: white or a bright colour on black for every number. Grey only for labels, and no darker than #c0c0c0.
  - Reference: `themes/moderno-nero-xl` (8 values, temperatures 60 px, loads 32 px, RAM and VRAM 28 px, labels 16 px).
  - A dense theme like `moderno-nero` is fine only when the owner asks for density and reads the screen up close.
- **Contrast:** these panels are viewed at an angle. Text at least 4.5:1 on its background; no grey darker than #c0c0c0 for text on black. Use colour for meaning (red = too hot), not decoration.
- **Room for the longest value:** test at 0 and 100 (`100%`, `5.50 GHz`, `3000 RPM`) so text never hits another element.
- Static art stays static; keep live elements small.
- Glow is fine: `<filter>` with `feGaussianBlur` (stdDeviation 6 or less) merged with the source, on needles, arcs or lit segments. Gradients, `pattern` hatching, `clipPath` and `mask` all work.
- Not rendered: `foreignObject`, `<script>`, SVG animation tags (`animate`, `set`). Motion comes from values or the moving background.
- Original art only: no logos or trademarks (Intel, AMD, NVIDIA, MSI, game logos). Draw your own icons.

## 10. Recreating a reference style on a 320 x 480 screen

Owners often show a big dashboard (1920 x 1080, a tall strip, a phone wallpaper) and ask for "this, on my screen". Learn the style; never copy the art.
1. **Name the style in 5 parts:** palette (2-3 colours plus one alert colour), frame shape (rounded cards, angled notches, hatched borders), gauge type (needle dial, ring, LED segments, bars, mini graphs), type (condensed, rounded, mono-numeric) and one signature detail (glow, hatching, chip icons).
2. **Pick what matters:** the owner's top 4-6 readings (usually CPU and GPU temperature and load, RAM, one extra like FPS or clock). Drop the rest: a 3.5" screen can't hold a 1080p dashboard. Two big hero gauges and a small strip beats twelve tiny ones.
3. **Scale, don't shrink:** redraw at the target size. Lines stay 1-2 px, text stays at least 14 px (labels 16, numbers 32), gauges get fewer ticks. If a label no longer fits, remove it rather than going smaller.
4. **Rebuild every element as original SVG:** your own icons (chip, card, fan), your own frames and patterns, free fonts with a similar feel. No logos, brand names or game art (no Intel, AMD, NVIDIA, MSI, Cyberpunk, ROG marks).
5. **Swap fixed text for keys:** model names become `{{cpu.name}}` etc.; anything with no key (monitor model, RAM timings) is dropped.
6. Check the result next to the reference at the same physical size: same mood at a glance, nothing unreadable.

## 11. Check your work (loop until clean)

1. Render one frame: `panelforge --theme themes/<name> --once out.png`, then look at `out.png`.
2. Or the browser preview: serve the repo (`py -m http.server 8765` in the repo root) and open
   `http://localhost:8765/tools/preview/?theme=../../themes/<name>/`. Or open `tools/preview/index.html` directly and use **Open theme folder** and **Load sample-data.json**.
3. In the preview, fix every line in **Check** (wrong key, missing font, wrong element type...).
4. Press **0%**, **50%**, **100%** and **Animate values** (and untick **Moving background** to see frame 0): gauges must run from empty to full, needles from start to end, nothing may overlap.
5. Tick **Show boxes**: it lists every live element's box in theme pixels (text as a cap-height box). Shared left edges must have equal `x`, numbers must have `cx`/`cy` equal to their box or ring centre, within 0.5 px.
6. Scripted (for agents driving a browser): `await pf.load("../../themes/<name>/")`, `pf.set(0..100)`, `pf.sample()`, `pf.measure()` returns the box table, `pf.warnings()` the problems.
