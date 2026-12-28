mod commands;
mod db;
mod gotify;
mod models;
mod otp;
mod secrets;
mod ws;

use commands::AppState;
use db::Database;
use models::{ToastNotificationPayload, ToastQueueState, WindowBounds};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub const DB_FILE_NAME: &str = "gotify_desktop.db";
const STORAGE_CONFIG_FILE: &str = "storage_config.json";

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct StorageBootstrapConfig {
    #[serde(rename = "customDbDir")]
    custom_db_dir: Option<String>,
}

pub fn paths_equal(a: &Path, b: &Path) -> bool {
    let ca = std::fs::canonicalize(a);
    let cb = std::fs::canonicalize(b);
    match (ca, cb) {
        (Ok(pa), Ok(pb)) => {
            #[cfg(target_os = "windows")]
            {
                pa.to_string_lossy().eq_ignore_ascii_case(&pb.to_string_lossy())
            }
            #[cfg(not(target_os = "windows"))]
            {
                pa == pb
            }
        }
        _ => {
            #[cfg(target_os = "windows")]
            {
                a.to_string_lossy()
                    .trim_end_matches(['\\', '/'])
                    .eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
            }
            #[cfg(not(target_os = "windows"))]
            {
                a == b
            }
        }
    }
}

pub fn resolve_initial_db_path(app_dir: &Path) -> (PathBuf, PathBuf, bool) {
    let default_db_path = app_dir.join(DB_FILE_NAME);
    let cfg_path = app_dir.join(STORAGE_CONFIG_FILE);
    if let Ok(raw) = std::fs::read_to_string(&cfg_path) {
        if let Ok(cfg) = serde_json::from_str::<StorageBootstrapConfig>(&raw) {
            if let Some(dir_str) = cfg.custom_db_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let custom_dir = PathBuf::from(dir_str);
                if !paths_equal(&custom_dir, app_dir) {
                    return (custom_dir.join(DB_FILE_NAME), default_db_path, true);
                }
            }
        }
    }
    (default_db_path.clone(), default_db_path, false)
}

pub fn save_storage_bootstrap_dir(app_dir: &Path, custom_dir: Option<&Path>) -> Result<(), String> {
    std::fs::create_dir_all(app_dir).map_err(|e| format!("创建配置目录失败: {e}"))?;
    let cfg_path = app_dir.join(STORAGE_CONFIG_FILE);
    match custom_dir {
        Some(dir) if !paths_equal(dir, app_dir) => {
            let cfg = StorageBootstrapConfig {
                custom_db_dir: Some(dir.to_string_lossy().to_string()),
            };
            let json = serde_json::to_string_pretty(&cfg)
                .map_err(|e| format!("序列化存储配置失败: {e}"))?;
            std::fs::write(&cfg_path, json).map_err(|e| format!("写入存储配置失败: {e}"))
        }
        _ => {
            if cfg_path.exists() {
                std::fs::remove_file(&cfg_path)
                    .map_err(|e| format!("重置存储配置失败: {e}"))?;
            }
            Ok(())
        }
    }
}
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, RunEvent, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};
use ws::WsManager;

struct TrayQuitFlag(AtomicBool);

struct TrayMenuHandles {
    pause_item: MenuItem<tauri::Wry>,
    copy_otp_item: MenuItem<tauri::Wry>,
}

static MAIN_WINDOW_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
static TOAST_WINDOW_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

fn main_window_lock() -> &'static tokio::sync::Mutex<()> {
    MAIN_WINDOW_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn toast_window_lock() -> &'static tokio::sync::Mutex<()> {
    TOAST_WINDOW_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

pub fn sync_tray_pause_menu(app: &AppHandle, paused: bool) {
    if let Some(handles) = app.try_state::<TrayMenuHandles>() {
        let label = if paused {
            "恢复系统通知"
        } else {
            "暂停系统通知"
        };
        let _ = handles.pause_item.set_text(label);
    }
}

