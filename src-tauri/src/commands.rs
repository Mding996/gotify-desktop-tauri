use crate::db::Database;
use crate::gotify::{self, SendAuth};
use crate::models::{
    AddServerRequest, AppSettings, ApplicationDto, ChangeStorageDirRequest,
    ClearLocalMessagesRequest, ClearServerMessagesRequest, ClearServerMessagesResult, ClientDto,
    CreateAppRequest, CreateAppResult, ExportMessagesRequest, MessageDto, QueryMessagesRequest,
    RegenerateAppTokenRequest, SendMessageRequest, ServerDto, SetManualAppTokenRequest,
    StorageDirInspectDto, StoragePathInfoDto, StorageStatsDto, SyncHistoryRequest,
    SyncHistoryResult, ToastNotificationPayload, ToastQueueState, UpdateAppRequest,
    UpdateServerRequest, UploadAppImageRequest, WindowBounds,
};
use crate::secrets::{
    app_token_key, delete_secret, get_secret, mask_token, server_client_token_key,
    server_password_key, set_secret,
};
use crate::ws::WsManager;
use base64::Engine;
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    pub db: Arc<Mutex<Database>>,
    pub ws: Arc<WsManager>,
    pub toast_queue: Arc<Mutex<VecDeque<ToastNotificationPayload>>>,
    pub pending_select_message_id: Arc<Mutex<Option<i64>>>,
    pub last_normal_window_bounds: Arc<Mutex<Option<WindowBounds>>>,
    pub latest_otp: Arc<Mutex<Option<(String, i64)>>>,
    pub main_window_ready: Arc<AtomicBool>,
}

#[tauri::command]
pub fn list_servers(state: State<'_, AppState>) -> Result<Vec<ServerDto>, String> {
    let db = state.db.lock().unwrap();
    db.list_servers()
}

#[tauri::command]
pub async fn add_server(
    app: AppHandle,
    state: State<'_, AppState>,
    req: AddServerRequest,
) -> Result<ServerDto, String> {
    let base_url = gotify::normalize_base_url(&req.url)?;
    let server_id = format!("srv-{}", Utc::now().timestamp_millis());
    let created_at = Utc::now().to_rfc3339();

    let (username, client_token, apps_with_tokens) = match req.auth_mode.as_str() {
        "password" => {
            let user = req
                .username
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "请输入用户名".to_string())?;
            let pass = req
                .password
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "请输入密码".to_string())?;
            let (u, ctok, apps) =
                gotify::login_with_password(&base_url, user, pass, req.allow_insecure_tls).await?;
            set_secret(&server_password_key(&server_id), pass)?;
            set_secret(&server_client_token_key(&server_id), &ctok)?;
            (Some(u.name), ctok, apps)
        }
        "token" => {
            let ctok = req
                .client_token
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "请输入 Client Token".to_string())?;
            let (u, apps) =
                gotify::verify_client_token(&base_url, ctok, req.allow_insecure_tls).await?;
            set_secret(&server_client_token_key(&server_id), ctok)?;
            (Some(u.name), ctok.to_string(), apps)
        }
        _ => return Err("不支持的认证模式".to_string()),
    };

    let server = ServerDto {
        id: server_id.clone(),
        name: req.name.trim().to_string(),
        url: base_url,
        auth_mode: req.auth_mode,
        username,
        status: "connecting".to_string(),
        last_error: None,
        min_priority: None,
        enabled: true,
        allow_insecure_tls: req.allow_insecure_tls,
        last_synced_remote_id: 0,
        created_at,
    };

    let mut apps_to_save = Vec::with_capacity(apps_with_tokens.len());
    for (mut dto, maybe_tok) in apps_with_tokens {
        dto.server_id = server_id.clone();
        dto.id = format!("{}:{}", server_id, dto.remote_id);
        if let Some(tok) = maybe_tok {
            let _ = set_secret(&app_token_key(&server_id, dto.remote_id), &tok);
        }
        apps_to_save.push(dto);
    }

    {
        let db = state.db.lock().unwrap();
        db.insert_server(&server)?;
        db.upsert_applications(&server_id, &apps_to_save)?;
    }

    let _ = client_token; // 已存入系统凭据库，由 WsManager 读取
    state
        .ws
        .start_server(app, state.db.clone(), server.clone())
        .await;

    Ok(server)
}

