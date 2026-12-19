#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod device;
mod import;
mod watch;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use watch::Flow;

const MARGIN: i32 = 12;

/// Coloca la ventana con `height` px lógicos de alto y la enseña.
/// Windows: abajo a la derecha, junto a la bandeja. Linux: arriba a la derecha.
#[tauri::command]
fn show(win: WebviewWindow, height: f64, activate: bool) {
    let Some(config) = win.app_handle().config().app.windows.iter().find(|w| w.label == win.label()) else { return };
    let requested = LogicalSize::new(config.width, height);
    let _ = win.set_size(requested);
    if let Ok(Some(mon)) = win.primary_monitor() {
        // El tamaño que se acaba de pedir, no el que dice la ventana: aún no se ha aplicado
        let size = requested.to_physical::<i32>(mon.scale_factor());
        let area = mon.work_area();
        let x = area.position.x + area.size.width as i32 - size.width - MARGIN;
        let y = if cfg!(windows) {
            area.position.y + area.size.height as i32 - size.height - MARGIN
        } else {
            area.position.y + MARGIN
        };
        let _ = win.set_position(PhysicalPosition::new(x, y));
    }
    let hidden = !win.is_visible().unwrap_or(false);
    if hidden {
        let _ = win.show();
    }
    if hidden || activate {
        let _ = win.set_focus();
    }
}

/// Mismo sitio que `app_data_dir` de Tauri (data_dir + identifier), sin necesitar la app.
fn data_dir() -> io::Result<PathBuf> {
    let dir = dirs::data_dir().ok_or_else(|| io::Error::other("no hay carpeta de datos"))?;
    Ok(dir.join("app.revelado"))
}

fn manifest_path() -> io::Result<PathBuf> {
    Ok(data_dir()?.join("imported.json"))
}

// ---------- Ajustes ----------

#[derive(serde::Serialize, serde::Deserialize)]
struct Settings {
    dest: PathBuf,
    /// Grupos marcados; los de antes de que hubiera grupos solo copiaban la cámara
    #[serde(default = "default_groups")]
    groups: Vec<String>,
    #[serde(default = "yes")]
    check_updates: bool,
}

fn yes() -> bool {
    true
}

/// Repositorio donde se publican las versiones; la app busca ahí las releases.
const REPO: &str = "manudelcastillo/revelado";

/// "Buscar actualizaciones al arrancar", como estado de la app (el resto de ajustes vive en `Flow`).
struct CheckUpdates(AtomicBool);

fn default_groups() -> Vec<String> {
    vec!["camera".into(), "screenshots".into()]
}

fn load_settings() -> Settings {
    let saved = data_dir().ok().and_then(|d| std::fs::read(d.join("settings.json")).ok());
    saved.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| Settings {
        dest: dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_default().join("Móvil"),
        groups: default_groups(),
        check_updates: true,
    })
}

fn save_settings(app: &AppHandle) -> io::Result<()> {
    let flow = app.state::<Arc<Flow>>();
    let s = Settings {
        dest: flow.dest.lock().unwrap().clone(),
        groups: flow.groups.lock().unwrap().clone(),
        check_updates: app.state::<CheckUpdates>().0.load(Relaxed),
    };
    let dir = data_dir()?;
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("settings.json"), serde_json::to_vec(&s)?)
}

#[derive(serde::Serialize)]
struct SettingsView {
    dest: String,
    autostart: bool,
    groups: Vec<String>,
    /// Todos los grupos posibles, para la lista de Ajustes: (id, nombre)
    all: Vec<(&'static str, &'static str)>,
    /// De `tauri.conf.json`, p. ej. `0.1.0-beta`
    version: String,
    check_updates: bool,
    repo: &'static str,
    /// Qué instalador ofrecer al actualizar: exe, appimage o deb
    package: &'static str,
}

