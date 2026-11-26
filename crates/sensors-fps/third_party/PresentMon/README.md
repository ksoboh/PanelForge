# Bundled PresentMon (for the release package)

PanelForge ships Intel's PresentMon console app as `PresentMon.exe` next to `panelforge.exe`.
It is MIT-licensed (`LICENSE.txt` here, copy it into the release's third-party notices).

- Version: 2.6.0
- Source: https://github.com/GameTechDev/PresentMon/releases/download/v2.6.0/PresentMon-2.6.0-x64.exe
- SHA-256: `b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af`
- Size: 980,320 bytes. Static CRT; imports only Windows system DLLs (kernel32, advapi32, user32, shell32, tdh, ntdll), so no VC++ redist.

Release step: download the file above, check the SHA-256, rename to `PresentMon.exe`, put it beside `panelforge.exe`.
The exe is not committed to git.

Why bundle instead of native ETW (e.g. `ferrisetw`): PresentMon follows each frame through
the DXGI, D3D9 and kernel graphics (DxgKrnl/Win32k) events and handles every present
mode. That is how it covers Vulkan, OpenGL and flip/composed paths. A native rewrite
would be thousands of lines of state machine to match it. Intel maintains it, it is 1 MB,
and it only runs while a theme shows `fps`.
