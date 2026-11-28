//! The Tauri wiring: engine start-up, the event forwarder, commands, the main window, the tray icon and flyout.
//!
//! Window lifetime: the main window and the flyout are created when needed and destroyed when closed, so while
//! Pulse sits in the tray no webview (and no WebView2 process) exists. The engine, the tray icon and the pipe
//! server keep running.

use crate::bridge::{self, Bootstrap, HealthReport, Series, SeriesPoint, events};
use crate::desktop_state::{self, DesktopState};
use crate::flyout::{self, Action, Toggle};
use crate::placement::{self, MonitorInfo, Placement, Rect};
use crate::updates::UpdateStatus;
use crate::{Launch, diagnostics, legacy, registry, startup, toast, updates};
use pulse_engine::engine::HistoryReport;
use pulse_engine::platform::InstanceLock;
use pulse_engine::time::Timestamp;
use pulse_engine::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

const MAIN: &str = "main";
const FLYOUT: &str = "flyout";
const TRAY: &str = "pulse";
/// The confirmation style for ending a process. The owner has not chosen yet; "typed" keeps the 0.2.1 safety
/// level (force needs the exact name). The page also implements "two-step".
const CONFIRM_STYLE: &str = "typed";
const FLYOUT_WIDTH: f64 = 360.0;
const MAX_ALERTS: usize = 10;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Everything shared between commands, window events and the forwarder thread.
pub struct Core {
    root: PathBuf,
    engine: Mutex<Option<Arc<Engine>>>,
    instance: Mutex<Option<InstanceLock>>,
    blocked: Mutex<Option<String>>,
    series: Mutex<Series>,
    notices: Mutex<Vec<String>>,
    alerts: Mutex<Vec<Alert>>,
    desktop: Mutex<DesktopState>,
    toggle: Mutex<Toggle>,
    tray_rect: Mutex<Option<Rect>>,
    tray: Mutex<Option<TrayIcon>>,
    tooltip: Mutex<String>,
    pending_view: Mutex<Option<String>>,
    quitting: AtomicBool,
    update: Mutex<UpdateStatus>,
    pending_update: Mutex<Option<tauri_plugin_updater::Update>>,
}

type Shared<'a> = State<'a, Arc<Core>>;

impl Core {
    fn engine(&self) -> Result<Arc<Engine>, String> {
        lock(&self.engine).clone().ok_or_else(|| {
            lock(&self.blocked)
                .clone()
                .unwrap_or_else(|| "Pulse is still starting.".into())
        })
    }

