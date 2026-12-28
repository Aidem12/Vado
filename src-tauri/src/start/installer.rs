//! The window that installs Vado on Linux, or takes it out. It is the same program, opened from a file that is not the installed one.
use gio::glib::prelude::*;
use gio::prelude::FileExt;
use serde_json::{json, Value};
use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use vado::install::{Installer, Offer};
use vado::system;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// What the plugin of a single instance has on D-Bus, also in the versions before this one.
const NAME: &str = "io.github.aidem12.vado.SingleInstance";

pub struct Job {
    installer: Installer,
    /// The AppImage that is open.
    source: PathBuf,
    uninstalls: bool,
    /// How much is copied, in thousandths.
    done: AtomicU32,
}

/// What to do instead of opening Vado, if anything. Only an AppImage can be installed.
pub fn job() -> Option<Job> {
    let source = PathBuf::from(std::env::var_os("APPIMAGE")?);
    // Another AppImage can have opened this program, which is then not in one.
    if !std::env::current_exe().ok()?.starts_with(std::env::var_os("APPDIR")?) || !source.is_file() {
        return None;
    }
    let installer = Installer::new(&gio::glib::home_dir(), &gio::glib::user_data_dir(), &gio::glib::user_config_dir());
    let asked = |what: &str| std::env::args().any(|arg| arg == what);
    let installed = is(&source, &installer.app());
    let uninstalls = installed && asked("--uninstall");
    // Starting with the computer, it never asks anything.
    (uninstalls || !installed && !asked("--hidden") && !asked("--portable")).then(|| Job { installer, source, uninstalls, done: AtomicU32::new(0) })
}

/// Whether the installed one is what is open.
pub fn installed() -> bool {
    let installer = Installer::new(&gio::glib::home_dir(), &gio::glib::user_data_dir(), &gio::glib::user_config_dir());
    std::env::var_os("APPIMAGE").is_some_and(|source| is(Path::new(&source), &installer.app()))
}

fn is(one: &Path, other: &Path) -> bool {
    one.canonicalize().ok().zip(other.canonicalize().ok()).is_some_and(|(one, other)| one == other)
}

/// The process of the Vado that is open.
fn running() -> Option<i32> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let answer = bus.call_sync(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetConnectionUnixProcessID", Some(&(NAME,).to_variant()), None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE).ok()?;
    let id = answer.get::<(u32,)>()?.0 as i32;
    let program = std::fs::read_link(format!("/proc/{id}/exe")).ok()?;
    program.file_name()?.to_string_lossy().starts_with("vado-app").then_some(id)
}

fn until(limit: Duration, ready: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !ready() {
        if start.elapsed() > limit {
            return false;
        }
        sleep(Duration::from_millis(100));
    }
    true
}

/// Linux lets go of the virtual keyboard and mouse by itself when their program ends.
fn close_the_open_one() -> Result<(), String> {
    let Some(id) = running() else { return Ok(()) };
    unsafe { libc::kill(id, libc::SIGTERM) };
    if until(Duration::from_secs(5), || running() != Some(id)) { Ok(()) } else { Err("still_open".into()) }
}

/// Opens an AppImage without anything of this one, and on its own when this one ends.
fn open(app: &Path, args: &[&str]) -> io::Result<()> {
    let mut command = Command::new(app);
    command.args(args).current_dir(gio::glib::home_dir()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    let here: OsString = std::env::var_os("APPDIR").unwrap_or_default();
    let here = here.to_string_lossy();
    for (name, value) in std::env::vars_os() {
        let value = value.to_string_lossy();
        if here.is_empty() || !value.contains(&*here) {
            continue;
        }
        let rest: Vec<_> = value.split(':').filter(|part| !part.is_empty() && !part.starts_with(&*here)).collect();
        if rest.is_empty() { command.env_remove(name) } else { command.env(name, rest.join(":")) };
    }
    for name in ["APPIMAGE", "ARGV0", "OWD", "GTK_THEME"] {
        command.env_remove(name);
    }
    // This AppImage stays mounted while anyone has the pipe that it gave to this program.
    unsafe { command.pre_exec(|| { libc::syscall(libc::SYS_close_range, 3, u32::MAX, libc::CLOSE_RANGE_CLOEXEC); Ok(()) }) };
    command.spawn().map(|_| ())
}

fn failed(error: io::Error) -> String {
    match error.raw_os_error() {
        Some(libc::ENOSPC | libc::EDQUOT) => "no_room".into(),
        _ => error.to_string(),
    }
}

#[tauri::command(async)]
fn job_state(job: State<Job>) -> Value {
    let offer = if job.uninstalls { Offer::Same } else { job.installer.offer(&job.source, VERSION) };
    json!({ "uninstalls": job.uninstalls, "offer": offer.code(), "version": VERSION, "installed": job.installer.installed(), "open": running().is_some() })
}

#[tauri::command(async)]
fn job_done(job: State<Job>) -> f32 {
    job.done.load(Relaxed) as f32 / 1000.0
}

/// Installs it, opens it and closes this window. `trash`: also puts the file that was downloaded there.
#[tauri::command(async)]
fn install(app: AppHandle, job: State<Job>, trash: bool) -> Result<(), String> {
    job.installer.install(&job.source, VERSION, |done| job.done.store((done * 1000.0) as u32, Relaxed)).map_err(failed)?;
    close_the_open_one()?;
    open(&job.installer.app(), &[]).map_err(failed)?;
    if !until(Duration::from_secs(20), || running().is_some()) {
        return Err("not_opened".into());
    }
    if trash {
        gio::File::for_path(&job.source).trash(gio::Cancellable::NONE).map_err(|_| "not_in_trash")?;
    }
    app.exit(0);
    Ok(())
}

/// Opens it from where it is.
#[tauri::command(async)]
fn portable(app: AppHandle, job: State<Job>) -> Result<(), String> {
    open(&job.source, &["--portable"]).map_err(failed)?;
    app.exit(0);
    Ok(())
}

#[tauri::command(async)]
fn uninstall(job: State<Job>) -> Result<(), String> {
    close_the_open_one()?;
    job.installer.uninstall().map_err(failed)
}

#[tauri::command(async)]
fn close(app: AppHandle) {
    app.exit(0)
}

pub fn run(job: Job, context: tauri::Context) {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::Builder::new().dbus_id("io.github.aidem12.vado.installer").callback(|app, _, _| if let Some(window) = app.get_webview_window("main") { let _ = window.set_focus(); }).build())
        .manage(job)
        .invoke_handler(tauri::generate_handler![job_state, job_done, install, portable, uninstall, close])
        .setup(|app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default()).title("Vado").initialization_script(format!("window.vadoInstaller = true; window.vadoSpanish = {}", system::in_spanish())).inner_size(420.0, 480.0).min_inner_size(360.0, 420.0)
                .theme(Some(tauri::Theme::Dark)).background_color(tauri::window::Color(11, 11, 13, 255)).center().build()?;
            Ok(())
        })
        .run(context)
        .expect("the installer could not start");
}
