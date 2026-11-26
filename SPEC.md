# PanelForge: spec (shared contract for every work session)

Open-source Windows app that shows a live hardware-stats theme on small USB
"smart screens" (Turing/TURZX, XuanFang, Kipye, WeAct) or in a desktop window.
**Themes are plain SVG files**, so any AI (or Inkscape) can design them.
License: GPL-3.0 (we may port screen-driver code from
mathoudebine/turing-smart-screen-python, also GPL-3.0; credit it in README).
Working name "PanelForge" (may be renamed before release).

## Goals
1. AI-first themes: one SVG + one small TOML file. What a browser shows for the
   SVG with sample values is what the screen shows.
2. Light: one Rust .exe, no Python, no browser at runtime.
3. Sensors: LibreHardwareMonitor (main), HWiNFO (fills gaps), FPS (PresentMon).
4. Screens: every USB screen turing-smart-screen-python supports, plus a
   window mode for any normal monitor. Owner's test screen: Turing 3.5" rev A,
   USB `1A86:5722`, serial `USB35INCHIPSV2`, COM3, 320x480.

## Quality bar: `reference/` (Khalid's 5 examples, gitignored, never shipped)
PanelForge must be able to make themes at this level. Every renderer feature
and every example theme is judged against them:
1. `1-aida-current-moderno-nero.png`: his current AIDA64 theme (baseline).
2. `2-green-car-dashboard.png`: big ticked arc gauges with needles, glow,
   segmented LED bars, mini fuel-style gauges, clock.
3. `3-yellow-hud-panels.webp`: angled/notched frames, hatched borders,
   per-core mini graphs, filled bars, icon boxes.
4. `4-tall-neon-strip.png`: tall neon strip, glow, dot-matrix segments.
5. `5-red-angled-panels-portrait.webp`: angled panel layout, chip/GPU icons
   that fill with temperature, per-core graphs, bars, fan readouts.
So the renderer MUST support: gradients, `filter` glow (feGaussianBlur),
`pattern` hatching, `clipPath`/`mask`, many small graphs at once, needles,
segmented bars, bundled fonts. These are other people's designs: learn the
style, never copy their art, logos or trademarks into a shipped theme.

## Repo layout (Cargo workspace) and who owns what
| Path | What | Owner session |
|---|---|---|
| `crates/core` | shared types + traits below, sensor key list | Core |
| `crates/render` | SVG theme -> RGBA frame (resvg/usvg/tiny-skia) | Core |
| `crates/panels` | screen drivers + window mode | Core (Turing rev A, window); Screens session adds the rest |
| `crates/sensors-lhm` | LibreHardwareMonitor source | Core |
| `crates/sensors-hwinfo` | HWiNFO shared-memory source | Sensors |
| `crates/sensors-fps` | FPS via Intel PresentMon | Sensors |
| `app` | the `panelforge.exe` binary: config, loop, tray | Core |
| `themes/`, `docs/`, `tools/preview/` | example themes, AI theme guide, browser preview | Themes |

Only touch the paths your session owns. Changes to `crates/core` or this spec
from other sessions: write them as a proposal in your final report instead.

## Shared types (crates/core)
```rust
pub struct Reading { pub key: String, pub value: f64, pub unit: String }
pub trait Source { fn name(&self) -> &str; fn poll(&mut self) -> anyhow::Result<Vec<Reading>>; }
pub struct Rect { pub x: u32, pub y: u32, pub w: u32, pub h: u32 }
pub trait Panel {
    fn size(&self) -> (u32, u32);                       // in current orientation
    fn draw(&mut self, rgba: &[u8], width: u32, dirty: Rect) -> anyhow::Result<()>;
    fn set_brightness(&mut self, percent: u8) -> anyhow::Result<()>;
}
```
Sources never panic and never block > 200 ms; a missing app = empty Vec + one
log line. Later sources do not override a key an earlier source already gave
(order: LHM, HWiNFO, FPS), except where a source is the only one with that key.

