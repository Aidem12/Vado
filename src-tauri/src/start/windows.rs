//! What the program asks of Windows: starting with the session. Vado runs as administrator, and Windows does not start those
//! from the usual list: it has to be a scheduled task.
use std::io;
use std::os::windows::process::CommandExt;
use std::process::Command;
use tauri::AppHandle;
use vado::service::log;
use vado::session::Hands;

const TASK: &str = "Vado";
const NO_WINDOW: u32 = 0x0800_0000;

pub fn able() -> bool {
    true
}

pub fn allow() -> Result<(), String> {
    Ok(())
}

/// Windows is only the one that drives.
pub fn hands() -> io::Result<Box<dyn Hands>> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn kind() -> &'static str {
    "windows"
}

fn schtasks(args: &[&str]) -> io::Result<bool> {
    let program = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("System32\\schtasks.exe");
    Ok(Command::new(program).args(args).creation_flags(NO_WINDOW).output()?.status.success())
}

fn safe(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The options of the command line would not let it start on battery.
fn enable() -> io::Result<bool> {
    let program = std::env::current_exe()?;
    let user = format!("{}\\{}", std::env::var("USERDOMAIN").unwrap_or_default(), std::env::var("USERNAME").unwrap_or_default());
    let task = format!(r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{program}</Command><Arguments>--hidden</Arguments></Exec></Actions>
</Task>"#, user = safe(&user), program = safe(&program.to_string_lossy()));
    let file = std::env::temp_dir().join(format!("vado-task-{}.xml", std::process::id()));
    let data: Vec<u8> = [0xfeff].into_iter().chain(task.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    std::fs::write(&file, data)?;
    let result = schtasks(&["/Create", "/TN", TASK, "/XML", &file.to_string_lossy(), "/F"]);
    let _ = std::fs::remove_file(file);
    result
}

pub fn with_the_system(_: &AppHandle, on: Option<bool>) -> bool {
    let result = match on {
        Some(true) => enable(),
        Some(false) => schtasks(&["/Delete", "/TN", TASK, "/F"]),
        None => Ok(true),
    };
    if !matches!(result, Ok(true)) {
        log(format_args!("starting with Windows: {result:?}"));
    }
    schtasks(&["/Query", "/TN", TASK]).unwrap_or(false)
}