fn settings_view(app: &AppHandle, flow: &Flow) -> SettingsView {
    SettingsView {
        dest: watch::shown(&flow.dest.lock().unwrap()),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        groups: flow.groups.lock().unwrap().clone(),
        all: import::GROUPS.iter().map(|g| (g.id, g.label)).collect(),
        version: app.package_info().version.to_string(),
        check_updates: app.state::<CheckUpdates>().0.load(Relaxed),
        repo: REPO,
        // La AppImage se reconoce por la variable que pone al arrancar
        package: if cfg!(windows) { "exe" } else if std::env::var_os("APPIMAGE").is_some() { "appimage" } else { "deb" },
    }
}

// ---------- Comandos ----------

/// El último evento: la ventana se carga después de que el teléfono ya se haya leído.
#[tauri::command]
fn current(flow: State<Arc<Flow>>) -> Option<watch::Event> {
    flow.last()
}

#[tauri::command]
fn start_copy(flow: State<Arc<Flow>>, groups: Vec<String>) -> Result<(), String> {
    flow.start("copy", &groups).map_err(|e| e.to_string())
}

#[tauri::command]
fn start_move(flow: State<Arc<Flow>>, groups: Vec<String>) -> Result<(), String> {
    flow.start("move", &groups).map_err(|e| e.to_string())
}

/// Borrar sin copiar. `device::Phone::delete_without_copy` se niega fuera de las capturas.
#[tauri::command]
fn start_delete(flow: State<Arc<Flow>>, groups: Vec<String>) -> Result<(), String> {
    flow.start("delete", &groups).map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_copy(flow: State<Arc<Flow>>) {
    flow.cancel();
}

#[tauri::command]
fn dismiss(window: WebviewWindow, flow: State<Arc<Flow>>) {
    flow.dismiss();
    let _ = window.hide();
}

#[tauri::command]
async fn release_phone(flow: State<'_, Arc<Flow>>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(device::release_from_desktop)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    flow.retry();
    Ok(())
}

#[tauri::command]
async fn choose_folder(app: AppHandle, flow: State<'_, Arc<Flow>>) -> Result<SettingsView, String> {
    let current = flow.dest.lock().unwrap().clone();
    let dialog = app.dialog().file().set_directory(current);
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_folder()).await.map_err(|e| e.to_string())?;
    if let Some(path) = picked {
        *flow.dest.lock().unwrap() = path.into_path().map_err(|e| e.to_string())?;
        save_settings(&app).map_err(|e| e.to_string())?;
    }
    Ok(settings_view(&app, &flow))
}

