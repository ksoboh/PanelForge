PanelForge (portable)
=====================

1. Unzip this folder anywhere you like (e.g. Documents\PanelForge).
2. Once, for CPU temperatures and fans: run PawnIO_setup.exe (the hardware driver
   LibreHardwareMonitor needs). Skip it if PawnIO is already installed.
3. Start panelforge.exe. It finds your USB screen and picks a theme that fits.
   Run it as administrator for CPU temperatures, fans and FPS.

Start at logon with admin rights (no UAC prompt each time), from an admin terminal:
   panelforge.exe --install-task
Remove that again:
   panelforge.exe --uninstall-task

Settings: %APPDATA%\PanelForge\config.toml
Preview a theme on your desktop: panelforge.exe --window
See every sensor it found:        panelforge.exe --detect

Rather have it all done for you? Use PanelForge-Setup.exe instead.
Licences: LICENSE (GPL-3.0), THIRD-PARTY-NOTICES and the licenses folder.