pub fn update_tray_latest_otp(app: &AppHandle, entry: Option<(String, i64)>) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut guard) = state.latest_otp.lock() {
            *guard = entry.clone();
        }
    }
    if let Some(handles) = app.try_state::<TrayMenuHandles>() {
        match entry {
            Some((code, _)) => {
                let _ = handles
                    .copy_otp_item
                    .set_text(format!("复制最近验证码 ({code})"));
                let _ = handles.copy_otp_item.set_enabled(true);
            }
            None => {
                let _ = handles.copy_otp_item.set_text("复制最近验证码（暂无）");
                let _ = handles.copy_otp_item.set_enabled(false);
            }
        }
    }
}

fn find_monitor_for_bounds(app: &AppHandle, bounds: &WindowBounds) -> Option<Monitor> {
    if bounds.width < 400 || bounds.height < 300 {
        return None;
    }
    let monitors = app.available_monitors().ok()?;
    if monitors.is_empty() {
        return None;
    }
    let bx1 = bounds.x as i64;
    let by1 = bounds.y as i64;
    let bx2 = bx1 + bounds.width as i64;
    let by2 = by1 + bounds.height as i64;
    monitors
        .into_iter()
        .filter_map(|m| {
            let wa = m.work_area();
            let mx1 = wa.position.x as i64;
            let my1 = wa.position.y as i64;
            let mx2 = mx1 + wa.size.width as i64;
            let my2 = my1 + wa.size.height as i64;
            let overlap_w = bx2.min(mx2) - bx1.max(mx1);
            let overlap_h = by2.min(my2) - by1.max(my1);
            if overlap_w >= 120 && overlap_h >= 120 {
                Some((overlap_w * overlap_h, m))
            } else {
                None
            }
        })
        .max_by_key(|(area, _)| *area)
        .map(|(_, m)| m)
}

fn capture_window_bounds(
    app: &AppHandle,
    win: &tauri::WebviewWindow,
) -> Option<WindowBounds> {
    let last_normal = app
        .try_state::<AppState>()
        .and_then(|s| s.last_normal_window_bounds.lock().ok().and_then(|g| g.clone()));
    if win.is_minimized().unwrap_or(false) {
        return last_normal;
    }
    let maximized = win.is_maximized().unwrap_or(false);
    if maximized {
        if let Some(mut prev) = last_normal {
            prev.maximized = true;
            return Some(prev);
        }
    }
    let pos = win.outer_position().ok()?;
    let size = win.inner_size().ok()?;
    if size.width >= 400 && size.height >= 300 {
        Some(WindowBounds {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
            maximized,
        })
    } else {
        last_normal.map(|mut b| {
            b.maximized = maximized;
            b
        })
    }
}

fn persist_window_bounds(app: &AppHandle, win: &tauri::WebviewWindow) {
    if let Some(bounds) = capture_window_bounds(app, win) {
        if let Some(state) = app.try_state::<AppState>() {
            if let Ok(db) = state.db.lock() {
                let _ = db.save_window_bounds(&bounds);
            }
        }
    }
}

fn attach_main_window_state_listener(app: &AppHandle, win: &tauri::WebviewWindow) {
    let handle = app.clone();
    let win_clone = win.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            if !win_clone.is_visible().unwrap_or(false)
                || win_clone.is_minimized().unwrap_or(false)
                || win_clone.is_maximized().unwrap_or(false)
            {
                return;
            }
            if let (Ok(pos), Ok(size)) = (win_clone.outer_position(), win_clone.inner_size()) {
                if size.width >= 400 && size.height >= 300 {
                    if let Some(state) = handle.try_state::<AppState>() {
                        if let Ok(mut guard) = state.last_normal_window_bounds.lock() {
                            *guard = Some(WindowBounds {
                                x: pos.x,
                                y: pos.y,
                                width: size.width,
                                height: size.height,
                                maximized: false,
                            });
                        }
                    }
                }
            }
        }
        WindowEvent::CloseRequested { .. } => {
            persist_window_bounds(&handle, &win_clone);
        }
        WindowEvent::Destroyed => {
            if let Some(state) = handle.try_state::<AppState>() {
                state.main_window_ready.store(false, Ordering::SeqCst);
            }
        }
        _ => {}
    });
}