    fn save_desktop(&self) {
        let state = lock(&self.desktop).clone();
        if let Err(e) = desktop_state::save(&self.root, &state) {
            resilience::error_log::note(&format!("Could not save window placement: {e}"));
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Start-up
// ---------------------------------------------------------------------------------------------------------

pub fn run(launch: Launch) {
    let root = settings::data_root();
    let core = Arc::new(Core {
        desktop: Mutex::new(desktop_state::load(&root)),
        root,
        engine: Mutex::new(None),
        instance: Mutex::new(None),
        blocked: Mutex::new(None),
        series: Mutex::new(Series::default()),
        notices: Mutex::new(Vec::new()),
        alerts: Mutex::new(Vec::new()),
        toggle: Mutex::new(Toggle::default()),
        tray_rect: Mutex::new(None),
        tray: Mutex::new(None),
        tooltip: Mutex::new(String::new()),
        pending_view: Mutex::new(launch.view.clone()),
        quitting: AtomicBool::new(false),
        update: Mutex::new(UpdateStatus {
            state: "idle".into(),
            current_version: VERSION.into(),
            ..UpdateStatus::default()
        }),
        pending_update: Mutex::new(None),
    });
    // The updater and the beta channel lookup use rustls without a built-in provider choice.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let setup_core = core.clone();
    let result = tauri::Builder::default()
        // Must be first: a second launch hands its arguments to this instance and exits (B11).
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let second = Launch::parse(argv.into_iter().skip(1));
            if second.quit {
                quit(app);
            } else if !second.background {
                show_main(app, second.view);
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(core)
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            health_report,
            insights,
            history,
            export_history,
            inspect,
            assess,
            end_process,
            configure,
            set_startup,
            audio_sessions,
            set_audio,
            bluetooth_devices,
            wake_report,
            pick_project_folder,
            reveal_path,
            open_data_folder,
            open_main,
            flyout_ready,
            hide_flyout,
            close_to_tray,
            quit_app,
            retry_engine,
            update_status,
            check_updates,
            install_update,
            diagnostics_bundle,
            history_range,
            app_history,
            open_local_port,
            process_tree,
            assess_tree,
            end_tree,
        ])
        .on_window_event(window_event)
        .setup(move |app| {
            let handle = app.handle().clone();
            build_tray(&handle)?;
            // Upgrade from the 0.2.1 PowerShell install (sign-in entry, shortcut, old program folder).
            if let Ok(exe) = std::env::current_exe()
                && let Some(message) = legacy::run(&exe)
            {
                lock(&setup_core.notices).push(message);
            }
            if let Err(reason) = start_engine(&handle, &setup_core) {
                *lock(&setup_core.blocked) = Some(reason);
                // Without an engine there is nothing to show in the tray; open the window to explain.
                show_main(&handle, None);
            } else if !launch.background {
                show_main(&handle, launch.view.clone());
            }
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match result {
        Ok(app) => app,
        Err(e) => {
            resilience::error_log::note(&format!("Pulse could not start its window: {e}"));
            std::process::exit(5);
        }
    };
    app.run(|app, event| {
        if let RunEvent::ExitRequested { api, code, .. } = event {
            // Closing the last window keeps Pulse in the tray; only Quit (an explicit exit code) ends it.
            let core = app.state::<Arc<Core>>();
            if code.is_none() && !core.quitting.load(Ordering::SeqCst) {
                api.prevent_exit();
            }
        }
    });
}

/// Takes the single-instance lock shared with `pulse-host` and the 0.2.1 desktop, starts the engine, the
/// event forwarder and the integration pipe.
fn start_engine(app: &AppHandle, core: &Arc<Core>) -> Result<(), String> {
    if lock(&core.engine).is_some() {
        return Ok(());
    }
    let Some(instance) = platform::acquire_instance_lock() else {
        return Err("Another copy of Pulse is already monitoring this PC: the headless pulse-host or the older Pulse desktop. Quit it, then choose Try again.".into());
    };
    let engine = Arc::new(Engine::new(EngineOptions::platform()));
    if let Some(n) = engine.startup_notice() {
        lock(&core.notices).push(n.to_owned());
    }
    let rx = engine.subscribe();
    engine
        .start()
        .map_err(|e| format!("The monitoring engine could not start: {e}"))?;
    *lock(&core.instance) = Some(instance);
    *lock(&core.engine) = Some(engine.clone());
    *lock(&core.blocked) = None;
    lock(&core.series).seed(&engine.recent());

    let (a, c, e) = (app.clone(), core.clone(), engine.clone());
    std::thread::Builder::new()
        .name("pulse-app-events".into())
        .spawn(move || forward(a, c, e, rx))
        .map_err(|e| e.to_string())?;
    let e = engine.clone();
    std::thread::Builder::new()
        .name("pulse-ipc-supervisor".into())
        .spawn(move || {
            if let Err(err) = pulse_ipc::pipe::serve_while_enabled(e.clone()) {
                e.report_failure("ipc", format!("Local integration server stopped: {err}"));
            }
        })
        .map_err(|e| e.to_string())?;
    apply_theme(app, &engine.settings());
    let (a, c) = (app.clone(), core.clone());
    std::thread::Builder::new()
        .name("pulse-app-updates".into())
        .spawn(move || scheduled_update_checks(a, c))
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Daily update checks while updates are on. Nothing is installed without a click.
fn scheduled_update_checks(app: AppHandle, core: Arc<Core>) {
    // Leave the first minute to start-up.
    std::thread::sleep(std::time::Duration::from_secs(60));
    while !core.quitting.load(Ordering::SeqCst) {
        let Ok(engine) = core.engine() else { return };
        let enabled = engine.settings().updates_enabled;
        let last = lock(&core.desktop).last_update_check;
        if enabled && updates::due(last, Timestamp::now().unix_millis()) {
            let status = tauri::async_runtime::block_on(run_check(&app, &core));
            if status.state == "available" {
                let v = status.available_version.clone().unwrap_or_default();
                let note = format!("Pulse {v} is available. Install it from Settings › Updates.");
                lock(&core.notices).push(note.clone());
                if !app.webview_windows().is_empty() {
                    let _ = app.emit(events::NOTICE, note);
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

fn updater_pubkey(app: &AppHandle) -> String {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|k| k.as_str())
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn set_update(app: &AppHandle, core: &Core, status: UpdateStatus) -> UpdateStatus {
    *lock(&core.update) = status.clone();
    if !app.webview_windows().is_empty() {
        let _ = app.emit(events::UPDATE, &status);
    }
    status
}

/// One check against the channel in force. Records the result and the time of the check.
async fn run_check(app: &AppHandle, core: &Arc<Core>) -> UpdateStatus {
    let base = |state: &str, engine: Option<&Engine>| {
        let mut st = lock(&core.update).clone();
        st.state = state.into();
        st.message = None;
        if let Some(e) = engine {
            let p = e.policy();
            st.channel = e.settings().update_channel.clone();
            st.managed = p.disable_updates.is_some() || p.update_channel.is_some();
        }
        st
    };
    let engine = match core.engine() {
        Ok(e) => e,
        Err(m) => {
            let mut st = base("error", None);
            st.message = Some(m);
            return set_update(app, core, st);
        }
    };
    if !engine.settings().updates_enabled {
        return set_update(app, core, base("off", Some(&engine)));
    }
    if updater_pubkey(app).is_empty() {
        let mut st = base("unconfigured", Some(&engine));
        st.message = Some(
            "This build was made without an update signing key, so it cannot install updates."
                .into(),
        );
        return set_update(app, core, st);
    }
    set_update(app, core, base("checking", Some(&engine)));
    let channel = engine.settings().update_channel.clone();
    let endpoint = if channel == "beta" {
        match beta_endpoint().await {
            Ok(Some(u)) => u,
            Ok(None) => {
                let mut st = base("current", Some(&engine));
                st.checked_at = Some(Timestamp::now().unix_millis());
                st.message = Some("No release has been published yet.".into());
                return set_update(app, core, st);
            }
            Err(m) => {
                let mut st = base("error", Some(&engine));
                st.message = Some(m);
                return set_update(app, core, st);
            }
        }
    } else {
        updates::stable_endpoint()
    };
    use tauri_plugin_updater::UpdaterExt;
    let result = async {
        let url = endpoint.parse().map_err(|e| format!("{e}"))?;
        let updater = app
            .updater_builder()
            .endpoints(vec![url])
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| e.to_string())?;
        updater.check().await.map_err(|e| e.to_string())
    }
    .await;
    let now = Timestamp::now().unix_millis();
    lock(&core.desktop).last_update_check = Some(now);
    core.save_desktop();
    let mut st = base("current", Some(&engine));
    st.checked_at = Some(now);
    match result {
        Ok(Some(update)) => {
            st.state = "available".into();
            st.available_version = Some(update.version.clone());
            st.notes = update.body.clone();
            *lock(&core.pending_update) = Some(update);
        }
        Ok(None) => {
            st.available_version = None;
            *lock(&core.pending_update) = None;
        }
        Err(m) => {
            st.state = "error".into();
            st.message = Some(format!("Pulse could not check for updates: {m}"));
        }
    }
    set_update(app, core, st)
}

/// The newest published release's manifest, pre-releases included (beta channel).
async fn beta_endpoint() -> Result<Option<String>, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("Pulse/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(updates::releases_api())
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("GitHub could not be reached: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("GitHub answered {}", response.status()));
    }
    let list: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("GitHub sent an unexpected answer: {e}"))?;
    Ok(updates::beta_endpoint(&list))
}

/// Pushes engine events to the page. Nothing is serialised while no webview exists (window hidden to tray).
fn forward(
    app: AppHandle,
    core: Arc<Core>,
    engine: Arc<Engine>,
    rx: std::sync::mpsc::Receiver<Event>,
) {
    let mut last_ports: Option<Arc<PortInventory>> = None;
    let mut last_projects: Option<Arc<ProjectInventory>> = None;
    let mut last_containers: Option<Arc<ContainerInventory>> = None;
    let mut last_agents: Option<Arc<AgentInventory>> = None;
    fn changed<T>(last: &mut Option<Arc<T>>, now: Option<Arc<T>>) -> Option<Arc<T>> {
        let same = match (&*last, &now) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        *last = now.clone();
        if same { None } else { now }
    }
    while let Ok(event) = rx.recv() {
        if core.quitting.load(Ordering::SeqCst) {
            break;
        }
        let visible = !app.webview_windows().is_empty();
        match event {
            Event::Snapshot(s) => {
                lock(&core.series).push(SeriesPoint::from_snapshot(&s));
                update_tooltip(&core, &s);
                if visible {
                    let _ = app.emit(events::SNAPSHOT, &*s);
                    if let Some(p) = changed(&mut last_ports, engine.ports()) {
                        let _ = app.emit(events::PORTS, &*p);
                    }
                    if let Some(p) = changed(&mut last_projects, engine.projects()) {
                        let _ = app.emit(events::PROJECTS, &*p);
                    }
                    if let Some(c) = changed(&mut last_containers, engine.containers()) {
                        let _ = app.emit(events::CONTAINERS, &*c);
                    }
                    if let Some(a) = changed(&mut last_agents, engine.agents()) {
                        let _ = app.emit(events::AGENTS, &*a);
                    }
                } else {
                    // A window created later receives these in `bootstrap`; forget what was sent.
                    last_ports = None;
                    last_projects = None;
                    last_containers = None;
                    last_agents = None;
                }
            }
            Event::Health(h) => {
                if visible {
                    let _ = app.emit(events::HEALTH, h);
                }
            }
            Event::Alert(a) => {
                let notify = engine.settings().alerts;
                if notify && toast::identity_registered() {
                    let handle = app.clone();
                    let view = alert_view(&a.kind).to_owned();
                    if let Err(e) = toast::show(&a.title, &a.message, &view, move |v| {
                        let h = handle.clone();
                        let _ = handle.run_on_main_thread(move || show_main(&h, Some(v)));
                    }) {
                        resilience::error_log::note(&format!("Windows notification failed: {e}"));
                    }
                }
                {
                    let mut alerts = lock(&core.alerts);
                    alerts.push(a.clone());
                    let n = alerts.len();
                    if n > MAX_ALERTS {
                        alerts.drain(..n - MAX_ALERTS);
                    }
                }
                if visible && notify {
                    let _ = app.emit(events::ALERT, a);
                }
            }
            Event::Notice(n) => {
                lock(&core.notices).push(n.clone());
                if visible {
                    let _ = app.emit(events::NOTICE, n);
                }
            }
            Event::Settings(s) => {
                apply_theme(&app, &s);
                if visible {
                    let _ = app.emit(events::SETTINGS, &*s);
                    let _ = app.emit(events::POLICY, bridge::PolicyView::of(&engine.policy()));
                }
            }
        }
    }
}

/// The view an alert's **Open** action shows.
fn alert_view(kind: &str) -> &'static str {
    match kind {
        "cpu" => "cpu",
        "memory" => "memory",
        k if k.starts_with("disk") => "storage",
        k if k.starts_with("app:") => "processes",
        _ => "overview",
    }
}

fn update_tooltip(core: &Core, s: &Snapshot) {
    let mut text = String::from("Pulse");
    if let Some(cpu) = s.cpu.value {
        text.push_str(&format!(" · CPU {cpu:.0}%"));
    }
    if let (Some(u), Some(t)) = (s.memory_used.value, s.memory_total.value)
        && t > 0.0
    {
        text.push_str(&format!(" · Memory {:.0}%", u / t * 100.0));
    }
    let mut last = lock(&core.tooltip);
    if *last != text {
        if let Some(tray) = lock(&core.tray).as_ref() {
            let _ = tray.set_tooltip(Some(&text));
        }
        *last = text;
    }
}

fn theme_of(s: &Settings) -> Option<tauri::Theme> {
    match s.theme.as_str() {
        "Light" => Some(tauri::Theme::Light),
        "Dark" => Some(tauri::Theme::Dark),
        _ => None,
    }
}

/// The native title bar follows the Pulse theme (B6).
fn apply_theme(app: &AppHandle, s: &Settings) {
    for w in app.webview_windows().values() {
        let _ = w.set_theme(theme_of(s));
    }
}

// ---------------------------------------------------------------------------------------------------------
// Tray
// ---------------------------------------------------------------------------------------------------------

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Pulse", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit Pulse", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &sep, &quit_item])?;
    let mut builder = TrayIconBuilder::with_id(TRAY)
        .tooltip("Pulse · starting")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app, None),
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let app = tray.app_handle();
                let core = app.state::<Arc<Core>>();
                let p = rect.position.to_physical::<i32>(1.0);
                let s = rect.size.to_physical::<u32>(1.0);
                *lock(&core.tray_rect) = Some(Rect {
                    x: p.x,
                    y: p.y,
                    width: s.width,
                    height: s.height,
                });
                let action = lock(&core.toggle).tray_click(Instant::now());
                match action {
                    Action::Open => open_flyout(app),
                    Action::Close => close_flyout(app),
                    Action::Ignore => {}
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let tray = builder.build(app)?;
    *lock(&app.state::<Arc<Core>>().tray) = Some(tray);
    Ok(())
}

/// Creates the flyout hidden; it is positioned and shown when the page reports its height (`flyout_ready`), so
/// it never flashes in the wrong place (B5).
fn open_flyout(app: &AppHandle) {
    if app.get_webview_window(FLYOUT).is_some() {
        return;
    }
    let built = WebviewWindowBuilder::new(app, FLYOUT, WebviewUrl::App("flyout.html".into()))
        .title("Pulse quick view")
        .inner_size(FLYOUT_WIDTH, 420.0)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .shadow(true)
        .visible(false)
        .theme(
            lock(&app.state::<Arc<Core>>().engine)
                .as_ref()
                .and_then(|e| theme_of(&e.settings())),
        )
        .build();
    if let Err(e) = built {
        lock(&app.state::<Arc<Core>>().toggle).closed();
        resilience::error_log::note(&format!("Could not open the tray flyout: {e}"));
    }
}

fn close_flyout(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(FLYOUT) {
        let _ = w.destroy();
    }
}

fn monitors(app: &AppHandle) -> Vec<MonitorInfo> {
    let primary = app.primary_monitor().ok().flatten().map(|m| *m.position());
    app.available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let bounds = Rect {
                x: m.position().x,
                y: m.position().y,
                width: m.size().width,
                height: m.size().height,
            };
            let wa = m.work_area();
            MonitorInfo {
                key: placement::monitor_key(m.name().map(String::as_str), bounds),
                bounds,
                work_area: Rect {
                    x: wa.position.x,
                    y: wa.position.y,
                    width: wa.size.width,
                    height: wa.size.height,
                },
                scale: m.scale_factor(),
                primary: primary == Some(*m.position()),
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------
// Main window
// ---------------------------------------------------------------------------------------------------------

/// Brings the main window forward, creating it (and its webview) when it does not exist.
fn show_main(app: &AppHandle, view: Option<String>) {
    let core = app.state::<Arc<Core>>().inner().clone();
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        if let Some(v) = view {
            let _ = w.emit(events::NAVIGATE, v);
        }
        return;
    }
    if view.is_some() {
        *lock(&core.pending_view) = view;
    }
    let theme = lock(&core.engine)
        .as_ref()
        .and_then(|e| theme_of(&e.settings()));
    let built = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Pulse")
        .inner_size(placement::DEFAULT_LOGICAL.0, placement::DEFAULT_LOGICAL.1)
        .min_inner_size(placement::MIN_LOGICAL.0, placement::MIN_LOGICAL.1)
        .visible(false)
        .theme(theme)
        .build();
    let w = match built {
        Ok(w) => w,
        Err(e) => {
            resilience::error_log::note(&format!("Could not open the Pulse window: {e}"));
            return;
        }
    };
    let mons = monitors(app);
    let cursor = app.cursor_position().ok().map(|p| (p.x as i32, p.y as i32));
    let (saved, last) = {
        let d = lock(&core.desktop);
        (d.placements.clone(), d.last_monitor.clone())
    };
    if let Some((r, maximized)) = placement::choose(&mons, &saved, last.as_deref(), cursor) {
        let _ = w.set_size(PhysicalSize::new(r.width, r.height));
        let _ = w.set_position(PhysicalPosition::new(r.x, r.y));
        if maximized {
            let _ = w.maximize();
        }
    }
    let _ = w.show();
    let _ = w.set_focus();
}

/// Remembers where the main window is, per monitor (B11).
fn record_placement(w: &WebviewWindow) {
    if w.is_minimized().unwrap_or(false) {
        return;
    }
    let app = w.app_handle();
    let core = app.state::<Arc<Core>>();
    let maximized = w.is_maximized().unwrap_or(false);
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.inner_size()) else {
        return;
    };
    let rect = Rect {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
    };
    let mons = monitors(app);
    let Some(m) = placement::monitor_for(&mons, rect) else {
        return;
    };
    let mut d = lock(&core.desktop);
    let entry = d
        .placements
        .entry(m.key.clone())
        .or_insert_with(Placement::default);
    entry.maximized = maximized;
    if !maximized {
        entry.rect = Some(rect);
    }
    d.last_monitor = Some(m.key.clone());
}

fn window_event(window: &tauri::Window, event: &WindowEvent) {
    let app = window.app_handle();
    let core = app.state::<Arc<Core>>().inner().clone();
    match (window.label(), event) {
        (MAIN, WindowEvent::Moved(_) | WindowEvent::Resized(_)) => {
            if let Some(w) = app.get_webview_window(MAIN) {
                record_placement(&w);
            }
        }
        (MAIN, WindowEvent::CloseRequested { api, .. }) => {
            if core.quitting.load(Ordering::SeqCst) {
                return;
            }
            core.save_desktop();
            if !lock(&core.desktop).close_hint_shown {
                // First close: explain inside the window that monitoring continues in the tray (U8).
                api.prevent_close();
                let _ = window.emit(events::CLOSE_REQUESTED, ());
            }
            // Otherwise the window and its webview are destroyed; the tray keeps Pulse reachable.
        }
        (FLYOUT, WindowEvent::Focused(false)) if window.is_visible().unwrap_or(false) => {
            lock(&core.toggle).blurred(Instant::now());
            let _ = window.destroy();
        }
        _ => {}
    }
}

fn quit(app: &AppHandle) {
    let core = app.state::<Arc<Core>>().inner().clone();
    if core.quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(w) = app.get_webview_window(MAIN) {
        record_placement(&w);
    }
    core.save_desktop();
    close_flyout(app);
    if let Some(t) = lock(&core.tray).take() {
        let _ = t.set_visible(false);
    }
    let app = app.clone();
    let engine = lock(&core.engine).take();
    std::thread::spawn(move || {
        if let Some(e) = engine {
            // Bounded to three seconds (B13).
            let stuck = e.shutdown();
            if !stuck.is_empty() {
                resilience::error_log::note(&format!(
                    "Quit with threads still running: {}",
                    stuck.join(", ")
                ));
            }
        }
        app.exit(0);
    });
}

// ---------------------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------------------

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("Pulse could not finish that: {e}"))?
}

#[tauri::command]
async fn bootstrap(window: WebviewWindow, core: Shared<'_>) -> Result<Bootstrap, String> {
    let core = core.inner().clone();
    let engine = lock(&core.engine).clone();
    let exe = std::env::current_exe().unwrap_or_default();
    let startup = startup::interpret(registry::read_run_value().as_deref(), &exe);
    // Only the main window consumes the view it was asked to open on; the flyout leaves it alone.
    let view = if window.label() == MAIN {
        lock(&core.pending_view).take()
    } else {
        None
    };
    let close_hint_shown = lock(&core.desktop).close_hint_shown;
    let update = lock(&core.update).clone();
    let notifications = toast::identity_registered();
    let mut notices = lock(&core.notices).clone();
    notices.extend(
        lock(&core.alerts)
            .iter()
            .map(|a| format!("{}: {}", a.title, a.message)),
    );
    Ok(match engine {
        Some(e) => Bootstrap {
            version: VERSION,
            protocol: PROTOCOL,
            blocked: None,
            settings: Some(e.settings()),
            snapshot: e.current(),
            series: lock(&core.series).to_vec(),
            ports: e.ports(),
            projects: e.projects(),
            containers: e.containers(),
            agents: e.agents(),
            health: e.health(),
            insights: e.insights(),
            notices,
            startup,
            close_hint_shown,
            view,
            confirm_style: CONFIRM_STYLE,
            policy: bridge::PolicyView::of(&e.policy()),
            update,
            notifications,
        },
        None => Bootstrap {
            version: VERSION,
            protocol: PROTOCOL,
            blocked: Some(
                lock(&core.blocked)
                    .clone()
                    .unwrap_or_else(|| "Pulse is still starting.".into()),
            ),
            settings: None,
            snapshot: None,
            series: vec![],
            ports: None,
            projects: None,
            containers: None,
            agents: None,
            health: None,
            insights: vec![],
            notices,
            startup,
            close_hint_shown,
            view,
            confirm_style: CONFIRM_STYLE,
            policy: bridge::PolicyView::of(&policy::read()),
            update,
            notifications,
        },
    })
}

#[tauri::command]
async fn retry_engine(app: AppHandle, core: Shared<'_>) -> Result<(), String> {
    let core = core.inner().clone();
    let r = start_engine(&app, &core);
    if let Err(e) = &r {
        *lock(&core.blocked) = Some(e.clone());
    }
    r
}

#[tauri::command]
async fn health_report(core: Shared<'_>) -> Result<HealthReport, String> {
    let e = core.engine()?;
    let notices = lock(&core.notices).clone();
    let pipe = if e.settings().integrations {
        pulse_ipc::pipe::pipe_name().ok()
    } else {
        None
    };
    Ok(HealthReport::describe(&e, notices, pipe))
}

#[tauri::command]
async fn insights(core: Shared<'_>) -> Result<Vec<String>, String> {
    Ok(core.engine()?.insights())
}

#[tauri::command]
async fn history(core: Shared<'_>, hours: i32) -> Result<HistoryReport, String> {
    let e = core.engine()?;
    let hours = hours.clamp(1, 24 * 365);
    blocking(move || {
        e.history(hours)
            .map_err(|err| format!("Stored history could not be read: {err}"))
    })
    .await
}

/// History between two instants (Unix ms) for the zoomable charts.
#[tauri::command]
async fn history_range(
    core: Shared<'_>,
    from: i64,
    to: i64,
) -> Result<pulse_engine::engine::RangeReport, String> {
    let e = core.engine()?;
    blocking(move || {
        e.history_between(from, to)
            .map_err(|err| format!("Stored history could not be read: {err}"))
    })
    .await
}

/// One app's hourly history between two instants (Unix ms).
#[tauri::command]
async fn app_history(
    core: Shared<'_>,
    identity: String,
    from: i64,
    to: i64,
) -> Result<Vec<pulse_engine::history::AppHourPoint>, String> {
    let e = core.engine()?;
    blocking(move || {
        e.app_history(&identity, from, to)
            .map_err(|err| format!("Stored history could not be read: {err}"))
    })
    .await
}

/// Writes the history CSV to the user's Downloads folder and returns the path.
#[tauri::command]
async fn export_history(app: AppHandle, core: Shared<'_>, hours: i32) -> Result<String, String> {
    let e = core.engine()?;
    let dir = app
        .path()
        .download_dir()
        .map_err(|_| "Your Downloads folder could not be found.".to_string())?;
    let hours = hours.clamp(1, 24 * 365);
    blocking(move || {
        let report = e
            .history(hours)
            .map_err(|err| format!("Stored history could not be read: {err}"))?;
        let path = dir.join(bridge::export_name(hours, Timestamp::now()));
        std::fs::write(&path, bridge::history_csv(&report))
            .map_err(|err| format!("The CSV could not be saved in Downloads: {err}"))?;
        Ok(path.display().to_string())
    })
    .await
}

#[tauri::command]
async fn inspect(
    core: Shared<'_>,
    pid: i32,
    created: String,
    arguments: bool,
) -> Result<ProcessDetail, String> {
    let e = core.engine()?;
    let row = bridge::find_process(e.current().as_deref(), pid, &created)?;
    // The person asked for the command line in the inspector; it is redacted per settings and logged (S3).
    blocking(move || Ok(e.inspect(&row, arguments, "desktop"))).await
}

#[tauri::command]
async fn assess(core: Shared<'_>, pid: i32, created: String) -> Result<ActionAssessment, String> {
    let e = core.engine()?;
    let row = bridge::find_process(e.current().as_deref(), pid, &created)?;
    blocking(move || Ok(e.assess(&row))).await
}

/// Ends a process after the person confirmed in the inspector. The engine re-checks the guard on the live
/// instance; force also needs the exact process name typed by the person.
#[tauri::command]
async fn end_process(
    core: Shared<'_>,
    pid: i32,
    created: String,
    force: bool,
    confirmation: Option<String>,
) -> Result<ActionResult, String> {
    let e = core.engine()?;
    let row = bridge::find_process(e.current().as_deref(), pid, &created)?;
    blocking(move || Ok(e.execute(&row, force, true, confirmation.as_deref()))).await
}

/// Instant-apply settings: validates the change, saves and applies it, and returns the new settings, or the
/// fields that are wrong with a message each.
#[tauri::command]
async fn configure(
    core: Shared<'_>,
    patch: serde_json::Value,
) -> Result<Settings, BTreeMap<String, String>> {
    let e = core
        .engine()
        .map_err(|m| BTreeMap::from([(String::new(), m)]))?;
    // Changes start from the saved settings; policy is applied on top by the engine (and its fields refused).
    let next = bridge::apply_patch(
        &e.user_settings(),
        &patch,
        &|p| std::path::Path::new(p).is_dir(),
        &e.policy(),
    )?;
    let engine = e.clone();
    blocking(move || {
        engine
            .configure(next)
            .map_err(|err| format!("Settings could not be saved: {err}"))
    })
    .await
    .map_err(|m| BTreeMap::from([(String::new(), m)]))?;
    Ok((*e.settings()).clone())
}

#[tauri::command]
async fn set_startup(enabled: bool) -> Result<startup::StartupState, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    blocking(move || {
        let command = startup::command(&exe);
        registry::write_run_value(enabled.then_some(command.as_str()))
            .map_err(|e| format!("Windows did not accept the sign-in setting: {e}"))?;
        Ok(startup::interpret(
            registry::read_run_value().as_deref(),
            &exe,
        ))
    })
    .await
}

#[tauri::command]
async fn audio_sessions(core: Shared<'_>) -> Result<Vec<AudioSession>, String> {
    let e = core.engine()?;
    blocking(move || e.audio_sessions()).await
}

#[tauri::command]
async fn set_audio(core: Shared<'_>, id: String, level: f32, mute: bool) -> Result<(), String> {
    let e = core.engine()?;
    let level = level.clamp(0.0, 1.0);
    blocking(move || e.set_audio(&id, level, mute)).await
}

#[tauri::command]
async fn bluetooth_devices(core: Shared<'_>) -> Result<Vec<BluetoothDevice>, String> {
    let e = core.engine()?;
    blocking(move || e.bluetooth_devices()).await
}

#[tauri::command]
async fn wake_report(core: Shared<'_>) -> Result<WakeReport, String> {
    let e = core.engine()?;
    blocking(move || Ok(e.wake_report())).await
}

#[tauri::command]
async fn pick_project_folder(app: AppHandle) -> Result<Option<String>, String> {
    let owner = app
        .get_webview_window(MAIN)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    blocking(move || registry::pick_folder(owner, "Choose a project folder")).await
}

#[tauri::command]
async fn reveal_path(path: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    if !p.is_absolute() {
        return Err("That path cannot be shown.".into());
    }
    let mut cmd = std::process::Command::new("explorer.exe");
    if p.is_dir() {
        cmd.arg(p);
    } else {
        cmd.arg(format!("/select,{}", p.display()));
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("File Explorer could not be opened: {e}"))
}

#[tauri::command]
async fn open_data_folder(core: Shared<'_>) -> Result<(), String> {
    let root = core.root.clone();
    std::process::Command::new("explorer.exe")
        .arg(root)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("File Explorer could not be opened: {e}"))
}

