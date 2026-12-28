//! Connects the window and the tray with the service. The window only exists while it is open.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::{json, Value};
#[cfg(debug_assertions)]
use std::path::PathBuf;
use std::sync::Arc;
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, Wry};
use vado::service::{log, start_log, Role, Service, Settings};
use vado::{network, system};

#[cfg_attr(windows, path = "start/windows.rs")]
#[cfg_attr(target_os = "linux", path = "start/linux.rs")]
mod start;
#[cfg(target_os = "linux")]
#[path = "start/installer.rs"]
mod installer;

type Vado<'a> = State<'a, Arc<Service>>;
type Answer<T> = Result<T, String>;
struct Pause(CheckMenuItem<Wry>);

fn code(error: vado::wire::Error) -> String {
    error.code().into()
}

#[tauri::command(async)]
fn state(vado: Vado) -> Value {
    let mut state = vado.state();
    state["able"] = json!(start::able());
    state
}

#[tauri::command(async)]
fn start_linking(vado: Vado) {
    vado.start_linking()
}

#[tauri::command(async)]
fn search(vado: Vado) {
    vado.search()
}

#[tauri::command(async)]
fn pick(vado: Vado, id: &str) -> Answer<()> {
    vado.pick(id).map_err(code)
}

#[tauri::command(async)]
fn pair_with(vado: Vado, address: String) -> Answer<()> {
    vado.pair_with(address, vado.port).map_err(code)
}

#[tauri::command(async)]
fn answer_linking(vado: Vado, accepted: bool) {
    vado.answer_linking(accepted)
}

#[tauri::command(async)]
fn stop_linking(vado: Vado) {
    vado.stop_linking()
}

#[tauri::command(async)]
fn prepare(vado: Vado, peer: &str) -> Answer<()> {
    vado.prepare(peer).map_err(code)
}

#[tauri::command(async)]
fn choose(vado: Vado, peer: &str, way: &str) -> Answer<()> {
    vado.choose(peer, way).map_err(code)
}

#[tauri::command(async)]
fn forget(vado: Vado, peer: &str) {
    vado.forget(peer)
}

#[tauri::command(async)]
fn place(vado: Vado, side: &str) -> Answer<()> {
    vado.place(side).map_err(code)
}

#[tauri::command(async)]
fn edge(vado: Vado, edge: &str) -> Answer<()> {
    vado.set_edge(edge).map_err(code)
}

#[tauri::command(async)]
fn share(vado: Vado, on: bool) -> Answer<()> {
    vado.share(on).map_err(code)
}

#[tauri::command(async)]
fn speed(vado: Vado, speed: u32) -> Answer<()> {
    vado.set_speed(speed).map_err(code)
}

#[tauri::command(async)]
fn pause(vado: Vado, item: State<Pause>, on: bool) {
    vado.desk.pause(on);
    let _ = item.0.set_checked(on);
}

/// Lets the person of this computer make the virtual keyboard and mouse. The system asks for the password.
#[tauri::command(async)]
fn allow() -> Answer<()> {
    start::allow()
}

/// Whether Vado starts with the computer; `on` changes it.
#[tauri::command(async)]
fn autostart(app: AppHandle, on: Option<bool>) -> bool {
    start::with_the_system(&app, on)
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let result = WebviewWindowBuilder::new(app, "main", WebviewUrl::default()).title("Vado").initialization_script(format!("window.vadoSpanish = {}", system::in_spanish())).inner_size(440.0, 720.0).min_inner_size(360.0, 480.0)
        .theme(Some(tauri::Theme::Dark)).background_color(tauri::window::Color(11, 11, 13, 255)).center().build();
    if let Err(error) = result {
        log(format_args!("window: {error}"));
    }
}

/// Files that take long to come: whoever waits for them may not have the window open.
fn tell(app: &AppHandle, what: &str, count: usize, size: u64) {
    use tauri_plugin_notification::NotificationExt;
    let spanish = system::in_spanish();
    let one = |spanish_text: &str, text: &str| (if spanish { spanish_text } else { text }).to_string();
    let (title, body) = match what {
        "coming" => (one("Recibiendo archivos", "Receiving files"), format!("{count} · {} MB", size.div_ceil(1_000_000))),
        "ready" => (one("Archivos listos", "Files ready"), one("Ya puedes pegarlos.", "You can paste them now.")),
        "files_too_large" => (one("Es demasiado para pasarlo", "Too much to go over"), one("Hasta 2 GB y 10 000 archivos.", "Up to 2 GB and 10,000 files.")),
        _ => (one("No se pudieron pasar los archivos", "The files could not go over"), one("Cópialos de nuevo.", "Copy them again.")),
    };
    if let Err(error) = app.notification().builder().title(title).body(body).show() {
        log(format_args!("notification: {error}"));
    }
}