pub fn update_tray_tooltip(app: &AppHandle) {
    let unread = app
        .try_state::<AppState>()
        .and_then(|s| s.db.lock().ok().and_then(|db| db.get_unread_counts().ok()))
        .map(|(total, _, _)| total)
        .unwrap_or(0);
    let text = if unread > 0 {
        format!("Gotify Desktop · {unread} 条未读")
    } else {
        "Gotify Desktop".to_string()
    };
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some(text));
    }
}

pub fn show_or_recreate_main_window(app: &AppHandle) {
    open_main_window_and_select(app, 0);
}

pub async fn reveal_main_window(app: &AppHandle) {
    let _guard = main_window_lock().lock().await;
    if let Some(win) = app.get_webview_window("main") {
        if let Some(state) = app.try_state::<AppState>() {
            state.main_window_ready.store(true, Ordering::SeqCst);
        }
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub fn open_main_window_and_select(app: &AppHandle, message_id: i64) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let _guard = main_window_lock().lock().await;

        if let Some(win) = handle.get_webview_window("main") {
            let is_ready = handle
                .try_state::<AppState>()
                .map(|s| s.main_window_ready.load(Ordering::SeqCst))
                .unwrap_or(true);
            if is_ready {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
                if message_id > 0 {
                    let _ = win.emit("gotify://select-message", message_id);
                }
            } else if message_id > 0 {
                if let Some(state) = handle.try_state::<AppState>() {
                    if let Ok(mut pending) = state.pending_select_message_id.lock() {
                        *pending = Some(message_id);
                    }
                }
            }
            return;
        }

        if message_id > 0 {
            if let Some(state) = handle.try_state::<AppState>() {
                if let Ok(mut pending) = state.pending_select_message_id.lock() {
                    *pending = Some(message_id);
                }
            }
        }

        if let Some(state) = handle.try_state::<AppState>() {
            state.main_window_ready.store(false, Ordering::SeqCst);
        }

        let (saved_bounds, theme) = handle
            .try_state::<AppState>()
            .and_then(|s| {
                s.db.lock().ok().map(|db| {
                    let b = db.get_window_bounds().ok().flatten();
                    let t = db
                        .get_settings()
                        .map(|cfg| cfg.theme)
                        .unwrap_or_else(|_| "system".to_string());
                    (b, t)
                })
            })
            .unwrap_or_else(|| (None, "system".to_string()));

        let matched_monitor = saved_bounds
            .as_ref()
            .and_then(|b| find_monitor_for_bounds(&handle, b));

        let mut builder = WebviewWindowBuilder::new(
            &handle,
            "main",
            WebviewUrl::App("index.html".into()),
        )
        .title("Gotify Desktop")
        .min_inner_size(960.0, 620.0)
        .resizable(true)
        .decorations(false)
        .visible(false);

        if theme == "dark" {
            builder = builder.background_color(Color(11, 17, 32, 255));
        } else if theme == "light" {
            builder = builder.background_color(Color(248, 250, 252, 255));
        }

        if let (Some(bounds), Some(mon)) = (&saved_bounds, &matched_monitor) {
            let scale = mon.scale_factor();
            builder = builder
                .inner_size(
                    (bounds.width as f64 / scale).max(960.0),
                    (bounds.height as f64 / scale).max(620.0),
                )
                .position(bounds.x as f64 / scale, bounds.y as f64 / scale);
        } else {
            builder = builder.inner_size(1280.0, 800.0).center();
        }

        if let Ok(win) = builder.build() {
            if let Some(bounds) = &saved_bounds {
                if matched_monitor.is_some() {
                    let _ = win.set_size(PhysicalSize::new(bounds.width, bounds.height));
                    let _ = win.set_position(PhysicalPosition::new(bounds.x, bounds.y));
                }
                if bounds.maximized {
                    let _ = win.maximize();
                }
            } else if let (Ok(pos), Ok(size)) = (win.outer_position(), win.inner_size()) {
                if size.width >= 400 && size.height >= 300 {
                    if let Some(state) = handle.try_state::<AppState>() {
                        if let Ok(mut guard) = state.last_normal_window_bounds.lock() {
                            if guard.is_none() {
                                *guard = Some(WindowBounds {
                                    x: pos.x,
                                    y: pos.y,
                                    width: size.width,
                                    height: size.height,
                                    maximized: false,
                                });
                            }
                        }
                    }
                }
            }
            attach_main_window_state_listener(&handle, &win);

            let fallback_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1000)).await;
                let still_hidden = fallback_handle
                    .try_state::<AppState>()
                    .map(|s| !s.main_window_ready.load(Ordering::SeqCst))
                    .unwrap_or(false);
                if still_hidden && fallback_handle.get_webview_window("main").is_some() {
                    reveal_main_window(&fallback_handle).await;
                }
            });
        }
    });
}