#[tauri::command]
async fn open_main(app: AppHandle, core: Shared<'_>, view: Option<String>) -> Result<(), String> {
    lock(&core.toggle).closed();
    close_flyout(&app);
    show_main(&app, view);
    Ok(())
}

/// The flyout page has laid itself out: size it to its content, place it by the tray and show it (U9).
#[tauri::command]
async fn flyout_ready(app: AppHandle, core: Shared<'_>, height: f64) -> Result<(), String> {
    let Some(w) = app.get_webview_window(FLYOUT) else {
        return Ok(());
    };
    let cursor = app.cursor_position().map_err(|e| e.to_string())?;
    let monitor = app
        .monitor_from_point(cursor.x, cursor.y)
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten())
        .ok_or("No display found for the flyout.")?;
    let scale = monitor.scale_factor();
    let wa = monitor.work_area();
    let work = Rect {
        x: wa.position.x,
        y: wa.position.y,
        width: wa.size.width,
        height: wa.size.height,
    };
    let bounds = Rect {
        x: monitor.position().x,
        y: monitor.position().y,
        width: monitor.size().width,
        height: monitor.size().height,
    };
    let margin = (flyout::MARGIN * scale * 2.0) as u32;
    let width = (FLYOUT_WIDTH * scale).round() as u32;
    let height =
        ((height.max(120.0) * scale).round() as u32).min(work.height.saturating_sub(margin));
    let icon = *lock(&core.tray_rect);
    let (x, y) = flyout::position(
        icon,
        (cursor.x as i32, cursor.y as i32),
        work,
        bounds,
        (width, height),
        scale,
    );
    let _ = w.set_size(PhysicalSize::new(width, height));
    let _ = w.set_position(PhysicalPosition::new(x, y));
    let _ = w.show();
    let _ = w.set_focus();
    Ok(())
}

