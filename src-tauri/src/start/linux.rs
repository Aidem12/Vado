//! What the program asks of Linux: the virtual keyboard and mouse, and starting with the session.
use std::io::{self, Write};
use std::process::{Command, Stdio};
use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use vado::hands::{allowed, Virtual};
use vado::session::Hands;

/// The same that Steam brings for its controllers, so a Steam Deck already has it.
const RULE: &str = r#"KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput""#;
const FILE: &str = "/etc/udev/rules.d/60-vado.rules";

pub fn able() -> bool {
    allowed()
}

pub fn allow() -> Result<(), String> {
    let work = format!("cat > {FILE} && (modprobe uinput || true) && udevadm control --reload && udevadm trigger --action=add /dev/uinput");
    let ask = || -> io::Result<bool> {
        let mut command = Command::new("pkexec");
        command.args(["/bin/sh", "-c", &work]).stdin(Stdio::piped());
        // The libraries of the AppImage are not for the programs of the system.
        for name in ["LD_LIBRARY_PATH", "LD_PRELOAD", "GTK_PATH", "GIO_MODULE_DIR"] {
            command.env_remove(name);
        }
        let mut child = command.spawn()?;
        child.stdin.take().unwrap().write_all(format!("{RULE}\n").as_bytes())?;
        Ok(child.wait()?.success())
    };
    if ask().unwrap_or(false) { Ok(()) } else { Err("not_allowed".into()) }
}

pub fn hands() -> io::Result<Box<dyn Hands>> {
    Ok(Box::new(Virtual::new()?))
}

pub fn kind() -> &'static str {
    let system = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    if system.lines().any(|line| line.replace('"', "") == "ID=steamos") { "deck" } else { "linux" }
}

pub fn with_the_system(app: &AppHandle, on: Option<bool>) -> bool {
    let auto = app.autolaunch();
    let _ = match on {
        Some(true) => auto.enable(),
        Some(false) => auto.disable(),
        None => Ok(()),
    };
    auto.is_enabled().unwrap_or(false)
}