pub fn close_toast_window_async(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(45)).await;
        let _guard = toast_window_lock().lock().await;
        let is_empty = handle
            .try_state::<AppState>()
            .and_then(|s| s.toast_queue.lock().ok().map(|g| g.is_empty()))
            .unwrap_or(true);
        if is_empty {
            if let Some(win) = handle.get_webview_window("toast") {
                let _ = win.close();
            }
        }
    });
}

pub fn show_toast_popup(app: &AppHandle, payload: ToastNotificationPayload) {
    let mut queue_state = ToastQueueState {
        items: vec![payload.clone()],
        sound_enabled: false,
        auto_mark_read_on_otp_copy: true,
    };

    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(db) = state.db.lock() {
            if let Ok(settings) = db.get_settings() {
                queue_state.sound_enabled = settings.notification_sound;
                queue_state.auto_mark_read_on_otp_copy = settings.auto_mark_read_on_otp_copy;
            }
        }
        if let Ok(mut guard) = state.toast_queue.lock() {
            guard.retain(|item| item.message_id != payload.message_id);
            guard.push_front(payload.clone());
            while guard.len() > 20 {
                guard.pop_back();
            }
            queue_state.items = guard.iter().cloned().collect();
        }
    }

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let _guard = toast_window_lock().lock().await;

        if let Some(win) = handle.get_webview_window("toast") {
            let _ = win.emit("gotify://toast-queue", &queue_state);
            let _ = win.show();
            return;
        }

        let toast_w = 410.0;
        let toast_h = 224.0;

        let mut pos: Option<(f64, f64)> = None;
        if let Ok(Some(monitor)) = handle.primary_monitor() {
            let scale = monitor.scale_factor();
            let wa = monitor.work_area();
            let right = (wa.position.x + wa.size.width as i32) as f64 / scale;
            let bottom = (wa.position.y + wa.size.height as i32) as f64 / scale;
            pos = Some(((right - toast_w - 16.0).max(0.0), (bottom - toast_h - 16.0).max(0.0)));
        }

        let mut builder = WebviewWindowBuilder::new(
            &handle,
            "toast",
            WebviewUrl::App("index.html?view=toast".into()),
        )
        .title("Gotify 通知")
        .inner_size(toast_w, toast_h)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false);

        if let Some((x, y)) = pos {
            builder = builder.position(x, y);
        }

        if let Ok(win) = builder.build() {
            let _ = win.show();
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
        if !args.iter().any(|a| a == "--silent") {
            show_or_recreate_main_window(app);
        }
    }));

    let app = builder
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--silent"]),
        ))
        .setup(|app| {
            let app_dir = app.path().app_data_dir()?;
            let (active_db_path, default_db_path, is_custom) = resolve_initial_db_path(&app_dir);
            let database = match Database::open(&active_db_path) {
                Ok(db) => db,
                Err(_err) if is_custom => {
                    Database::open(&default_db_path).map_err(|e| std::io::Error::other(e))?
                }
                Err(e) => return Err(std::io::Error::other(e).into()),
            };
            let initial_settings = database.get_settings().unwrap_or_default();
            let initial_bounds = database.get_window_bounds().unwrap_or(None);
            let initial_latest_otp = database
                .find_latest_otp_source(20)
                .ok()
                .and_then(|rows| {
                    rows.into_iter().find_map(|(id, title, msg)| {
                        otp::extract_otp(&title, &msg).map(|code| (code, id))
                    })
                });

            let db_arc = Arc::new(Mutex::new(database));
            let ws_arc = Arc::new(WsManager::new());

            app.manage(AppState {
                db: db_arc.clone(),
                ws: ws_arc.clone(),
                toast_queue: Arc::new(Mutex::new(VecDeque::new())),
                pending_select_message_id: Arc::new(Mutex::new(None)),
                last_normal_window_bounds: Arc::new(Mutex::new(initial_bounds)),
                latest_otp: Arc::new(Mutex::new(initial_latest_otp.clone())),
                main_window_ready: Arc::new(AtomicBool::new(false)),
            });
            app.manage(TrayQuitFlag(AtomicBool::new(false)));

            // 仅在非静默启动时按需创建主窗口；开机自启带 --silent 且开启静默启动时不创建任何窗口
            let has_silent_flag = std::env::args().any(|a| a == "--silent");
            if !(has_silent_flag && initial_settings.silent_start) {
                show_or_recreate_main_window(app.handle());
            }

            // 创建系统托盘与菜单
            let show_item = MenuItem::with_id(app, "show", "打开主界面", true, None::<&str>)?;
            let otp_label = match &initial_latest_otp {
                Some((code, _)) => format!("复制最近验证码 ({code})"),
                None => "复制最近验证码（暂无）".to_string(),
            };
            let copy_otp_item = MenuItem::with_id(
                app,
                "copy-otp",
                otp_label,
                initial_latest_otp.is_some(),
                None::<&str>,
            )?;
            let pause_label = if initial_settings.notifications_paused {
                "恢复系统通知"
            } else {
                "暂停系统通知"
            };
            let pause_item = MenuItem::with_id(app, "pause", pause_label, true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出程序", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &copy_otp_item, &pause_item, &quit_item])?;

            app.manage(TrayMenuHandles {
                pause_item: pause_item.clone(),
                copy_otp_item: copy_otp_item.clone(),
            });

            let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                .menu(&menu)
                .tooltip("Gotify Desktop")
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => show_or_recreate_main_window(app),
                    "copy-otp" => {
                        let state = app.state::<AppState>();
                        let entry = state.latest_otp.lock().ok().and_then(|g| g.clone());
                        if let Some((code, msg_id)) = entry {
                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                let _ = cb.set_text(code);
                            }
                            let auto_read = state
                                .db
                                .lock()
                                .ok()
                                .and_then(|db| db.get_settings().ok())
                                .map(|s| s.auto_mark_read_on_otp_copy)
                                .unwrap_or(true);
                            if auto_read && msg_id > 0 {
                                if let Ok(db) = state.db.lock() {
                                    let _ = db.set_message_read(msg_id, true);
                                }
                                update_tray_tooltip(app);
                                let _ = app.emit("gotify://message-read", (msg_id, true));
                            }
                        }
                    }
                    "pause" => {
                        let state = app.state::<AppState>();
                        let mut s = state.db.lock().unwrap().get_settings().unwrap_or_default();
                        s.notifications_paused = !s.notifications_paused;
                        let _ = state.db.lock().unwrap().save_settings(&s);
                        sync_tray_pause_menu(app, s.notifications_paused);
                        let _ = app.emit("gotify://settings-changed", &s);
                    }
                    "quit" => {
                        if let Some(win) = app.get_webview_window("main") {
                            persist_window_bounds(app, &win);
                        }
                        app.state::<TrayQuitFlag>().0.store(true, Ordering::SeqCst);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_or_recreate_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            tray_builder.build(app)?;
            update_tray_tooltip(app.handle());

            // 启动后台 WebSocket 长连接任务
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                ws_arc.start_all(handle, db_arc).await;
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_servers,
            commands::add_server,
            commands::update_server,
            commands::reconnect_server,
            commands::delete_server,
            commands::sync_server_apps,
            commands::list_applications,
            commands::create_application,
            commands::update_application,
            commands::delete_application,
            commands::upload_application_image,
            commands::delete_application_image,
            commands::regenerate_application_token,
            commands::set_manual_app_token,
            commands::reveal_app_token,
            commands::list_clients,
            commands::delete_client,
            commands::query_messages,
            commands::set_message_read,
            commands::set_message_starred,
            commands::mark_all_read,
            commands::delete_message,
            commands::clean_read_messages,
            commands::preview_clear_local_messages,
            commands::clear_local_messages,
            commands::clear_server_messages,
            commands::send_message,
            commands::sync_history_messages,
            commands::export_messages_to_file,
            commands::backup_database_to_file,
            commands::copy_to_clipboard,
            commands::get_toast_queue,
            commands::dismiss_toast_item,
            commands::dismiss_toast,
            commands::send_test_notification,
            commands::open_main_with_message,
            commands::show_main_window,
            commands::take_pending_select_message,
            commands::get_unread_counts,
            commands::get_storage_stats,
            commands::get_app_version,
            commands::get_storage_path_info,
            commands::inspect_storage_dir,
            commands::change_storage_dir,
            commands::open_storage_dir,
            commands::get_settings,
            commands::save_settings,
        ])
        .build(tauri::generate_context!())
        .expect("构建 Tauri 应用失败");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            let should_quit = app_handle
                .state::<TrayQuitFlag>()
                .0
                .load(Ordering::SeqCst);
            if !should_quit {
                let close_to_tray = app_handle
                    .state::<AppState>()
                    .db
                    .lock()
                    .ok()
                    .and_then(|db| db.get_settings().ok())
                    .map(|s| s.close_to_tray)
                    .unwrap_or(true);
                if close_to_tray {
                    // 阻止进程退出：窗口已被销毁释放内存，仅保留 Rust 后台托盘运行
                    api.prevent_exit();
                }
            }
        }
    });
}