#[tauri::command]
async fn hide_flyout(app: AppHandle, core: Shared<'_>) -> Result<(), String> {
    lock(&core.toggle).closed();
    close_flyout(&app);
    Ok(())
}

/// The person read the close explanation and chose to keep Pulse in the tray.
#[tauri::command]
async fn close_to_tray(app: AppHandle, core: Shared<'_>) -> Result<(), String> {
    lock(&core.desktop).close_hint_shown = true;
    core.save_desktop();
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.close();
    }
    Ok(())
}

#[tauri::command]
async fn quit_app(app: AppHandle) -> Result<(), String> {
    quit(&app);
    Ok(())
}

#[tauri::command]
async fn update_status(core: Shared<'_>) -> Result<UpdateStatus, String> {
    let mut st = lock(&core.update).clone();
    if let Ok(e) = core.engine() {
        let p = e.policy();
        st.channel = e.settings().update_channel.clone();
        st.managed = p.disable_updates.is_some() || p.update_channel.is_some();
        if !e.settings().updates_enabled {
            st.state = "off".into();
        } else if st.state == "off" {
            st.state = "idle".into();
        }
    }
    st.checked_at = st.checked_at.or(lock(&core.desktop).last_update_check);
    Ok(st)
}

#[tauri::command]
async fn check_updates(app: AppHandle, core: Shared<'_>) -> Result<UpdateStatus, String> {
    let core = core.inner().clone();
    Ok(run_check(&app, &core).await)
}