/// While testing, VADO_TEST says another folder and only this computer is used.
fn settings(app: &AppHandle) -> tauri::Result<Settings> {
    #[allow(unused_mut)]
    let mut settings = Settings {
        name: system::computer_name().unwrap_or_else(|| "PC".into()), kind: start::kind(), role: if cfg!(windows) { Role::Drives } else { Role::Obeys },
        folder: app.path().app_local_data_dir()?.join("vado"), port: network::PORT, host: None, bluetooth: true, hands: Box::new(start::hands), size: Box::new({ let app = app.clone(); move || desktop(&app) }), board: Box::new(vado::clipboard::Own::open), tell: Box::new({ let app = app.clone(); move |what, count, size| tell(&app, what, count, size) }),
    };
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os("VADO_TEST").map(PathBuf::from) {
        (settings.folder, settings.port, settings.host, settings.bluetooth) = (folder, 48700, Some("127.0.0.1"), false);
    }
    Ok(settings)
}

/// The size of all the monitors together, in pixels.
fn desktop(app: &AppHandle) -> (u16, u16) {
    let all = app.available_monitors().unwrap_or_default();
    let ends = |start: fn(&tauri::Monitor) -> i32, size: fn(&tauri::Monitor) -> u32| {
        let first = all.iter().map(start).min()?;
        let last = all.iter().map(|one| start(one) + size(one) as i32).max()?;
        u16::try_from(last - first).ok().filter(|&size| size > 1)
    };
    ends(|one| one.position().x, |one| one.size().width).zip(ends(|one| one.position().y, |one| one.size().height)).unwrap_or((1280, 800))
}

fn main() {
    // With some graphics cards the window stays blank without this.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    let context = tauri::generate_context!();
    #[cfg(target_os = "linux")]
    if let Some(job) = installer::job() {
        return installer::run(job, context);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .invoke_handler(tauri::generate_handler![
            state, start_linking, search, pick, pair_with, answer_linking, stop_linking, prepare, choose, forget, place, edge, share, speed, pause, allow, autostart
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = settings(&handle)?;
            start_log(&settings.folder);
            let service = Service::new(settings)?;
            app.manage(service.clone());
            service.start();
            #[cfg(windows)]
            vado::capture::start(service.desk.clone());

            let (open, pause, quit) = if system::in_spanish() { ("Abrir Vado", "En pausa", "Salir") } else { ("Open Vado", "Paused", "Quit") };
            let paused = CheckMenuItem::with_id(app, "pause", pause, cfg!(windows), false, None::<&str>)?;
            app.manage(Pause(paused.clone()));
            let menu = Menu::with_items(app, &[&MenuItem::with_id(app, "open", open, true, None::<&str>)?, &paused, &MenuItem::with_id(app, "quit", quit, true, None::<&str>)?])?;
            TrayIconBuilder::new().icon(app.default_window_icon().ok_or("no icon")?.clone()).tooltip("Vado").menu(&menu).show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id().as_ref() {
                    "quit" => app.exit(0),
                    "pause" => service.desk.pause(paused.is_checked().unwrap_or(false)),
                    _ => show(app),
                })
                .on_tray_icon_event(|tray, event| if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event { show(tray.app_handle()) })
                .build(app)?;
            // What starts with the computer may still be the file that was used before installing it.
            #[cfg(target_os = "linux")]
            if installer::installed() && start::with_the_system(&handle, None) {
                start::with_the_system(&handle, Some(true));
            }
            if !std::env::args().any(|arg| arg == "--hidden") {
                show(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| if let tauri::WindowEvent::Destroyed = event { window.state::<Arc<Service>>().stop_linking() })
        .build(context)
        .expect("Vado could not start")
        // Closing the window leaves Vado in the tray, working.
        .run(|_, event| if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event { api.prevent_exit() });
}