#[cfg(test)]
mod e2e_tests {
    use super::*;
    use futures_util::StreamExt;
    use serde_json::json;
    use std::collections::HashSet;
    use tokio_tungstenite::{connect_async, tungstenite::Message};

    /// Real-server end-to-end verification test.
    /// Run manually with GOTIFY_TEST_URL, GOTIFY_TEST_USER, GOTIFY_TEST_PASS env vars.
    #[tokio::test]
    #[ignore = "requires live Gotify server credentials in env vars"]
    async fn e2e_live_verification() {
        let raw_url = std::env::var("GOTIFY_TEST_URL").expect("GOTIFY_TEST_URL");
        let user = std::env::var("GOTIFY_TEST_USER").expect("GOTIFY_TEST_USER");
        let pass = std::env::var("GOTIFY_TEST_PASS").expect("GOTIFY_TEST_PASS");
        let base_url = gotify::normalize_base_url(&raw_url).expect("normalize_base_url");

        // Record existing client IDs so cleanup only removes the client we create
        let before_clients =
            gotify::fetch_clients(&base_url, Some(&user), Some(&pass), None, false)
                .await
                .expect("fetch_clients before");
        let before_ids: HashSet<i64> = before_clients.into_iter().map(|c| c.id).collect();

        // 1. Password login + auto client registration + app list fetch
        let (logged_user, client_token, apps) =
            gotify::login_with_password(&base_url, &user, &pass, false)
                .await
                .expect("login_with_password");
        assert_eq!(logged_user.name, user);
        assert!(!client_token.is_empty());
        println!("LOGIN OK: user={}, existing_apps={}", logged_user.name, apps.len());

        // Find newly created client ID for cleanup later
        let after_clients =
            gotify::fetch_clients(&base_url, Some(&user), Some(&pass), None, false)
                .await
                .expect("fetch_clients after");
        let created_client_ids: Vec<i64> = after_clients
            .into_iter()
            .filter(|c| !before_ids.contains(&c.id))
            .map(|c| c.id)
            .collect();
        assert!(
            !created_client_ids.is_empty(),
            "expected a new client to be registered"
        );

        // 2. Verify token-only authentication
        let (tok_user, tok_apps) = gotify::verify_client_token(&base_url, &client_token, false)
            .await
            .expect("verify_client_token");
        assert_eq!(tok_user.name, user);
        println!("TOKEN VERIFY OK: apps_visible={}", tok_apps.len());

        // 3. Create temporary application
        let server_id = "e2e-srv";
        let (tmp_app, tmp_app_tok_opt) = gotify::create_application(
            &base_url,
            &user,
            &pass,
            server_id,
            "__e2e_verify_tmp__",
            "Temporary E2E verification app",
            3,
            false,
        )
        .await
        .expect("create_application");
        let tmp_app_tok = tmp_app_tok_opt.expect("created app must include token");
        println!("CREATE APP OK: remote_id={}", tmp_app.remote_id);

        // 3b. Verify update_application, upload/delete app image, and regenerate_application_token
        gotify::update_application(
            &base_url,
            Some(&user),
            Some(&pass),
            None,
            tmp_app.remote_id,
            "__e2e_verify_tmp__",
            "Updated E2E description",
            6,
            false,
        )
        .await
        .expect("update_application");
        println!("UPDATE APP OK");

        let tiny_png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let tiny_png = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            tiny_png_b64,
        )
        .unwrap();
        let uploaded_app = gotify::upload_application_image(
            &base_url,
            Some(&user),
            Some(&pass),
            None,
            server_id,
            tmp_app.remote_id,
            "icon.png",
            "image/png",
            tiny_png,
            false,
        )
        .await
        .expect("upload_application_image");
        assert!(uploaded_app.image_url.is_some());
        gotify::delete_application_image(
            &base_url,
            Some(&user),
            Some(&pass),
            None,
            tmp_app.remote_id,
            false,
        )
        .await
        .expect("delete_application_image");
        println!("UPLOAD & DELETE APP IMAGE OK");

