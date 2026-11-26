//! `panelforge.com`: console front for the windowless panelforge.exe (same trick as
//! Visual Studio's devenv.com). Terminals run `panelforge` as the .com first (PATHEXT), so
//! they wait for CLI commands and show their output; the tray, Explorer and the logon task
//! use panelforge.exe directly. Ship this binary (panelforge-console.exe) renamed to
//! panelforge.com next to panelforge.exe.

fn main() {
    let exe = std::env::current_exe().map(|p| p.with_file_name("panelforge.exe"));
    // std handles are inherited, so panelforge.exe writes straight into this console
    let code = match exe.and_then(|e| std::process::Command::new(e).args(std::env::args_os().skip(1)).status()) {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("panelforge: cannot start panelforge.exe next to this file: {e}");
            1
        }
    };
    std::process::exit(code);
}