## Sensor keys (canonical, lowercase, dot-separated)
`cpu.temp cpu.load cpu.clock cpu.power cpu.fan cpu.voltage`
`gpu.temp gpu.hotspot gpu.load gpu.clock gpu.mem_clock gpu.power gpu.fan gpu.voltage`
`gpu.vram_used gpu.vram_total gpu.vram_load`
`ram.used ram.total ram.load`
`disk.c.used disk.c.free disk.c.load disk.c.temp disk.c.read disk.c.write` (any drive letter)
`net.down net.up` (bytes/s)  `fps fps.low1` (1% low)
`cpu.core0.load ... cpu.coreN.load`  `fan.<name>.rpm`
Built-ins from the app: `time date day uptime`.
Escape hatches: `lhm:<sensor identifier>` and `hwinfo:<sensor label>`.
Units: °C, %, MHz, W, V, RPM, GB, MB/s or B/s as given; render formats them.

## Theme format (themes/<name>/)
- `theme.toml`: `name`, `author`, `width`, `height`, `refresh_ms` (default 1000),
  `fonts = ["fonts/x.ttf"]` (bundled, never system fonts), `history = 60`.
- `theme.svg`: normal SVG at exactly width x height. Live parts:
  - **Text:** any `{{key}}` or `{{key:format}}` inside `<text>`/`<tspan>`.
    Format: `.0` `.1` decimals; `gb`/`mb` conversions; `time:%H:%M` strftime.
    Missing sensor -> `--`.
  - **Bound elements:** attributes on any element:
    `data-bind="cpu.load" data-min="0" data-max="100" data-kind="..."`
    - `bar-x` / `bar-y`: scale width (left-anchored) / height (bottom-anchored).
    - `arc`: element is a path/circle with `pathLength="100"`; set
      `stroke-dasharray` to the fill fraction (start = path start).
    - `rotate`: needle; `data-from="-135" data-to="135"` degrees about
      `data-cx data-cy`.
    - `graph`: a `<polyline>` inside a box `data-w data-h`; points from the
      last `history` values.
    - `show-if`: `data-above` / `data-below` threshold toggles visibility.
    - `color-steps`: `data-steps="60:#ffcc00,80:#ff3030"` sets fill/stroke.
    - `segments`: on a `<g>`; lights the first N children by value (LED
      strips, volt meters, equaliser dots). Lit/unlit via `data-on`/`data-off`
      colours or opacity.
    - Fill-level shapes (chip/GPU icon filling up) = `bar-y` on a rect inside
      a `clipPath` of the icon: no extra kind needed.
- Images: relative `href` to PNG/SVG in the theme folder.
- **Hardware icons:** `icons/icons.svg` ships a set of original `<symbol>`s
  (cpu, gpu, ram, ssd, hdd, nvme, fan, motherboard, network, thermometer,
  power, clock, fps, drive, cooler). Themes copy the symbols they need into
  their own `<defs>` (themes stay self-contained) and place them with
  `<use href="#cpu">`; colour via `fill`/`currentColor`. Each icon has a
  fill-level variant recipe (clipPath + `bar-y`) for "chip filling with
  temperature" looks. Generic shapes only: no AMD/Intel/NVIDIA/brand logos.
- **Moving background (optional):** `theme.toml` `[animation] file = "bg.gif"`
  (GIF/APNG, or a folder of numbered PNGs), `fps = 10`, optional
  `area = [x, y, w, h]` to animate only part of the screen. It is drawn
  under the SVG; sensor values still update at `refresh_ms`. Only the changed
  area is sent each frame. USB screens are slow over serial (Turing 3.5" rev A
  especially), so the app measures real throughput and lowers fps by itself
  instead of lagging the stats; window mode runs at full fps. Themes must
  still look right with animation off (`animation = false` in config).
  **Style: slow and retro, on purpose.** Default `fps = 6` (range 2-12),
  looping frames. Target effects: soft glow pulse, falling snow/particles,
  a small 3D object slowly rotating (pre-rendered frames, e.g. 24-36 per
  turn), scan lines. Low fps and small areas = fits the slow USB link.
  All three are just looping frames; no extra renderer features needed.
- Static art stays static; the renderer only redraws dirty regions.

## One app (hard rule)
The user downloads ONE thing, runs ONE app (tray icon), installs nothing else.
- **LibreHardwareMonitor** (MPL-2.0) ships *inside* PanelForge: its library in
  a tiny hidden helper that PanelForge extracts, starts and stops itself, or
  native Rust if that proves simpler. The user never installs or opens LHM.
  Include its license notice.