        let regenerated_tok = gotify::regenerate_application_token(
            &base_url,
            &user,
            &pass,
            tmp_app.remote_id,
            false,
        )
        .await
        .expect("regenerate_application_token");
        assert_ne!(regenerated_tok, tmp_app_tok);
        let tmp_app_tok = regenerated_tok;
        println!("REGENERATE APP TOKEN OK");

        // 4. Open real WebSocket /stream connection using rustls
        let mut parsed = url::Url::parse(&base_url).unwrap();
        parsed
            .set_scheme(if parsed.scheme() == "https" { "wss" } else { "ws" })
            .unwrap();
        parsed.set_path(&format!("{}/stream", parsed.path().trim_end_matches('/')));
        parsed.query_pairs_mut().append_pair("token", &client_token);

        let (ws_stream, _) = connect_async(parsed.as_str())
            .await
            .expect("connect_async WebSocket");
        let (_, mut ws_read) = ws_stream.split();
        println!("WEBSOCKET CONNECTED OK");

        // 5. Send message with Markdown & extras
        let marker = format!("E2E_VERIFY_{}", chrono::Utc::now().timestamp_millis());
        let extras = json!({
            "client::display": { "contentType": "text/markdown" },
            "client::notification": {
                "click": { "url": "https://gotify.net" }
            }
        });
        let sent = gotify::send_message(
            &base_url,
            gotify::SendAuth::AppToken(&tmp_app_tok),
            Some("E2E 自动化验证"),
            &format!("验证标识: **{marker}**"),
            5,
            Some(extras.clone()),
            false,
        )
        .await
        .expect("send_message with app token");
        assert_eq!(sent.appid, tmp_app.remote_id);
        println!("SEND MESSAGE (AppToken) OK: remote_msg_id={}", sent.id);