#[tauri::command]
pub async fn update_server(
    app: AppHandle,
    state: State<'_, AppState>,
    req: UpdateServerRequest,
) -> Result<(), String> {
    let existing = {
        let db = state.db.lock().unwrap();
        db.get_server(&req.id)?
            .ok_or_else(|| "服务器不存在".to_string())?
    };

    let target_name = if req.name.trim().is_empty() {
        existing.name.clone()
    } else {
        req.name.trim().to_string()
    };
    let target_url = match req.url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => gotify::normalize_base_url(raw)?,
        None => existing.url.clone(),
    };
    let target_insecure = req.allow_insecure_tls.unwrap_or(existing.allow_insecure_tls);
    let new_pass = req.password.as_deref().filter(|s| !s.is_empty());
    let new_token = req
        .client_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut target_auth_mode = existing.auth_mode.clone();
    let mut target_username = existing.username.clone();
    let mut synced_apps: Option<Vec<(ApplicationDto, Option<String>)>> = None;

    if let Some(pass) = new_pass {
        let user = req
            .username
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| existing.username.as_deref().filter(|s| !s.is_empty()))
            .ok_or_else(|| "更新账号密码凭据时请填写用户名".to_string())?
            .to_string();
        let (u, ctok, apps) =
            gotify::login_with_password(&target_url, &user, pass, target_insecure).await?;
        set_secret(&server_password_key(&existing.id), pass)?;
        set_secret(&server_client_token_key(&existing.id), &ctok)?;
        target_auth_mode = "password".to_string();
        target_username = Some(u.name);
        synced_apps = Some(apps);
    } else if let Some(ctok) = new_token {
        let (u, apps) = gotify::verify_client_token(&target_url, ctok, target_insecure).await?;
        set_secret(&server_client_token_key(&existing.id), ctok)?;
        if req.auth_mode.as_deref() == Some("token") {
            let _ = delete_secret(&server_password_key(&existing.id));
            target_auth_mode = "token".to_string();
        }
        target_username = Some(u.name);
        synced_apps = Some(apps);
    } else if target_url != existing.url || target_insecure != existing.allow_insecure_tls {
        if let Some(ctok) = get_secret(&server_client_token_key(&existing.id))? {
            let (_, apps) =
                gotify::verify_client_token(&target_url, &ctok, target_insecure).await?;
            synced_apps = Some(apps);
        }
    }

    let updated = {
        let db = state.db.lock().unwrap();
        db.update_server_full(
            &existing.id,
            &target_name,
            &target_url,
            &target_auth_mode,
            target_username.as_deref(),
            req.enabled,
            req.min_priority,
            target_insecure,
        )?;
        if let Some(apps_with_tokens) = synced_apps {
            let mut dtos = Vec::with_capacity(apps_with_tokens.len());
            for (mut dto, maybe_tok) in apps_with_tokens {
                dto.server_id = existing.id.clone();
                dto.id = format!("{}:{}", existing.id, dto.remote_id);
                if let Some(tok) = maybe_tok {
                    let _ = set_secret(&app_token_key(&existing.id, dto.remote_id), &tok);
                }
                dtos.push(dto);
            }
            db.upsert_applications(&existing.id, &dtos)?;
        }
        db.get_server(&existing.id)?
    };

    if let Some(srv) = updated {
        if srv.enabled {
            state.ws.start_server(app, state.db.clone(), srv).await;
        } else {
            state.ws.stop_server(&srv.id).await;
            let db = state.db.lock().unwrap();
            db.update_server_status(&srv.id, "disabled", None)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn reconnect_server(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
) -> Result<(), String> {
    let srv = {
        let db = state.db.lock().unwrap();
        db.get_server(&server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?
    };
    if !srv.enabled {
        return Err("该服务器已禁用，请先开启后台 WebSocket 接收".to_string());
    }
    state.ws.start_server(app, state.db.clone(), srv).await;
    Ok(())
}

#[tauri::command]
pub async fn delete_server(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: String,
) -> Result<(), String> {
    state.ws.stop_server(&server_id).await;
    let apps = {
        let db = state.db.lock().unwrap();
        let list = db.list_applications(Some(&server_id))?;
        db.delete_server(&server_id)?;
        list
    };
    let _ = delete_secret(&server_password_key(&server_id));
    let _ = delete_secret(&server_client_token_key(&server_id));
    for a in apps {
        let _ = delete_secret(&app_token_key(&server_id, a.remote_id));
    }
    crate::update_tray_tooltip(&app);
    Ok(())
}

#[tauri::command]
pub async fn sync_server_apps(
    state: State<'_, AppState>,
    server_id: String,
) -> Result<Vec<ApplicationDto>, String> {
    let server = {
        let db = state.db.lock().unwrap();
        db.get_server(&server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?
    };
    let client = gotify::build_client(server.allow_insecure_tls)?;
    let apps_with_tokens = if server.auth_mode == "password" {
        let user = server.username.as_deref().unwrap_or("");
        let pass = get_secret(&server_password_key(&server_id))?
            .ok_or_else(|| "未找到保存的登录密码".to_string())?;
        gotify::fetch_applications_basic(&client, &server.url, user, &pass, &server_id).await?
    } else {
        let ctok = get_secret(&server_client_token_key(&server_id))?
            .ok_or_else(|| "未找到 Client Token".to_string())?;
        gotify::fetch_applications_token(&client, &server.url, &ctok, &server_id).await?
    };

    let mut dtos = Vec::with_capacity(apps_with_tokens.len());
    for (dto, maybe_tok) in apps_with_tokens {
        if let Some(tok) = maybe_tok {
            let _ = set_secret(&app_token_key(&server_id, dto.remote_id), &tok);
        }
        dtos.push(dto);
    }

    let db = state.db.lock().unwrap();
    db.upsert_applications(&server_id, &dtos)?;
    db.list_applications(Some(&server_id))
}

#[tauri::command]
pub fn list_applications(
    state: State<'_, AppState>,
    server_id: Option<String>,
) -> Result<Vec<ApplicationDto>, String> {
    let db = state.db.lock().unwrap();
    db.list_applications(server_id.as_deref())
}

#[tauri::command]
pub async fn create_application(
    state: State<'_, AppState>,
    req: CreateAppRequest,
) -> Result<CreateAppResult, String> {
    let server = {
        let db = state.db.lock().unwrap();
        db.get_server(&req.server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?
    };
    if server.auth_mode != "password" {
        return Err("仅 Token 模式不支持创建远程应用，请改用账号密码登录".to_string());
    }
    let user = server.username.as_deref().unwrap_or("");
    let pass = get_secret(&server_password_key(&server.id))?
        .ok_or_else(|| "未找到服务器密码".to_string())?;

    let (dto, maybe_tok) = gotify::create_application(
        &server.url,
        user,
        &pass,
        &server.id,
        req.name.trim(),
        req.description.as_deref().unwrap_or(""),
        req.default_priority.unwrap_or(0),
        server.allow_insecure_tls,
    )
    .await?;

    if let Some(ref tok) = maybe_tok {
        let _ = set_secret(&app_token_key(&server.id, dto.remote_id), tok);
    }

    let db = state.db.lock().unwrap();
    db.upsert_applications(&server.id, std::slice::from_ref(&dto))?;
    Ok(CreateAppResult {
        app: dto,
        token: maybe_tok,
    })
}

#[tauri::command]
pub async fn update_application(
    state: State<'_, AppState>,
    req: UpdateAppRequest,
) -> Result<(), String> {
    let (server, app) = {
        let db = state.db.lock().unwrap();
        let s = db
            .get_server(&req.server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?;
        let a = db
            .get_application(&req.app_id)?
            .ok_or_else(|| "应用不存在".to_string())?;
        (s, a)
    };

    let desc = req.description.as_deref().unwrap_or("");
    let def_p = req.default_priority.unwrap_or(app.default_priority);

    if server.auth_mode == "password" {
        let user = server.username.as_deref().unwrap_or("");
        let pass = get_secret(&server_password_key(&server.id))?
            .ok_or_else(|| "未找到服务器密码".to_string())?;
        gotify::update_application(
            &server.url,
            Some(user),
            Some(&pass),
            None,
            app.remote_id,
            req.name.trim(),
            desc,
            def_p,
            server.allow_insecure_tls,
        )
        .await?;
    } else if let Some(ctok) = get_secret(&server_client_token_key(&server.id))? {
        gotify::update_application(
            &server.url,
            None,
            None,
            Some(&ctok),
            app.remote_id,
            req.name.trim(),
            desc,
            def_p,
            server.allow_insecure_tls,
        )
        .await?;
    }

    let db = state.db.lock().unwrap();
    db.update_application_local(&req.app_id, req.name.trim(), desc, def_p, req.min_priority)
}

#[tauri::command]
pub async fn upload_application_image(
    state: State<'_, AppState>,
    req: UploadAppImageRequest,
) -> Result<ApplicationDto, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(req.data_base64.trim())
        .map_err(|e| format!("图片编码解析失败: {e}"))?;
    if bytes.is_empty() {
        return Err("图片内容不能为空".to_string());
    }
    if bytes.len() > 5 * 1024 * 1024 {
        return Err("图片大小不能超过 5 MB".to_string());
    }

    let (server, app) = {
        let db = state.db.lock().unwrap();
        let s = db
            .get_server(&req.server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?;
        let a = db
            .get_application(&req.app_id)?
            .ok_or_else(|| "应用不存在".to_string())?;
        (s, a)
    };

    let updated = if server.auth_mode == "password" {
        let user = server.username.as_deref().unwrap_or("");
        let pass = get_secret(&server_password_key(&server.id))?
            .ok_or_else(|| "未找到服务器密码".to_string())?;
        gotify::upload_application_image(
            &server.url,
            Some(user),
            Some(&pass),
            None,
            &server.id,
            app.remote_id,
            &req.file_name,
            &req.mime_type,
            bytes,
            server.allow_insecure_tls,
        )
        .await?
    } else {
        let ctok = get_secret(&server_client_token_key(&server.id))?
            .ok_or_else(|| "未找到 Client Token".to_string())?;
        gotify::upload_application_image(
            &server.url,
            None,
            None,
            Some(&ctok),
            &server.id,
            app.remote_id,
            &req.file_name,
            &req.mime_type,
            bytes,
            server.allow_insecure_tls,
        )
        .await?
    };

    let db = state.db.lock().unwrap();
    db.update_application_image_url(&req.app_id, updated.image_url.as_deref())?;
    db.get_application(&req.app_id)?
        .ok_or_else(|| "更新应用图标后读取记录失败".to_string())
}

#[tauri::command]
pub async fn delete_application_image(
    state: State<'_, AppState>,
    server_id: String,
    app_id: String,
) -> Result<(), String> {
    let (server, app) = {
        let db = state.db.lock().unwrap();
        let s = db
            .get_server(&server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?;
        let a = db
            .get_application(&app_id)?
            .ok_or_else(|| "应用不存在".to_string())?;
        (s, a)
    };

    if server.auth_mode == "password" {
        let user = server.username.as_deref().unwrap_or("");
        let pass = get_secret(&server_password_key(&server.id))?
            .ok_or_else(|| "未找到服务器密码".to_string())?;
        gotify::delete_application_image(
            &server.url,
            Some(user),
            Some(&pass),
            None,
            app.remote_id,
            server.allow_insecure_tls,
        )
        .await?;
    } else {
        let ctok = get_secret(&server_client_token_key(&server.id))?
            .ok_or_else(|| "未找到 Client Token".to_string())?;
        gotify::delete_application_image(
            &server.url,
            None,
            None,
            Some(&ctok),
            app.remote_id,
            server.allow_insecure_tls,
        )
        .await?;
    }

    let db = state.db.lock().unwrap();
    db.update_application_image_url(&app_id, None)
}

#[tauri::command]
pub async fn regenerate_application_token(
    state: State<'_, AppState>,
    req: RegenerateAppTokenRequest,
) -> Result<String, String> {
    if req.password.is_empty() {
        return Err("请输入服务器登录密码进行校验".to_string());
    }
    let (server, app) = {
        let db = state.db.lock().unwrap();
        let s = db
            .get_server(&req.server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?;
        let a = db
            .get_application(&req.app_id)?
            .ok_or_else(|| "应用不存在".to_string())?;
        (s, a)
    };

    let user = server
        .username
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| req.username.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .ok_or_else(|| "缺少服务器登录用户名，请填写用户名".to_string())?;

    gotify::verify_user_password(&server.url, user, &req.password, server.allow_insecure_tls)
        .await?;

    let new_token = gotify::regenerate_application_token(
        &server.url,
        user,
        &req.password,
        app.remote_id,
        server.allow_insecure_tls,
    )
    .await?;

    set_secret(&app_token_key(&server.id, app.remote_id), &new_token)?;
    let db = state.db.lock().unwrap();
    db.set_application_token_meta(&req.app_id, &mask_token(&new_token))?;
    Ok(new_token)
}

#[tauri::command]
pub async fn delete_application(
    state: State<'_, AppState>,
    server_id: String,
    app_id: String,
) -> Result<(), String> {
    let (server, app) = {
        let db = state.db.lock().unwrap();
        let s = db
            .get_server(&server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?;
        let a = db
            .get_application(&app_id)?
            .ok_or_else(|| "应用不存在".to_string())?;
        (s, a)
    };
    if app.internal {
        return Err("Gotify 内置应用不支持删除".to_string());
    }
    if server.auth_mode != "password" {
        return Err("仅 Token 模式不支持删除远程应用".to_string());
    }
    let user = server.username.as_deref().unwrap_or("");
    let pass = get_secret(&server_password_key(&server.id))?
        .ok_or_else(|| "未找到服务器密码".to_string())?;

    gotify::delete_application(&server.url, user, &pass, app.remote_id, server.allow_insecure_tls)
        .await?;
    let _ = delete_secret(&app_token_key(&server.id, app.remote_id));
    let db = state.db.lock().unwrap();
    db.delete_application_local(&app_id)
}

#[tauri::command]
pub fn set_manual_app_token(
    state: State<'_, AppState>,
    req: SetManualAppTokenRequest,
) -> Result<(), String> {
    let token = req.app_token.trim();
    if token.is_empty() {
        return Err("App Token 不能为空".to_string());
    }
    let app = {
        let db = state.db.lock().unwrap();
        db.get_application(&req.app_id)?
            .ok_or_else(|| "应用不存在".to_string())?
    };
    set_secret(&app_token_key(&req.server_id, app.remote_id), token)?;
    let db = state.db.lock().unwrap();
    db.set_application_token_meta(&req.app_id, &mask_token(token))
}

#[tauri::command]
pub fn reveal_app_token(
    state: State<'_, AppState>,
    server_id: String,
    app_id: String,
) -> Result<String, String> {
    let app = {
        let db = state.db.lock().unwrap();
        db.get_application(&app_id)?
            .ok_or_else(|| "应用不存在".to_string())?
    };
    get_secret(&app_token_key(&server_id, app.remote_id))?
        .ok_or_else(|| "未找到该应用的 App Token".to_string())
}

#[tauri::command]
pub async fn list_clients(
    state: State<'_, AppState>,
    server_id: String,
) -> Result<Vec<ClientDto>, String> {
    let server = {
        let db = state.db.lock().unwrap();
        db.get_server(&server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?
    };
    if server.auth_mode == "password" {
        let user = server.username.as_deref();
        let pass = get_secret(&server_password_key(&server.id))?;
        gotify::fetch_clients(
            &server.url,
            user,
            pass.as_deref(),
            None,
            server.allow_insecure_tls,
        )
        .await
    } else {
        let ctok = get_secret(&server_client_token_key(&server.id))?;
        gotify::fetch_clients(
            &server.url,
            None,
            None,
            ctok.as_deref(),
            server.allow_insecure_tls,
        )
        .await
    }
}

#[tauri::command]
pub async fn delete_client(
    state: State<'_, AppState>,
    server_id: String,
    client_id: i64,
) -> Result<(), String> {
    let server = {
        let db = state.db.lock().unwrap();
        db.get_server(&server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?
    };
    if server.auth_mode != "password" {
        return Err("仅 Token 模式不支持管理远程客户端".to_string());
    }
    let user = server.username.as_deref().unwrap_or("");
    let pass = get_secret(&server_password_key(&server.id))?
        .ok_or_else(|| "未找到服务器密码".to_string())?;
    gotify::delete_client(&server.url, user, &pass, client_id, server.allow_insecure_tls).await
}

#[tauri::command]
pub fn query_messages(
    state: State<'_, AppState>,
    req: QueryMessagesRequest,
) -> Result<Vec<MessageDto>, String> {
    let db = state.db.lock().unwrap();
    db.query_messages(&req)
}

#[tauri::command]
pub fn set_message_read(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    is_read: bool,
) -> Result<(), String> {
    {
        let db = state.db.lock().unwrap();
        db.set_message_read(id, is_read)?;
    }
    crate::update_tray_tooltip(&app);
    let _ = app.emit("gotify://message-read", (id, is_read));
    Ok(())
}

#[tauri::command]
pub fn set_message_starred(
    state: State<'_, AppState>,
    id: i64,
    is_starred: bool,
) -> Result<(), String> {
    let db = state.db.lock().unwrap();
    db.set_message_starred(id, is_starred)
}

#[tauri::command]
pub fn mark_all_read(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: Option<String>,
    app_id: Option<String>,
) -> Result<usize, String> {
    let count = {
        let db = state.db.lock().unwrap();
        db.mark_all_read(server_id.as_deref(), app_id.as_deref())?
    };
    crate::update_tray_tooltip(&app);
    Ok(count)
}

#[tauri::command]
pub async fn delete_message(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    also_delete_remote: bool,
    server_password: Option<String>,
    server_username: Option<String>,
) -> Result<(), String> {
    let (msg, server) = {
        let db = state.db.lock().unwrap();
        let m = db
            .get_message_by_id(id)?
            .ok_or_else(|| "消息不存在".to_string())?;
        let s = db.get_server(&m.server_id)?;
        (m, s)
    };

    if also_delete_remote {
        let srv = server.ok_or_else(|| "所属服务器不存在".to_string())?;
        let pass = server_password
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "删除服务器消息必须输入服务器密码进行校验".to_string())?;
        let user = srv
            .username
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| server_username.as_deref().map(str::trim).filter(|s| !s.is_empty()))
            .ok_or_else(|| "缺少服务器登录用户名，请填写用户名".to_string())?;

        gotify::verify_user_password(&srv.url, user, pass, srv.allow_insecure_tls).await?;
        gotify::delete_remote_message_basic(
            &srv.url,
            user,
            pass,
            msg.remote_msg_id,
            srv.allow_insecure_tls,
        )
        .await?;
    }

    {
        let db = state.db.lock().unwrap();
        db.delete_message_local(id)?;
    }
    crate::update_tray_tooltip(&app);
    Ok(())
}

#[tauri::command]
pub fn clean_read_messages(
    app: AppHandle,
    state: State<'_, AppState>,
    server_id: Option<String>,
) -> Result<usize, String> {
    let count = {
        let db = state.db.lock().unwrap();
        db.clean_read_messages(server_id.as_deref())?
    };
    crate::update_tray_tooltip(&app);
    Ok(count)
}

#[tauri::command]
pub fn preview_clear_local_messages(
    state: State<'_, AppState>,
    req: ClearLocalMessagesRequest,
) -> Result<i64, String> {
    let db = state.db.lock().unwrap();
    db.count_local_messages(&req)
}

#[tauri::command]
pub fn clear_local_messages(
    app: AppHandle,
    state: State<'_, AppState>,
    req: ClearLocalMessagesRequest,
) -> Result<usize, String> {
    let count = {
        let db = state.db.lock().unwrap();
        db.clear_local_messages(&req)?
    };
    crate::update_tray_tooltip(&app);
    Ok(count)
}

#[tauri::command]
pub async fn clear_server_messages(
    app: AppHandle,
    state: State<'_, AppState>,
    req: ClearServerMessagesRequest,
) -> Result<ClearServerMessagesResult, String> {
    if req.password.is_empty() {
        return Err("请输入服务器登录密码进行校验".to_string());
    }

    let (server, remote_app_id) = {
        let db = state.db.lock().unwrap();
        let srv = db
            .get_server(&req.server_id)?
            .ok_or_else(|| "所选服务器不存在".to_string())?;
        let raid = if let Some(aid) = req.app_id.as_deref().filter(|s| !s.is_empty() && *s != "all") {
            let app = db
                .get_application(aid)?
                .ok_or_else(|| "所选应用不存在".to_string())?;
            if app.server_id != srv.id {
                return Err("所选应用不属于该服务器".to_string());
            }
            Some(app.remote_id)
        } else {
            None
        };
        (srv, raid)
    };

    let user = server
        .username
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| req.username.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .ok_or_else(|| "缺少服务器登录用户名，请填写用户名".to_string())?;

    // 1. 强制校验服务器密码
    gotify::verify_user_password(&server.url, user, &req.password, server.allow_insecure_tls)
        .await?;

    // 2. 执行服务端消息清理
    let (bulk_cleared_all, deleted_remote) = if req.start_ts.is_none() && req.end_ts.is_none() {
        gotify::delete_all_remote_messages(
            &server.url,
            user,
            &req.password,
            remote_app_id,
            server.allow_insecure_tls,
        )
        .await?;
        (true, None)
    } else {
        let mut target_ids: Vec<i64> = Vec::new();
        let mut since: Option<i64> = None;
        let max_pages = 50usize;
        let max_deletes = 2000usize;

        for _ in 0..max_pages {
            if target_ids.len() >= max_deletes {
                break;
            }
            let batch = gotify::fetch_messages_page_basic(
                &server.url,
                user,
                &req.password,
                remote_app_id,
                100,
                since,
                server.allow_insecure_tls,
            )
            .await?;
            if batch.is_empty() {
                break;
            }
            let min_id = batch.iter().map(|m| m.id).min();
            let batch_len = batch.len();
            let mut older_than_start = 0usize;

            for msg in batch {
                let msg_ts = chrono::DateTime::parse_from_rfc3339(&msg.date)
                    .map(|dt| dt.timestamp_millis())
                    .unwrap_or_else(|_| chrono::Utc::now().timestamp_millis());
                if let Some(end_ts) = req.end_ts {
                    if msg_ts > end_ts {
                        continue;
                    }
                }
                if let Some(start_ts) = req.start_ts {
                    if msg_ts < start_ts {
                        older_than_start += 1;
                        continue;
                    }
                }
                if target_ids.len() >= max_deletes {
                    break;
                }
                target_ids.push(msg.id);
            }

            if older_than_start == batch_len || batch_len < 100 {
                break;
            }
            match min_id {
                Some(m) if Some(m) != since => since = Some(m),
                _ => break,
            }
        }

        let mut deleted_count = 0usize;
        for msg_id in target_ids {
            gotify::delete_remote_message_basic(
                &server.url,
                user,
                &req.password,
                msg_id,
                server.allow_insecure_tls,
            )
            .await?;
            deleted_count += 1;
        }
        (false, Some(deleted_count))
    };

    // 3. 可选同步清空本地对应范围消息
    let deleted_local = if req.also_clear_local {
        let db = state.db.lock().unwrap();
        db.clear_local_messages(&ClearLocalMessagesRequest {
            server_id: Some(server.id),
            app_id: req.app_id,
            start_ts: req.start_ts,
            end_ts: req.end_ts,
            only_read: false,
            skip_starred: false,
        })?
    } else {
        0
    };
    if deleted_local > 0 {
        crate::update_tray_tooltip(&app);
    }

    Ok(ClearServerMessagesResult {
        deleted_remote,
        deleted_local,
        bulk_cleared_all,
    })
}

#[tauri::command]
pub async fn send_message(
    state: State<'_, AppState>,
    req: SendMessageRequest,
) -> Result<MessageDto, String> {
    let (server, app) = {
        let db = state.db.lock().unwrap();
        let s = db
            .get_server(&req.server_id)?
            .ok_or_else(|| "服务器不存在".to_string())?;
        let a = db
            .get_application(&req.app_id)?
            .ok_or_else(|| "应用不存在".to_string())?;
        (s, a)
    };

    let mut extras_map = serde_json::Map::new();
    extras_map.insert(
        "client::display".to_string(),
        json!({
            "contentType": if req.use_markdown { "text/markdown" } else { "text/plain" }
        }),
    );

    let img = req
        .big_image_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let click = req
        .click_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if img.is_some() || click.is_some() {
        let mut notif = serde_json::Map::new();
        if let Some(u) = img {
            notif.insert("bigImageUrl".to_string(), Value::String(u.to_string()));
        }
        if let Some(c) = click {
            notif.insert("click".to_string(), json!({ "url": c }));
        }
        extras_map.insert("client::notification".to_string(), Value::Object(notif));
    }

    let extras = Some(Value::Object(extras_map));

    let sent = if let Some(app_token) = get_secret(&app_token_key(&server.id, app.remote_id))? {
        gotify::send_message(
            &server.url,
            SendAuth::AppToken(&app_token),
            req.title.as_deref(),
            &req.message,
            req.priority,
            extras.clone(),
            server.allow_insecure_tls,
        )
        .await?
    } else {
        let mut last_err: Option<String> = None;
        let mut sent_msg: Option<gotify::GotifyMessage> = None;

        if let Some(ctok) = get_secret(&server_client_token_key(&server.id))? {
            match gotify::send_message(
                &server.url,
                SendAuth::ClientToken(&ctok, app.remote_id),
                req.title.as_deref(),
                &req.message,
                req.priority,
                extras.clone(),
                server.allow_insecure_tls,
            )
            .await
            {
                Ok(m) => sent_msg = Some(m),
                Err(e) => last_err = Some(e),
            }
        }

        if sent_msg.is_none() && server.auth_mode == "password" {
            if let Some(pass) = get_secret(&server_password_key(&server.id))? {
                let user = server.username.as_deref().unwrap_or("");
                match gotify::send_message(
                    &server.url,
                    SendAuth::Basic(user, &pass, app.remote_id),
                    req.title.as_deref(),
                    &req.message,
                    req.priority,
                    extras.clone(),
                    server.allow_insecure_tls,
                )
                .await
                {
                    Ok(m) => sent_msg = Some(m),
                    Err(e) => last_err = Some(e),
                }
            }
        }

        match sent_msg {
            Some(m) => m,
            None => {
                return Err(format!(
                    "发送失败（{}）。若服务端为 Gotify v2 或未开放 Client 发消息权限，请在「应用与客户端管理」中为该应用填入 App Token",
                    last_err.unwrap_or_else(|| "缺少可用 Token".to_string())
                ));
            }
        }
    };

    let db = state.db.lock().unwrap();
    let (dto, _) = db.upsert_message(
        &server.id,
        sent.appid,
        sent.id,
        sent.title.as_deref().unwrap_or(""),
        &sent.message,
        sent.priority.unwrap_or(req.priority),
        sent.extras.as_ref().or(extras.as_ref()),
        "sent",
        true,
        &sent.date,
    )?;
    let _ = db.update_last_synced_remote_id(&server.id, sent.id);
    Ok(dto)
}

#[tauri::command]
pub fn get_unread_counts(
    state: State<'_, AppState>,
) -> Result<(i64, Vec<(String, i64)>, Vec<(String, i64)>), String> {
    let db = state.db.lock().unwrap();
    db.get_unread_counts()
}

#[tauri::command]
pub fn get_storage_stats(state: State<'_, AppState>) -> Result<StorageStatsDto, String> {
    let db = state.db.lock().unwrap();
    db.get_storage_stats()
}

#[tauri::command]
pub fn get_app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

fn build_storage_path_info(app: &AppHandle, db_path: &Path) -> Result<StoragePathInfoDto, String> {
    let default_db_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("获取默认数据目录失败: {e}"))?;
    let db_dir = db_path.parent().unwrap_or(default_db_dir.as_path());
    let is_custom = !crate::paths_equal(db_dir, &default_db_dir);
    Ok(StoragePathInfoDto {
        db_path: db_path.to_string_lossy().to_string(),
        db_dir: db_dir.to_string_lossy().to_string(),
        default_db_dir: default_db_dir.to_string_lossy().to_string(),
        is_custom,
    })
}

#[tauri::command]
pub fn get_storage_path_info(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StoragePathInfoDto, String> {
    let db_path = state.db.lock().unwrap().db_path().to_path_buf();
    build_storage_path_info(&app, &db_path)
}

#[tauri::command]
pub fn inspect_storage_dir(
    state: State<'_, AppState>,
    target_dir: String,
) -> Result<StorageDirInspectDto, String> {
    let trimmed = target_dir.trim();
    if trimmed.is_empty() {
        return Err("请选择有效的目标目录".to_string());
    }
    let target_path = PathBuf::from(trimmed);
    let target_db_path = target_path.join(crate::DB_FILE_NAME);
    let cur_dir = state
        .db
        .lock()
        .unwrap()
        .db_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let is_same_dir = crate::paths_equal(&target_path, &cur_dir);
    let has_existing_db = target_db_path.is_file();
    let existing_db_size_bytes = if has_existing_db {
        std::fs::metadata(&target_db_path)
            .map(|m| m.len())
            .unwrap_or(0)
    } else {
        0
    };
    Ok(StorageDirInspectDto {
        target_dir: target_path.to_string_lossy().to_string(),
        target_db_path: target_db_path.to_string_lossy().to_string(),
        is_same_dir,
        has_existing_db,
        existing_db_size_bytes,
    })
}

#[tauri::command]
pub async fn change_storage_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    req: ChangeStorageDirRequest,
) -> Result<StoragePathInfoDto, String> {
    let trimmed = req.target_dir.trim();
    if trimmed.is_empty() {
        return Err("请选择有效的目标目录".to_string());
    }
    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("获取应用数据目录失败: {e}"))?;
    let target_path = PathBuf::from(trimmed);
    std::fs::create_dir_all(&target_path).map_err(|e| format!("创建目标目录失败: {e}"))?;

    let probe_path = target_path.join(".gotify_write_probe");
    std::fs::write(&probe_path, b"ok").map_err(|e| format!("目标目录不可写: {e}"))?;
    let _ = std::fs::remove_file(&probe_path);

    let target_db_path = target_path.join(crate::DB_FILE_NAME);
    let (new_settings, new_latest_otp) = {
        let mut db = state.db.lock().unwrap();
        let cur_dir = db
            .db_path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        if crate::paths_equal(&target_path, &cur_dir) {
            return Err("目标目录与当前存储目录相同".to_string());
        }

        match req.mode.as_str() {
            "migrate" => {
                db.backup_database_to(&target_db_path)?;
            }
            "use_existing" => {
                if !target_db_path.is_file() {
                    return Err("目标目录中未找到 gotify_desktop.db".to_string());
                }
            }
            _ => return Err("不支持的存储切换模式".to_string()),
        }

        let new_db = Database::open(&target_db_path)?;
        let custom = if crate::paths_equal(&target_path, &app_dir) {
            None
        } else {
            Some(target_path.as_path())
        };
        crate::save_storage_bootstrap_dir(&app_dir, custom)?;
        *db = new_db;

        let settings = db.get_settings().unwrap_or_default();
        let latest_otp = db.find_latest_otp_source(20).ok().and_then(|rows| {
            rows.into_iter().find_map(|(id, title, msg)| {
                crate::otp::extract_otp(&title, &msg).map(|code| (code, id))
            })
        });
        (settings, latest_otp)
    };

    state.ws.stop_all().await;
    state.ws.start_all(app.clone(), state.db.clone()).await;
    crate::sync_tray_pause_menu(&app, new_settings.notifications_paused);
    crate::update_tray_latest_otp(&app, new_latest_otp);
    crate::update_tray_tooltip(&app);
    let _ = app.emit("gotify://settings-changed", &new_settings);
    build_storage_path_info(&app, &target_db_path)
}

#[tauri::command]
pub fn open_storage_dir(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let db_path = state.db.lock().unwrap().db_path().to_path_buf();
    app.opener()
        .reveal_item_in_dir(&db_path)
        .map_err(|e| format!("打开存储目录失败: {e}"))
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let db = state.db.lock().unwrap();
    db.get_settings()
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<(), String> {
    {
        let db = state.db.lock().unwrap();
        db.save_settings(&settings)?;
    }

    let autostart = app.autolaunch();
    let is_enabled = autostart.is_enabled().unwrap_or(false);
    if settings.auto_start && !is_enabled {
        let _ = autostart.enable();
    } else if !settings.auto_start && is_enabled {
        let _ = autostart.disable();
    }
    crate::sync_tray_pause_menu(&app, settings.notifications_paused);
    let _ = app.emit("gotify://settings-changed", &settings);
    Ok(())
}

#[tauri::command]
pub async fn sync_history_messages(
    state: State<'_, AppState>,
    req: SyncHistoryRequest,
) -> Result<SyncHistoryResult, String> {
    let targets: Vec<(ServerDto, Option<i64>)> = {
        let db = state.db.lock().unwrap();
        if let Some(aid) = req.app_id.as_deref().filter(|s| !s.is_empty() && *s != "all") {
            let app = db
                .get_application(aid)?
                .ok_or_else(|| "所选应用不存在".to_string())?;
            let srv = db
                .get_server(&app.server_id)?
                .ok_or_else(|| "所属服务器不存在".to_string())?;
            vec![(srv, Some(app.remote_id))]
        } else if let Some(sid) = req.server_id.as_deref().filter(|s| !s.is_empty() && *s != "all") {
            let srv = db
                .get_server(sid)?
                .ok_or_else(|| "所选服务器不存在".to_string())?;
            vec![(srv, None)]
        } else {
            db.list_servers()?
                .into_iter()
                .filter(|s| s.enabled)
                .map(|s| (s, None))
                .collect()
        }
    };

    if targets.is_empty() {
        return Err("没有可用的服务器用于拉取历史消息".to_string());
    }

    let max_messages = req.max_messages.unwrap_or(1000).clamp(100, 5000);
    let max_pages = 50usize;
    let mut fetched = 0usize;
    let mut inserted = 0usize;
    let mut all_reached_end = true;

    for (srv, remote_app_id) in targets {
        if fetched >= max_messages {
            all_reached_end = false;
            break;
        }
        let Some(ctok) = get_secret(&server_client_token_key(&srv.id))? else {
            continue;
        };

        let mut since: Option<i64> = None;
        let mut srv_reached_end = false;

        for _ in 0..max_pages {
            if fetched >= max_messages {
                break;
            }
            let batch = gotify::fetch_messages_page(
                &srv.url,
                &ctok,
                remote_app_id,
                100,
                since,
                srv.allow_insecure_tls,
            )
            .await?;

            if batch.is_empty() {
                srv_reached_end = true;
                break;
            }

            let min_id = batch.iter().map(|m| m.id).min();
            let batch_len = batch.len();
            let mut older_than_start_count = 0usize;

            {
                let db = state.db.lock().unwrap();
                for msg in batch {
                    let msg_ts = chrono::DateTime::parse_from_rfc3339(&msg.date)
                        .map(|dt| dt.timestamp_millis())
                        .unwrap_or_else(|_| chrono::Utc::now().timestamp_millis());

                    if let Some(end_ts) = req.end_ts {
                        if msg_ts > end_ts {
                            continue;
                        }
                    }
                    if let Some(start_ts) = req.start_ts {
                        if msg_ts < start_ts {
                            older_than_start_count += 1;
                            continue;
                        }
                    }

                    if fetched >= max_messages {
                        break;
                    }
                    fetched += 1;

                    let (_, is_new) = db.upsert_message(
                        &srv.id,
                        msg.appid,
                        msg.id,
                        msg.title.as_deref().unwrap_or(""),
                        &msg.message,
                        msg.priority.unwrap_or(0),
                        msg.extras.as_ref(),
                        "received",
                        true,
                        &msg.date,
                    )?;
                    if is_new {
                        inserted += 1;
                    }
                }
            }

            if older_than_start_count == batch_len {
                srv_reached_end = true;
                break;
            }
            if batch_len < 100 {
                srv_reached_end = true;
                break;
            }
            match min_id {
                Some(m) if Some(m) != since => since = Some(m),
                _ => {
                    srv_reached_end = true;
                    break;
                }
            }
        }

        if !srv_reached_end {
            all_reached_end = false;
        }
    }

    Ok(SyncHistoryResult {
        fetched,
        inserted,
        reached_end: all_reached_end,
    })
}

#[tauri::command]
pub fn export_messages_to_file(
    state: State<'_, AppState>,
    req: ExportMessagesRequest,
) -> Result<usize, String> {
    let db = state.db.lock().unwrap();
    db.export_messages(&req)
}

#[tauri::command]
pub fn backup_database_to_file(
    state: State<'_, AppState>,
    dest_path: String,
) -> Result<u64, String> {
    let db = state.db.lock().unwrap();
    db.backup_database_to(Path::new(&dest_path))
}

#[tauri::command]
pub fn copy_to_clipboard(text: String) -> Result<(), String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("初始化系统剪贴板失败: {e}"))?;
    clipboard
        .set_text(text)
        .map_err(|e| format!("写入系统剪贴板失败: {e}"))
}

fn current_toast_queue_state(state: &AppState) -> ToastQueueState {
    let settings = state
        .db
        .lock()
        .ok()
        .and_then(|db| db.get_settings().ok())
        .unwrap_or_default();
    let items = state
        .toast_queue
        .lock()
        .map(|g| g.iter().cloned().collect())
        .unwrap_or_default();
    ToastQueueState {
        items,
        sound_enabled: settings.notification_sound,
        auto_mark_read_on_otp_copy: settings.auto_mark_read_on_otp_copy,
    }
}

#[tauri::command]
pub fn get_toast_queue(state: State<'_, AppState>) -> ToastQueueState {
    current_toast_queue_state(&state)
}

#[tauri::command]
pub async fn dismiss_toast_item(
    app: AppHandle,
    state: State<'_, AppState>,
    message_id: i64,
) -> Result<ToastQueueState, String> {
    if let Ok(mut g) = state.toast_queue.lock() {
        g.retain(|item| item.message_id != message_id);
    }
    let next = current_toast_queue_state(&state);
    if next.items.is_empty() {
        crate::close_toast_window_async(&app);
    } else if let Some(win) = app.get_webview_window("toast") {
        let _ = win.emit("gotify://toast-queue", &next);
    }
    Ok(next)
}

#[tauri::command]
pub async fn dismiss_toast(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(mut g) = state.toast_queue.lock() {
        g.clear();
    }
    crate::close_toast_window_async(&app);
    Ok(())
}

#[tauri::command]
pub async fn send_test_notification(app: AppHandle) -> Result<(), String> {
    let now_ts = Utc::now().timestamp_millis();
    let payload = ToastNotificationPayload {
        message_id: -(now_ts.abs()),
        server_name: "测试通知".to_string(),
        app_name: "Gotify Desktop".to_string(),
        title: "系统弹窗与验证码测试".to_string(),
        message: "【Gotify 桌面端】您的测试验证码为 849203，此弹窗用于测试一键复制、多条队列切换与提示音。".to_string(),
        priority: 8,
        otp_code: Some("849203".to_string()),
        created_at: Utc::now().to_rfc3339(),
    };
    crate::show_toast_popup(&app, payload);
    Ok(())
}

#[tauri::command]
pub async fn open_main_with_message(
    app: AppHandle,
    state: State<'_, AppState>,
    message_id: i64,
) -> Result<(), String> {
    if let Ok(mut g) = state.toast_queue.lock() {
        g.retain(|item| item.message_id != message_id);
    }
    let next = current_toast_queue_state(&state);
    if next.items.is_empty() {
        crate::close_toast_window_async(&app);
    } else if let Some(toast) = app.get_webview_window("toast") {
        let _ = toast.emit("gotify://toast-queue", &next);
    }

    crate::open_main_window_and_select(&app, message_id);
    Ok(())
}

#[tauri::command]
pub async fn show_main_window(app: AppHandle) -> Result<(), String> {
    crate::reveal_main_window(&app).await;
    Ok(())
}

#[tauri::command]
pub fn take_pending_select_message(state: State<'_, AppState>) -> Option<i64> {
    state
        .pending_select_message_id
        .lock()
        .ok()
        .and_then(|mut g| g.take())
}
