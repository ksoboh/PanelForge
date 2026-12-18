<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/svg/panelforge-lockup-on-dark.svg">
    <img alt="PanelForge" src="branding/svg/panelforge-lockup-on-light.svg" width="420">
  </picture>
</p>

<p align="center">
  <b>Live hardware stats on small USB smart screens, with themes any AI can design.</b>
</p>

<p align="center">
  <a href="LICENSE"><img alt="Code licence: GPL-3.0" src="https://img.shields.io/badge/code-GPL--3.0-3DFF7A?style=flat-square"></a>
  <a href="LICENSE-ASSETS.md"><img alt="Art licence: CC BY-NC-SA 4.0" src="https://img.shields.io/badge/art-CC%20BY--NC--SA%204.0-3DFF7A?style=flat-square"></a>
  <a href="https://github.com/ksoboh/PanelForge/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/ksoboh/PanelForge?style=flat-square&color=3DFF7A"></a>
  <a href="https://github.com/ksoboh/PanelForge/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/ksoboh/PanelForge/ci.yml?branch=main&style=flat-square&label=CI"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0E0E12?style=flat-square">
</p>

<p align="center">
  <img alt="The Skull Stare Red theme on a 3.5 inch screen: a grey lattice skull staring at you, its eyes glowing and pulsing red" src="docs/screenshots/skull-stare-red.gif" width="320">
</p>

<p align="center">
  <a href="https://github.com/ksoboh/PanelForge/releases/latest"><b>Download PanelForge-Setup.exe</b></a>
  &nbsp;·&nbsp; one click, about 11 MB, nothing else to install
</p>

## Why PanelForge

- **One-click install.** One setup file, one Windows prompt, done. It starts at every logon.
- **Nothing else to install.** The sensor library, the FPS counter and the hardware driver come inside. No .NET 8, no Python, no browser, no Visual C++ runtime.
- **Finds everything itself.** Your screen, its size, the right CPU, GPU, disk and network sensors, and a theme that fits.
- **FPS in games**, plus temperatures, loads, clocks, fans, power, VRAM, disks and network.
- **Screen off** when Windows locks, the monitors sleep or the PC sleeps; back on by itself.
- **Tiny.** About 11 MB to download, about 20 MB of RAM in Task Manager, under 1 % CPU.
- **Made for AI.** Themes are plain SVG, so any AI can make you a new one in a minute.

## Themes

<table>
  <tr>
    <td align="center"><img src="docs/screenshots/moderno-nero-xl.gif" width="160" alt="Moderno Nero XL theme"><br><b>Moderno Nero XL</b><br><sub>big numbers, slow snow</sub></td>
    <td align="center"><img src="docs/screenshots/moderno-nero.gif" width="160" alt="Moderno Nero theme"><br><b>Moderno Nero</b><br><sub>everything at a glance, snow</sub></td>
    <td align="center"><img src="docs/screenshots/dash-green.gif" width="160" alt="Dash Green theme"><br><b>Dash Green</b><br><sub>car-dash gauges, glow pulse</sub></td>
    <td align="center"><img src="docs/screenshots/hud-yellow.gif" width="160" alt="HUD Yellow theme"><br><b>HUD Yellow</b><br><sub>angled HUD panels, spinning gem</sub></td>
    <td align="center"><img src="docs/screenshots/skull-stare-red.gif" width="160" alt="Skull Stare Red theme"><br><b>Skull Stare Red</b><br><sub>a lattice skull with pulsing red eyes<br>(non-commercial, not GPL: <a href="themes/skull-stare-red/LICENSE.txt">licence</a>)</sub></td>
  </tr>
</table>

**Slow retro moving backgrounds**, on purpose: a soft glow, falling snow, a turning gem, a skull's
glowing eyes. They run at a few frames per second so the stats always stay live, even over a slow USB
link. Turn them off in `config.toml` (`animation = false`) and the theme still looks right.

## Made for AI: describe it, get a theme

A theme is just **one SVG file and a tiny TOML file**. Text like `{{cpu.temp}}` becomes a live
value; attributes like `data-bind="cpu.load" data-kind="arc"` turn shapes into gauges, bars,
needles, graphs and LED strips. So you can ask **any AI** (Claude, ChatGPT, Gemini, a local model)
to make one to your taste.

**1. Give it the guide and your idea.** Attach [`docs/THEME-GUIDE-FOR-AI.md`](docs/THEME-GUIDE-FOR-AI.md)
(or paste it), then:

```text
Using the attached PanelForge theme guide, make me a theme for a 320 x 480 portrait screen.
Style: dark synthwave, purple and cyan neon, a slow glow.
Show: CPU temperature as a big gauge with a needle, GPU temperature as an arc, CPU and GPU
load as segmented LED bars, RAM used, FPS, and the time.
Give me theme.toml and theme.svg, follow every rule in the guide, and list the sensor keys you used.
```

**2. Save it** as a folder in `%APPDATA%\PanelForge\themes\` (for example `my-synthwave\`
with `theme.toml` and `theme.svg`). It shows up in the tray menu.

**3. Check it, and loop until it's right.**

```powershell
panelforge --theme my-synthwave --once check.png
```

Show `check.png` to the AI and ask for fixes. Or open `tools/preview/index.html` in a browser,
pick the folder, and drag the slider from 0 to 100 % to see every gauge move.

**Your theme is yours.** Share it, sell it, licence it however you like. Only pieces copied from
PanelForge (its icons or bundled themes) stay under PanelForge's art licence; see
[`LICENSE-ASSETS.md`](LICENSE-ASSETS.md#themes-you-make-are-yours).

## Install

1. Download **`PanelForge-Setup.exe`** from the [latest release](https://github.com/ksoboh/PanelForge/releases/latest).
2. Run it and click **Yes** on the one Windows prompt.

It installs to Program Files, starts at every logon (with the admin rights CPU temperatures
need, without asking again) and starts right away with a theme that fits your screen. It also
installs the [PawnIO](https://pawnio.eu/) hardware driver if it isn't there yet.

- **Portable:** take `PanelForge-portable.zip`, unzip, run `panelforge.exe` (its `README.txt` explains the driver and autostart).
- **Uninstall:** Settings > Apps > Installed apps > PanelForge. It removes everything and asks whether to keep the themes you made.
- **"Windows protected your PC"?** Releases aren't code-signed yet: click **More info > Run anyway**.
- **Screen stays dark?** Only one program can use a USB screen at a time: close AIDA64, the vendor app or similar tools.

## Supported screens

<p align="center">
  <img src="docs/screenshots/supported-screens.svg" width="100%" alt="Every supported screen drawn to scale: Turing 12.3, 9.2, 8.8, 8.0, 5.2, 5 and 4.6 inch bars and panels, the 3.5 inch screens (Turing rev A tested on hardware), 2.8 and 2.1 inch round screens and the WeAct 0.96 inch">
</p>

PanelForge finds the screen by itself. Only the Turing 3.5" rev A has been tested on a real
screen so far; the others follow the protocols of
[turing-smart-screen-python](https://github.com/mathoudebine/turing-smart-screen-python) and need
someone with the hardware to try them ([see below](#contributing)).

| Screen | Size (px) | `panel =` | Status |
|---|---|---|---|
| Turing Smart Screen 3.5" (rev A), also UsbPCMonitor 3.5" / 5" | 320 x 480 (5": 480 x 800) | `turing-a` | ✅ **Tested on hardware** |
| XuanFang 3.5" rev B / flagship | 320 x 480 | `turing-b` | Untested on hardware, community help wanted |
| Turing 2.1" round / 2.8" (rev C) | 480 x 480 | `turing-c-2.1` | Untested on hardware, community help wanted |
| Turing 5" (rev C) | 480 x 800 | `turing-c-5` | Untested on hardware, community help wanted |
| Turing 8.8" (rev C, older) | 480 x 1920 | `turing-c-8.8` | Untested on hardware, community help wanted |
| Kipye Qiye Smart Display 3.5" (rev D) | 320 x 480 | `turing-d` | Untested on hardware, community help wanted |
| Turing 2.8" round (USB, v1.x) | 480 x 480 | `turing-usb` | Untested on hardware, community help wanted |
| Turing 4.6" | 320 x 960 | `turing-usb` | Untested on hardware, community help wanted |
| Turing 5.2" | 720 x 1280 | `turing-usb` | Untested on hardware, community help wanted |
| Turing 8.0" | 800 x 1280 | `turing-usb` | Untested on hardware, community help wanted |
| Turing 8.8" (v1.x) | 480 x 1920 | `turing-usb` | Untested on hardware, community help wanted |
| Turing 9.2" | 462 x 1920 | `turing-usb` | Untested on hardware, community help wanted |
| Turing 12.3" | 720 x 1920 | `turing-usb` | Untested on hardware, community help wanted |
| WeAct Studio Display FS V1 3.5" | 320 x 480 | `weact-a` | Untested on hardware, community help wanted |
| WeAct Studio Display FS V1 0.96" | 80 x 160 | `weact-b` | Untested on hardware, community help wanted |
| Any monitor (window mode, `panelforge --window`) | any | `window` | ✅ Works |

Sizes are portrait; every screen works in all four orientations. Screens with a real off
command (Turing rev A and rev C, WeAct) switch fully off; the others dim to brightness 0.

## Sensors

From the built-in [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)
library, FPS from Intel [PresentMon](https://github.com/GameTechDev/PresentMon), and
[HWiNFO](https://www.hwinfo.com/) as an optional extra if you already run it with shared memory on.

| Group | Values |
|---|---|
| CPU | temperature, load, clock, power, fan, voltage, per-core load, name |
| GPU | temperature, hotspot, load, clock, memory clock, power, fan, voltage, VRAM used / total / load, name |
| RAM | used, total, load, name |
| Disks | used, free, load, temperature, read / write speed, name (any drive letter) |
| Network | download, upload, adapter name |
| Games | FPS and 1 % low |
| Other | board fans, mainboard name, time, date, day, uptime |

`panelforge --detect` lists every sensor on your PC, its value and where it comes from.

## RGB lights (optional)

If [OpenRGB](https://openrgb.org/) is installed, the tray gets an **RGB** menu with your saved
OpenRGB profiles. Pick one, and PanelForge runs OpenRGB once in the background to apply it.
OpenRGB then closes, so nothing extra keeps running. Also in the menu:

- **Default profile:** applied when PanelForge starts.
- **Lights off with screen:** switches to an "off" profile (default `2 Black`) whenever the screen turns off.
- **Use theme's RGB profile:** off by default. A theme can name a profile in `theme.toml` (`rgb_profile = "..."`).

Make your profiles in OpenRGB first. RAM lighting needs admin, which PanelForge has when it
starts from its logon task; a normal start hands over to that task by itself, with no prompt.
Each change takes about 2–3 seconds.

## Command line

```text
panelforge                  run in the tray with %APPDATA%\PanelForge\config.toml
panelforge --window         show the theme in a desktop window
panelforge --theme <dir>    use this theme (a folder, or a theme name)
panelforge --once out.png   render one frame to a PNG and exit
panelforge --record out.gif render a few seconds to a looping GIF (add --sample-data for demo values)
panelforge --detect         list the screen found and every sensor
panelforge --list-panels    list connected screens
```

## Contributing

**Own a screen other than the Turing 3.5" rev A?** You can help the most by trying it:

1. Install PanelForge, then run `panelforge --list-panels` and `panelforge --detect`.
2. [Open an issue](https://github.com/ksoboh/PanelForge/issues) with the screen's model, what the
   two commands printed, what the screen showed, and `%APPDATA%\PanelForge\panelforge.log`.

Themes are welcome too: open a pull request with your folder in `themes/` (original art and
fonts with a free licence only; bundled themes are shared under CC BY-NC-SA 4.0). Bug reports and fixes: issues and pull requests, as usual.

## Build from source

Needs Rust (stable, MSVC), the .NET SDK 8+ (only to fetch the LibreHardwareMonitor NuGet
package) and Inno Setup 6.

```powershell
cargo test --workspace
powershell -ExecutionPolicy Bypass -File scripts\package.ps1        # dist\: folder, zip, setup, sizes
powershell -ExecutionPolicy Bypass -File scripts\make-previews.ps1  # the theme GIFs above
```

Pushing a `v*` tag builds the same on GitHub Actions and attaches the files to a release.

## Credits

- [turing-smart-screen-python](https://github.com/mathoudebine/turing-smart-screen-python) by mathoudebine (GPL-3.0): the reference for the USB screen protocols.
- [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) (MPL-2.0): the sensor library inside PanelForge.
- [PresentMon](https://github.com/GameTechDev/PresentMon) by Intel (MIT): the FPS counter.
- [PawnIO](https://pawnio.eu/) by namazso (GPL-2.0-or-later): the hardware access driver.
- Skull Stare Red: rendered from the "Biggest skull" model on MakerWorld (author and link: TODO), used under its licence. The theme's frames are free to use and share but **non-commercial and not GPL**; the model itself isn't included. See [`themes/skull-stare-red/LICENSE.txt`](themes/skull-stare-red/LICENSE.txt).

Full list in [`THIRD-PARTY-NOTICES`](THIRD-PARTY-NOTICES).

## Licence

PanelForge is free. The **code** is [GPL-3.0-or-later](LICENSE); the **themes, icons and logo**
are [CC BY-NC-SA 4.0](LICENSE-ASSETS.md), so they may not be sold. Fonts keep their own free
licences, and Skull Stare Red has its own [non-commercial terms](themes/skull-stare-red/LICENSE.txt).
The name and logo: [`TRADEMARK.md`](TRADEMARK.md).