/// Abre una descarga o la página de una release. Solo del repositorio de la app.
#[tauri::command]
fn open_release(app: AppHandle, url: String) -> Result<(), String> {
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/")) {
        return Err(format!("Dirección no permitida: {url}"));
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_folder(app: AppHandle, flow: State<Arc<Flow>>) -> Result<(), String> {
    let dest = flow.dest.lock().unwrap().clone();
    app.opener().open_path(dest.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(app: AppHandle, flow: State<Arc<Flow>>) -> SettingsView {
    settings_view(&app, &flow)
}

#[tauri::command]
fn set_settings(
    app: AppHandle,
    flow: State<Arc<Flow>>,
    autostart: Option<bool>,
    groups: Option<Vec<String>>,
    check_updates: Option<bool>,
) -> Result<SettingsView, String> {
    if let Some(on) = autostart {
        let launcher = app.autolaunch();
        if on { launcher.enable() } else { launcher.disable() }.map_err(|e| e.to_string())?;
    }
    if let Some(groups) = groups {
        *flow.groups.lock().unwrap() = groups;
    }
    if let Some(on) = check_updates {
        app.state::<CheckUpdates>().0.store(on, Relaxed);
    }
    save_settings(&app).map_err(|e| e.to_string())?;
    Ok(settings_view(&app, &flow))
}

#[tauri::command]
fn hide(window: WebviewWindow) {
    let _ = window.hide();
}

// ---------- CLI ----------

fn cli_list() -> io::Result<()> {
    let phones = device::open_all()?;
    if phones.is_empty() {
        println!("No hay ningún móvil conectado");
    }
    for phone in phones {
        let phone = match phone {
            Ok(p) => p,
            Err(e) => {
                println!("Móvil que no se pudo abrir: {e}");
                continue;
            }
        };
        println!("{} (serie {})", phone.name, phone.serial);
        let storages = phone.storages();
        println!("  {} almacenamientos", storages.len());
        for s in storages {
            println!("  - {s}");
        }
        let files = phone.list()?;
        for g in import::GROUPS {
            let n = files.iter().filter(|f| f.group.id == g.id).count();
            println!("  {}: {n} archivos", g.label);
        }
        // Los vídeos a menudo no tienen miniatura; probar con una foto si la hay
        let sample = files.iter().find(|f| f.name.to_lowercase().ends_with(".jpg")).or(files.first());
        if let Some(f) = sample {
            match phone.thumbnail(f) {
                Ok(t) => println!("  Miniatura de {}: {} bytes", f.name, t.len()),
                Err(e) => println!("  Sin miniatura de {}: {e}", f.name),
            }
        }
    }
    Ok(())
}

fn cli_import(root: &Path, moving: bool) -> io::Result<()> {
    // shortcut: usa el primer móvil que se abra; la app elige por evento de conexión
    let phone = device::open_all()?
        .into_iter()
        .find_map(Result::ok)
        .ok_or_else(|| io::Error::other("No hay ningún móvil conectado que se pueda abrir"))?;
    let mut manifest = import::Manifest::load(&manifest_path()?)?;
    // Los mismos grupos que estén marcados en la app
    let groups = load_settings().groups;
    let entries: Vec<_> = phone.list()?.into_iter().filter(|e| groups.iter().any(|g| g == e.group.id)).collect();
    println!("{}: {} archivos en {}", phone.name, entries.len(), groups.join(", "));
    let total = entries.len();
    let s = watch::copy_all(&phone, &entries, root, &mut manifest, moving, &AtomicBool::new(false), |i, e, dest| {
        if let Some(dest) = dest {
            println!("[{}/{total}] {} -> {}", i + 1, e.path, dest.display());
        }
    });
    println!("Copiados {}, fallidos {}", s.copied, s.failed);
    if moving {
        println!("Borrados del móvil {}, sin borrar {}", s.deleted, s.kept);
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match args.first().map(String::as_str) {
        Some("--list") => Some(cli_list()),
        Some("--import") => Some(match args.get(1) {
            Some(dest) => cli_import(Path::new(dest), args.iter().any(|a| a == "--move")),
            None => Err(io::Error::other("Uso: revelado --import <carpeta> [--move]")),
        }),
        _ => None,
    };
    if let Some(result) = cli {
        if let Err(e) = result {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }

    // Wayland no deja que una app coloque su ventana: GNOME la centra. Con X11 (XWayland) sí se puede.
    // shortcut: en pantallas con escala fraccionaria XWayland puede verse algo borroso; si molesta, usar una superficie layer-shell
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var_os("GDK_BACKEND").is_none() {
        std::env::set_var("GDK_BACKEND", "x11");
    }

    tauri::Builder::default()
        // A second launch opens Ajustes in the existing app instead of starting another one
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = app.emit("settings", ());
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = load_settings();
            let flow = Flow::new(manifest_path()?, settings.dest.clone(), settings.groups.clone(), move |ev| {
                if cfg!(debug_assertions) {
                    // Ciclo de eventos visible en consola al desarrollar (sin las miniaturas)
                    let mut json = serde_json::to_value(ev).unwrap_or_default();
                    json.as_object_mut().map(|o| o.remove("thumbs"));
                    println!("evento: {json}");
                }
                let _ = handle.emit("event", ev);
            });
            flow.watch();
            app.manage(flow);
            app.manage(CheckUpdates(AtomicBool::new(settings.check_updates)));

            let settings = MenuItem::with_id(app, "settings", "Ajustes", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().cloned().expect("bundle icon"))
                .tooltip("Revelado")
                .menu(&Menu::with_items(app, &[&settings, &quit])?)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "settings" => {
                        let _ = app.emit("settings", ());
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the popup only hides it; the app lives on in the tray
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            current,
            start_copy,
            start_move,
            start_delete,
            cancel_copy,
            dismiss,
            release_phone,
            choose_folder,
            open_folder,
            open_release,
            get_settings,
            set_settings,
            show,
            hide
        ])
        .run(tauri::generate_context!())
        .expect("error while running Revelado");
}
