<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/svg/panelforge-lockup-on-dark.svg">
    <img alt="PanelForge" src="branding/svg/panelforge-lockup-on-light.svg" width="420">
  </picture>
</h1>

Live hardware stats on small USB smart screens (Turing / TURZX, XuanFang, Kipye, WeAct)
or in a window on any monitor. Themes are plain SVG files, so you can design one with
any AI chatbot, Inkscape or a text editor.

<!-- Screenshot: replace with a photo of a screen running a theme -->
![PanelForge on a 3.5" screen](docs/screenshots/all-animated.png)

- **One app.** One small Windows program with a tray icon. The sensor library and the FPS
  counter are built in, so you never install or open anything else.
- **Light.** About 4 MB of program, about 26 MB of RAM and under 1 % CPU on a Ryzen 5 5600X.
  No .NET 8, no Python, no browser, no Visual C++ runtime.
- **Zero setup.** It finds your screen, picks a theme that fits it, and picks the right CPU,
  GPU, disk and network sensors by itself.

## Install

1. Download **`PanelForge-Setup.exe`** from the [latest release](../../releases/latest).
2. Run it and click **Yes** on the one Windows prompt.

That's it. It installs to Program Files, starts at every logon (with the admin rights CPU
temperatures need, without asking again) and starts right away on your screen with a theme
that fits its size. Nothing to configure: change the theme later from the tray icon if you like.
It also installs the PawnIO hardware driver if it isn't there yet (LibreHardwareMonitor
uses it for CPU temperatures and fans).

Rather not use an installer? Take **`PanelForge-portable.zip`**: unzip it and run
`panelforge.exe`. Its `README.txt` covers the driver and autostart.

**Uninstall:** Windows Settings > Apps > Installed apps > PanelForge. It removes the logon
task, the program and its settings, and asks whether to keep themes you made.

> Windows may say "Windows protected your PC" until the releases are code-signed:
> click **More info > Run anyway**.

Only one program can talk to a USB screen at a time: close AIDA64, the vendor app or
similar tools before starting PanelForge.

## Supported screens

PanelForge finds the screen by itself. Set `panel =` in `config.toml` only if you want to force one.
The drivers follow [turing-smart-screen-python](https://github.com/mathoudebine/turing-smart-screen-python).
Only the Turing 3.5" rev A has been tested on a real screen so far: if you own one of the others,
please try it and [open an issue](../../issues) with what you see.

| Screen | Size (px) | `panel =` | Status |
|---|---|---|---|
| Turing Smart Screen 3.5" (rev A), also UsbPCMonitor 3.5" / 5" | 320 x 480 (5": 480 x 800) | `turing-a` | **Tested on hardware** |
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
| Any monitor (window mode, `panelforge --window`) | any | `window` | Works |

Sizes are portrait; every screen works in all four orientations. A theme must match the screen's size.

**Screen off:** the screen switches off when you quit PanelForge or shut down, and (each one optional in
the tray menu) when Windows is locked, the monitors sleep or the PC sleeps. It comes back on by itself.
Screens with a real off command (Turing rev A and rev C, WeAct) switch fully off; the others go to
brightness 0.

## Sensors

From the built-in [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)
library, with [HWiNFO](https://www.hwinfo.com/) as an optional extra if you already run it
with shared memory on, and FPS from Intel [PresentMon](https://github.com/GameTechDev/PresentMon):

| Group | Keys |
|---|---|
| CPU | temperature, load, clock, power, fan, voltage, per-core load, name |
| GPU | temperature, hotspot, load, clock, memory clock, power, fan, voltage, VRAM used / total / load, name |
| RAM | used, total, load, name |
| Disks | used, free, load, temperature, read / write speed, name (any drive letter) |
| Network | download, upload, adapter name |
| Games | FPS and 1 % low |
| Other | board fans, mainboard name, time, date, day, uptime |

Run `panelforge --detect` to see every sensor on your PC, its value and where it comes from.

## Make a theme with any AI

A theme is one `theme.svg` plus a short `theme.toml`. Text like `{{cpu.temp}}` shows a
live value; attributes like `data-bind="cpu.load" data-kind="arc"` turn shapes into gauges,
bars, needles, graphs and LED strips.

1. Give your AI the guide: [`docs/THEME-GUIDE-FOR-AI.md`](docs/THEME-GUIDE-FOR-AI.md).
2. Describe the look you want and your screen size.
3. Check it in the browser preview (`tools/preview/index.html`), or render one frame with
   live values: `panelforge --theme <folder> --once out.png`.

Put your own theme folders in `%APPDATA%\PanelForge\themes`; they show up in the tray menu
next to the bundled ones (and the uninstaller offers to keep them).

The example themes in [`themes/`](themes/) show what's possible: gradients, glow, hatching,
needles, segmented bars, per-core graphs and slow retro moving backgrounds.

## Command line

```
panelforge                  run with the settings in %APPDATA%\PanelForge\config.toml
panelforge --window         show the theme in a desktop window
panelforge --theme <dir>    use this theme folder
panelforge --once out.png   render one frame to a PNG and exit
panelforge --detect         list the screen found and every sensor
panelforge --list-panels    list connected screens
```

## Build from source

Needs Rust (stable, MSVC), the .NET SDK 8+ (only to fetch the LibreHardwareMonitor NuGet
package) and Inno Setup 6.

```
cargo test --workspace
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

This builds everything into `dist\`: the `PanelForge` folder, `PanelForge-portable.zip` and
`PanelForge-Setup.exe`, and prints their sizes. Pushing a `v*` tag does the same on GitHub
Actions and attaches the files to a release.

## Credits

- [turing-smart-screen-python](https://github.com/mathoudebine/turing-smart-screen-python)
  by mathoudebine (GPL-3.0): the reference for the USB screen protocols.
- [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) (MPL-2.0):
  the sensor library inside PanelForge.
- [PresentMon](https://github.com/GameTechDev/PresentMon) by Intel (MIT): the FPS counter.
- [PawnIO](https://pawnio.eu/) by namazso (GPL-2.0-or-later): the hardware access driver.

Full list in [`THIRD-PARTY-NOTICES`](THIRD-PARTY-NOTICES).

## Licence

PanelForge is free software under the [GNU General Public License v3.0 or later](LICENSE).