- **FPS** ships inside too: either native ETW in Rust (e.g. `ferrisetw`) or
  the PresentMon console exe (MIT) bundled and run hidden. No separate install.
- **HWiNFO** can't be bundled (its license forbids it): optional bonus only.
  If the user already runs HWiNFO with shared memory on, use it for extras;
  never required, never prompted.
- Needs admin for CPU temps and FPS: the installer asks once (UAC) and sets
  autostart with highest privileges (scheduled task at logon). No more prompts.
- Release = one installer (and a portable zip) containing everything.

## Light (hard budgets, measured and reported every release)
- Download < 15 MB. Idle RAM (all processes) < 60 MB. CPU < 1 % at 1 fps
  stats with no animation, on a 5600X-class CPU.
- No runtime to install: no .NET 8, no Python, no browser, no VC++ redist
  (static CRT). If the LHM helper is .NET, target **.NET Framework 4.8**
  (built into Windows 10/11), never a newer .NET that needs installing.
- Poll each sensor only if the active theme uses its key (no FPS capture
  unless the theme shows `fps`; no HWiNFO read unless needed).
- Render only on change; send only dirty rects; sleep between ticks.

## One-click install
- One `PanelForge-Setup.exe`: one click, one UAC prompt, no wizard pages.
  It installs, sets autostart, finds the screen, picks a default theme that
  fits the screen size, and starts. Uninstall removes everything incl. the
  scheduled task.
- Portable zip for people who don't want an installer.
- Later: `winget install PanelForge`. Code signing via SignPath's free
  open-source program (avoids the SmartScreen warning); no paid certificates.

## Zero-config hardware detection (user never searches for anything)
- **Screen:** first run finds the USB screen by VID/PID/serial, picks model,
  size and COM port itself. No port picker unless two screens are found.
- **Sensors:** each source picks the right sensor for every canonical key by
  itself: CPU temp = Tctl/Tdie (AMD) or Package (Intel); main GPU = the
  discrete one (most VRAM) over integrated; `disk.c` = system drive; `net.*` =
  the active adapter with the default route; fans named from the board.
  A theme written with canonical keys works on any PC unchanged.
- **Hardware names as text:** `cpu.name gpu.name ram.name` (e.g. "32GB DDR4")
  `board.name disk.c.name net.name`, usable as `{{cpu.name}}` in themes.
  `Reading` gets `pub text: Option<String>` for these (value = 0.0).
- `panelforge --detect` prints the screen found and every key with its value
  and which source/sensor it came from, so users and AIs can see what exists.
- Overrides are optional, in config.toml (`[sensors] cpu.temp = "lhm:/amdcpu/0/temperature/2"`).

## Screen on/off
- `Panel::set_power(on: bool)` (default impl: brightness 0 / restore). Drivers
  use the screen's real off command where the protocol has one.
- Tray: "Screen off / on" toggle. While off, nothing is rendered or sent and
  sensors that only the theme needs aren't polled (near-zero CPU).
- Automatic, each switchable in config/tray: off when Windows locks, when the
  monitors go to sleep and on PC sleep; back on with them. On Quit and on
  shutdown the screen is turned off instead of freezing on the last frame.

## Behaviour
- Config: `%APPDATA%\PanelForge\config.toml` (panel type, port/auto, theme,
  brightness, orientation, sources on/off). `panelforge --list-panels`,
  `--theme <dir>`, `--window` (preview on desktop), `--once out.png`
  (render one frame to PNG: used by AIs to check their work).
- Auto-detect USB screens by VID/PID/serial like turing-smart-screen-python.
- Only one app may own the COM port: if open fails, say AIDA64/InfoPanel/vendor
  app may hold it.

## Rules for every session
- Never kill processes by image name; only stop a PID you started yourself.
- No paid tools/APIs. Free installs OK; say what you installed.
- Don't commit or switch branches: the coordinator chat reviews and commits.
- Hand bulky drafting to the owner's helpers (Codex CLI / Ollama) when it
  saves Claude usage; check their output.
- End with a short report: what works, how to run it, what's untested, any
  proposed changes to `crates/core` or this spec.