        // 5b. Verify Gotify v3 fallback sending via ClientToken + appid
        let sent_via_client = gotify::send_message(
            &base_url,
            gotify::SendAuth::ClientToken(&client_token, tmp_app.remote_id),
            Some("E2E ClientToken 发送验证"),
            &format!("ClientToken 发送标识: **{marker}**"),
            4,
            Some(extras),
            false,
        )
        .await
        .expect("send_message with client token + appid");
        assert_eq!(sent_via_client.appid, tmp_app.remote_id);
        println!(
            "SEND MESSAGE (ClientToken+appid) OK: remote_msg_id={}",
            sent_via_client.id
        );

        // 6. Receive message over live WebSocket
        let received = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while let Some(frame) = ws_read.next().await {
                if let Ok(Message::Text(txt)) = frame {
                    if let Ok(m) = serde_json::from_str::<gotify::GotifyMessage>(&txt) {
                        if m.id == sent.id {
                            return m;
                        }
                    }
                }
            }
            panic!("WebSocket stream ended before receiving test message");
        })
        .await
        .expect("WebSocket receive timeout");
        assert!(received.message.contains(&marker));
        println!("WEBSOCKET RECEIVE OK: remote_msg_id={}", received.id);

        // 7. Fetch via REST (both global and /application/{id}/message) & persist to temp SQLite DB
        let recent = gotify::fetch_recent_messages(&base_url, &client_token, 10, false)
            .await
            .expect("fetch_recent_messages");
        assert!(recent.iter().any(|m| m.id == sent.id));

        let app_page = gotify::fetch_messages_page(
            &base_url,
            &client_token,
            Some(tmp_app.remote_id),
            10,
            None,
            false,
        )
        .await
        .expect("fetch_messages_page for app");
        assert!(app_page.iter().any(|m| m.id == sent.id));

        let mut db_path = std::env::temp_dir();
        db_path.push(format!("gotify_e2e_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db_path);
        {
            let db = Database::open(&db_path).expect("open e2e sqlite");
            db.insert_server(&models::ServerDto {
                id: server_id.into(),
                name: "E2E".into(),
                url: base_url.clone(),
                auth_mode: "password".into(),
                username: Some(user.clone()),
                status: "online".into(),
                last_error: None,
                min_priority: None,
                enabled: true,
                allow_insecure_tls: false,
                last_synced_remote_id: 0,
                created_at: chrono::Utc::now().to_rfc3339(),
            })
            .unwrap();
            db.upsert_applications(server_id, std::slice::from_ref(&tmp_app))
                .unwrap();
            let (dto, is_new) = db
                .upsert_message(
                    server_id,
                    received.appid,
                    received.id,
                    received.title.as_deref().unwrap_or(""),
                    &received.message,
                    received.priority.unwrap_or(0),
                    received.extras.as_ref(),
                    "received",
                    false,
                    &received.date,
                )
                .unwrap();
            assert!(is_new);
            assert_eq!(dto.app_id.as_deref(), Some(tmp_app.id.as_str()));

            let queried = db
                .query_messages(&models::QueryMessagesRequest {
                    server_id: Some(server_id.into()),
                    app_id: Some(tmp_app.id.clone()),
                    filter: "high".into(),
                    search: Some(marker.clone()),
                    start_ts: None,
                    end_ts: None,
                    limit: Some(10),
                    offset: Some(0),
                })
                .unwrap();
            assert_eq!(queried.len(), 1);
            assert!(!queried[0].is_starred);
        }
        let _ = std::fs::remove_file(&db_path);
        println!("SQLITE PERSIST & QUERY OK");

        // 8. Verify password check + delete_all_remote_messages on temp app, and cleanup
        assert!(
            gotify::verify_user_password(&base_url, &user, "__wrong_password__", false)
                .await
                .is_err(),
            "wrong password should fail verification"
        );
        gotify::verify_user_password(&base_url, &user, &pass, false)
            .await
            .expect("correct password should pass verification");
        gotify::delete_all_remote_messages(&base_url, &user, &pass, Some(tmp_app.remote_id), false)
            .await
            .expect("delete_all_remote_messages for temp app");
        gotify::delete_application(&base_url, &user, &pass, tmp_app.remote_id, false)
            .await
            .expect("delete_application");
        for cid in created_client_ids {
            gotify::delete_client(&base_url, &user, &pass, cid, false)
                .await
                .expect("delete_client");
        }
        println!("CLEANUP OK");
    }
}
