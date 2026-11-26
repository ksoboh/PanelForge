//! Windows resources for panelforge.exe / panelforge.com: version info (SignPath needs it) and
//! `branding/panelforge.ico` as the exe icon (Explorer, taskbar, tray) when the file exists;
//! without it the tray draws a placeholder (app/src/tray.rs).
//! `PANELFORGE_ICO=<path>` overrides the icon location (used for testing).

use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico = std::env::var("PANELFORGE_ICO").map(PathBuf::from).unwrap_or_else(|_| manifest.join("../branding/panelforge.ico"));
    println!("cargo::rustc-check-cfg=cfg(has_ico)");
    println!("cargo:rerun-if-env-changed=PANELFORGE_ICO");
    println!("cargo:rerun-if-changed={}", manifest.join("../branding").display());
    println!("cargo:rerun-if-changed={}", ico.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    let n: Vec<u32> = v.split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    let (a, b, c) = (n[0], n.get(1).copied().unwrap_or(0), n.get(2).copied().unwrap_or(0));
    let mut rc = format!(
        r#"1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "PanelForge contributors"
      VALUE "FileDescription", "PanelForge: hardware stats on USB screens"
      VALUE "FileVersion", "{v}"
      VALUE "InternalName", "panelforge"
      VALUE "LegalCopyright", "Copyright (C) 2026 PanelForge contributors. GPL-3.0-or-later"
      VALUE "OriginalFilename", "panelforge.exe"
      VALUE "ProductName", "PanelForge"
      VALUE "ProductVersion", "{v}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    if ico.is_file() {
        let path = ico.canonicalize().unwrap_or(ico).display().to_string();
        let path = path.trim_start_matches(r"\\?\").replace('\\', "\\\\"); // rc.exe can't read \\?\ paths
        rc.push_str(&format!("1 ICON \"{path}\"\n"));
        println!("cargo:rustc-cfg=has_ico");
    }
    let file = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("panelforge.rc");
    std::fs::write(&file, rc).unwrap();
    embed_resource::compile(&file, embed_resource::NONE).manifest_optional().unwrap();
}