/// Downloads, verifies and runs the installer of the update found by the last check. The installer closes Pulse
/// and starts the new version.
#[tauri::command]
async fn install_update(app: AppHandle, core: Shared<'_>) -> Result<(), String> {
    let core = core.inner().clone();
    if !core.engine()?.settings().updates_enabled {
        return Err("Updates are turned off.".into());
    }
    let update = lock(&core.pending_update)
        .take()
        .ok_or("Check for updates first.")?;
    let mut st = lock(&core.update).clone();
    st.state = "installing".into();
    set_update(&app, &core, st);
    match update.download_and_install(|_, _| {}, || {}).await {
        Ok(()) => {
            // On Windows the installer takes over; if it returns, leave Pulse cleanly.
            quit(&app);
            Ok(())
        }
        Err(e) => {
            let mut st = lock(&core.update).clone();
            st.state = "error".into();
            st.message = Some(format!("The update could not be installed: {e}"));
            set_update(&app, &core, st);
            Err(format!("The update could not be installed: {e}"))
        }
    }
}

/// Writes the support bundle to Downloads and returns its path.
#[tauri::command]
async fn diagnostics_bundle(app: AppHandle, core: Shared<'_>) -> Result<String, String> {
    let e = core.engine()?;
    let dir = app
        .path()
        .download_dir()
        .map_err(|_| "Your Downloads folder could not be found.".to_string())?;
    let notices = lock(&core.notices).clone();
    let update = lock(&core.update).clone();
    let root = core.root.clone();
    blocking(move || {
        let health = HealthReport::describe(&e, notices, None);
        let about = serde_json::json!({
            "product": "Pulse",
            "version": VERSION,
            "protocol": PROTOCOL,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "windowsBuild": registry::read_string(
                windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
                r"Software\Microsoft\Windows NT\CurrentVersion",
                "CurrentBuild"
            ),
            "installed": std::env::current_exe().map(|x| legacy::is_installed(&x, registry::msi_install_dir().as_deref())).unwrap_or(false),
            "notifications": toast::identity_registered(),
            "createdAt": Timestamp::now(),
            "health": health,
            "policy": e.policy(),
            "update": update,
        });
        let zip = diagnostics::zip(&diagnostics::entries(&root, &about));
        let path = dir.join(diagnostics::file_name(Timestamp::now()));
        std::fs::write(&path, zip)
            .map_err(|err| format!("The diagnostics file could not be saved in Downloads: {err}"))?;
        Ok(path.display().to_string())
    })
    .await
}

/// Opens `http://localhost:<port>/` in the default browser. Only a port number crosses the bridge, so the page can
/// never open an arbitrary address.
#[tauri::command]
async fn open_local_port(port: i64) -> Result<(), String> {
    let Some(url) = bridge::local_url(port) else {
        return Err("That port cannot be opened.".into());
    };
    blocking(move || registry::open_url(&url)).await
}

#[tauri::command]
async fn process_tree(core: Shared<'_>) -> Result<Vec<pulse_engine::tree::TreeLink>, String> {
    let e = core.engine()?;
    blocking(move || Ok(e.process_tree())).await
}

#[tauri::command]
async fn assess_tree(
    core: Shared<'_>,
    pid: i32,
    created: String,
) -> Result<pulse_engine::tree::TreeAssessment, String> {
    let e = core.engine()?;
    let row = bridge::find_process(e.current().as_deref(), pid, &created)?;
    blocking(move || Ok(e.assess_tree(&row))).await
}

/// Ends a process and its descendants after the person confirmed with the root's exact name. The engine
/// re-assesses every member and refuses the whole request if any is protected.
#[tauri::command]
async fn end_tree(
    core: Shared<'_>,
    pid: i32,
    created: String,
    confirmation: Option<String>,
) -> Result<ActionResult, String> {
    let e = core.engine()?;
    let row = bridge::find_process(e.current().as_deref(), pid, &created)?;
    blocking(move || Ok(e.execute_tree(&row, true, confirmation.as_deref()))).await
}
