use crate::db::Database;
use crate::gotify::{self, GotifyMessage};
use crate::models::{ServerDto, ServerStatusEvent, ToastNotificationPayload};
use crate::otp::extract_otp;
use crate::secrets::{app_token_key, get_secret, server_client_token_key, server_password_key, set_secret};
use chrono::Timelike;
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::task::JoinHandle;
use tokio_tungstenite::{
    connect_async, connect_async_tls_with_config, tungstenite::Message, Connector, MaybeTlsStream,
    WebSocketStream,
};

static APP_SYNC_COOLDOWN: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

fn app_sync_cooldown() -> &'static Mutex<HashMap<String, Instant>> {
    APP_SYNC_COOLDOWN.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn matches_mute_keyword(title: &str, message: &str, keywords: &[String]) -> bool {
    if keywords.is_empty() {
        return false;
    }
    let t_lower = title.to_lowercase();
    let m_lower = message.to_lowercase();
    keywords.iter().any(|kw| {
        let needle = kw.trim().to_lowercase();
        !needle.is_empty() && (t_lower.contains(&needle) || m_lower.contains(&needle))
    })
}

pub fn parse_hhmm(raw: &str) -> Option<u32> {
    let mut parts = raw.trim().split(':');
    let hh = parts.next()?.parse::<u32>().ok()?;
    let mm = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || hh > 23 || mm > 59 {
        return None;
    }
    Some(hh * 60 + mm)
}

pub fn is_within_dnd(now_minutes: u32, start: &str, end: &str) -> bool {
    let (Some(s), Some(e)) = (parse_hhmm(start), parse_hhmm(end)) else {
        return false;
    };
    if s == e {
        return true;
    }
    if s < e {
        now_minutes >= s && now_minutes < e
    } else {
        now_minutes >= s || now_minutes < e
    }
}

fn current_local_minutes() -> u32 {
    let now = chrono::Local::now();
    now.hour() * 60 + now.minute()
}

fn trigger_unknown_app_sync(app: &AppHandle, db: &Arc<Mutex<Database>>, server: &ServerDto) {
    if let Ok(mut guard) = app_sync_cooldown().lock() {
        if let Some(last) = guard.get(&server.id) {
            if last.elapsed() < Duration::from_secs(15) {
                return;
            }
        }
        guard.insert(server.id.clone(), Instant::now());
    }

    let app_handle = app.clone();
    let db_arc = db.clone();
    let srv = server.clone();
    tokio::spawn(async move {
        let Ok(client) = gotify::build_client(srv.allow_insecure_tls) else {
            return;
        };
        let apps_res = if srv.auth_mode == "password" {
            let user = srv.username.as_deref().unwrap_or("");
            let pass = match get_secret(&server_password_key(&srv.id)) {
                Ok(Some(p)) => p,
                _ => return,
            };
            gotify::fetch_applications_basic(&client, &srv.url, user, &pass, &srv.id).await
        } else {
            let ctok = match get_secret(&server_client_token_key(&srv.id)) {
                Ok(Some(t)) => t,
                _ => return,
            };
            gotify::fetch_applications_token(&client, &srv.url, &ctok, &srv.id).await
        };

        let Ok(apps_with_tokens) = apps_res else {
            return;
        };
        let mut dtos = Vec::with_capacity(apps_with_tokens.len());
        for (mut dto, maybe_tok) in apps_with_tokens {
            dto.server_id = srv.id.clone();
            dto.id = format!("{}:{}", srv.id, dto.remote_id);
            if let Some(tok) = maybe_tok {
                let _ = set_secret(&app_token_key(&srv.id, dto.remote_id), &tok);
            }
            dtos.push(dto);
        }

        if let Ok(guard) = db_arc.lock() {
            let _ = guard.upsert_applications(&srv.id, &dtos);
            let _ = guard.backfill_message_app_ids(&srv.id);
        }
        let _ = app_handle.emit("gotify://apps-updated", &srv.id);
    });
}

pub struct WsManager {
    tasks: tokio::sync::Mutex<HashMap<String, JoinHandle<()>>>,
}

impl WsManager {
    pub fn new() -> Self {
        Self {
            tasks: tokio::sync::Mutex::new(HashMap::new()),
        }
    }

    pub async fn start_all(&self, app: AppHandle, db: Arc<Mutex<Database>>) {
        let servers = {
            let guard = db.lock().unwrap();
            guard.list_servers().unwrap_or_default()
        };
        for server in servers {
            if server.enabled {
                self.start_server(app.clone(), db.clone(), server).await;
            }
        }
    }

    pub async fn start_server(&self, app: AppHandle, db: Arc<Mutex<Database>>, server: ServerDto) {
        self.stop_server(&server.id).await;
        if !server.enabled {
            set_status(&app, &db, &server.id, "disabled", None);
            return;
        }
        let sid = server.id.clone();
        let handle = tokio::spawn(async move {
            run_server_loop(app, db, server).await;
        });
        let mut map = self.tasks.lock().await;
        map.insert(sid, handle);
    }

    pub async fn stop_server(&self, server_id: &str) {
        let mut map = self.tasks.lock().await;
        if let Some(handle) = map.remove(server_id) {
            handle.abort();
        }
    }

    pub async fn stop_all(&self) {
        let mut map = self.tasks.lock().await;
        for (_, handle) in map.drain() {
            handle.abort();
        }
    }
}

fn set_status(
    app: &AppHandle,
    db: &Arc<Mutex<Database>>,
    server_id: &str,
    status: &str,
    last_error: Option<String>,
) {
    if let Ok(guard) = db.lock() {
        let _ = guard.update_server_status(server_id, status, last_error.as_deref());
    }
    let _ = app.emit(
        "gotify://server-status",
        ServerStatusEvent {
            server_id: server_id.to_string(),
            status: status.to_string(),
            last_error,
        },
    );
}

fn to_ws_url(base_url: &str, token: &str) -> Result<String, String> {
    let mut parsed = url::Url::parse(base_url).map_err(|e| format!("URL 解析失败: {e}"))?;
    let ws_scheme = match parsed.scheme() {
        "https" => "wss",
        "http" => "ws",
        other => return Err(format!("不支持的协议: {other}")),
    };
    parsed
        .set_scheme(ws_scheme)
        .map_err(|_| "设置 WebSocket 协议失败".to_string())?;
    let existing_path = parsed.path().trim_end_matches('/');
    parsed.set_path(&format!("{existing_path}/stream"));
    parsed.query_pairs_mut().append_pair("token", token);
    Ok(parsed.to_string())
}

#[derive(Debug)]
struct NoCertificateVerification;

impl rustls::client::danger::ServerCertVerifier for NoCertificateVerification {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![
            rustls::SignatureScheme::RSA_PKCS1_SHA256,
            rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
            rustls::SignatureScheme::RSA_PKCS1_SHA384,
            rustls::SignatureScheme::ECDSA_NISTP384_SHA384,
            rustls::SignatureScheme::RSA_PKCS1_SHA512,
            rustls::SignatureScheme::RSA_PSS_SHA256,
            rustls::SignatureScheme::RSA_PSS_SHA384,
            rustls::SignatureScheme::RSA_PSS_SHA512,
            rustls::SignatureScheme::ED25519,
        ]
    }
}

async fn connect_ws(
    ws_url: &str,
    allow_insecure_tls: bool,
) -> Result<WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>, String> {
    if allow_insecure_tls && ws_url.starts_with("wss://") {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls_cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("初始化 TLS 协议失败: {e}"))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoCertificateVerification))
            .with_no_client_auth();
        let (stream, _) = connect_async_tls_with_config(
            ws_url,
            None,
            false,
            Some(Connector::Rustls(Arc::new(tls_cfg))),
        )
        .await
        .map_err(|e| format!("连接失败: {e}"))?;
        Ok(stream)
    } else {
        let (stream, _) = connect_async(ws_url)
            .await
            .map_err(|e| format!("连接失败: {e}"))?;
        Ok(stream)
    }
}

async fn run_server_loop(app: AppHandle, db: Arc<Mutex<Database>>, server: ServerDto) {
    let mut backoff_secs = 2u64;

    loop {
        let client_token = match get_secret(&server_client_token_key(&server.id)) {
            Ok(Some(t)) => t,
            Ok(None) => {
                set_status(
                    &app,
                    &db,
                    &server.id,
                    "error",
                    Some("缺少 Client Token，请重新登录或补充凭据".to_string()),
                );
                return;
            }
            Err(e) => {
                set_status(&app, &db, &server.id, "error", Some(e));
                return;
            }
        };

        set_status(&app, &db, &server.id, "connecting", None);

        let ws_url = match to_ws_url(&server.url, &client_token) {
            Ok(u) => u,
            Err(e) => {
                set_status(&app, &db, &server.id, "error", Some(e));
                return;
            }
        };

        match connect_ws(&ws_url, server.allow_insecure_tls).await {
            Ok(ws_stream) => {
                backoff_secs = 2;
                set_status(&app, &db, &server.id, "online", None);

                // 断线补拉最近消息，确保离线期间不错过
                if let Err(err) = catch_up_messages(&app, &db, &server, &client_token).await {
                    let _ = app.emit(
                        "gotify://server-status",
                        ServerStatusEvent {
                            server_id: server.id.clone(),
                            status: "online".to_string(),
                            last_error: Some(format!("补拉历史失败: {err}")),
                        },
                    );
                }

                let (mut write, mut read) = ws_stream.split();
                let mut heartbeat = tokio::time::interval(Duration::from_secs(30));
                heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                heartbeat.tick().await;
                let mut last_activity = Instant::now();

                loop {
                    tokio::select! {
                        _ = heartbeat.tick() => {
                            if last_activity.elapsed() > Duration::from_secs(75) {
                                set_status(
                                    &app,
                                    &db,
                                    &server.id,
                                    "reconnecting",
                                    Some("心跳超时，正在重连".to_string()),
                                );
                                break;
                            }
                            if let Err(e) = write.send(Message::Ping(Vec::new().into())).await {
                                set_status(
                                    &app,
                                    &db,
                                    &server.id,
                                    "reconnecting",
                                    Some(format!("心跳发送失败: {e}")),
                                );
                                break;
                            }
                        }
                        frame = read.next() => {
                            match frame {
                                Some(Ok(Message::Text(text))) => {
                                    last_activity = Instant::now();
                                    if let Ok(msg) = serde_json::from_str::<GotifyMessage>(&text) {
                                        handle_incoming_message(&app, &db, &server, msg, true);
                                    }
                                }
                                Some(Ok(Message::Ping(data))) => {
                                    last_activity = Instant::now();
                                    let _ = write.send(Message::Pong(data)).await;
                                }
                                Some(Ok(Message::Pong(_))) => {
                                    last_activity = Instant::now();
                                }
                                Some(Ok(Message::Close(_))) | None => {
                                    set_status(
                                        &app,
                                        &db,
                                        &server.id,
                                        "reconnecting",
                                        Some("连接已断开，正在重连".to_string()),
                                    );
                                    break;
                                }
                                Some(Ok(_)) => {
                                    last_activity = Instant::now();
                                }
                                Some(Err(e)) => {
                                    set_status(
                                        &app,
                                        &db,
                                        &server.id,
                                        "reconnecting",
                                        Some(format!("连接中断: {e}")),
                                    );
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => {
                set_status(&app, &db, &server.id, "reconnecting", Some(e));
            }
        }

        tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
        backoff_secs = (backoff_secs * 2).min(30);
    }
}

async fn catch_up_messages(
    app: &AppHandle,
    db: &Arc<Mutex<Database>>,
    server: &ServerDto,
    client_token: &str,
) -> Result<(), String> {
    let last_id = {
        let guard = db.lock().unwrap();
        guard
            .get_server(&server.id)?
            .map(|s| s.last_synced_remote_id)
            .unwrap_or(0)
    };

    let msgs = gotify::fetch_recent_messages(&server.url, client_token, 100, server.allow_insecure_tls).await?;
    let mut synced_any = false;
    for msg in msgs.into_iter().rev() {
        if last_id == 0 || msg.id > last_id {
            // 首次全量同步不逐条弹系统通知，避免刷屏
            let notify = last_id > 0;
            handle_incoming_message(app, db, server, msg, notify);
            synced_any = true;
        }
    }
    if synced_any {
        let _ = app.emit("gotify://sync", &server.id);
    }
    Ok(())
}

fn handle_incoming_message(
    app: &AppHandle,
    db: &Arc<Mutex<Database>>,
    server: &ServerDto,
    msg: GotifyMessage,
    allow_notify: bool,
) {
    let title = msg.title.unwrap_or_default();
    let priority = msg.priority.unwrap_or(0);

    let result = {
        let guard = db.lock().unwrap();
        let settings = guard.get_settings().unwrap_or_default();
        let muted_by_keyword = matches_mute_keyword(&title, &msg.message, &settings.mute_keywords);
        let initial_is_read = muted_by_keyword && settings.mute_keywords_mark_read;

        let inserted = guard.upsert_message(
            &server.id,
            msg.appid,
            msg.id,
            &title,
            &msg.message,
            priority,
            msg.extras.as_ref(),
            "received",
            initial_is_read,
            &msg.date,
        );
        if let Ok((ref dto, is_new)) = inserted {
            let _ = guard.update_last_synced_remote_id(&server.id, msg.id);
            let min_p = guard
                .get_effective_min_priority(&server.id, msg.appid)
                .unwrap_or(settings.global_min_priority);
            let app_name = guard
                .list_applications(Some(&server.id))
                .ok()
                .and_then(|apps| apps.into_iter().find(|a| a.remote_id == msg.appid))
                .map(|a| a.name)
                .unwrap_or_else(|| format!("App #{}", msg.appid));
            Some((dto.clone(), is_new, settings, muted_by_keyword, min_p, app_name))
        } else {
            None
        }
    };

    if let Some((dto, is_new, settings, muted_by_keyword, min_p, app_name)) = result {
        if dto.app_id.is_none() {
            trigger_unknown_app_sync(app, db, server);
        }
        let _ = app.emit("gotify://message", &dto);
        crate::update_tray_tooltip(app);

        let otp_code = extract_otp(&dto.title, &dto.message);
        if is_new {
            if let Some(ref code) = otp_code {
                crate::update_tray_latest_otp(app, Some((code.clone(), dto.id)));
            }
        }

        let in_dnd = settings.dnd_enabled
            && is_within_dnd(current_local_minutes(), &settings.dnd_start, &settings.dnd_end);
        let should_popup = if muted_by_keyword || settings.notifications_paused {
            false
        } else if in_dnd {
            settings.dnd_allow_otp && otp_code.is_some()
        } else {
            dto.priority >= min_p || (settings.always_popup_otp && otp_code.is_some())
        };

        if allow_notify && is_new && should_popup {
            crate::show_toast_popup(
                app,
                ToastNotificationPayload {
                    message_id: dto.id,
                    server_name: server.name.clone(),
                    app_name,
                    title: dto.title.clone(),
                    message: dto.message.clone(),
                    priority: dto.priority,
                    otp_code,
                    created_at: dto.created_at.clone(),
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mute_keyword_and_dnd_rules() {
        let keywords = vec!["退订".to_string(), "  UNLIMITED DATA ".to_string()];
        assert!(matches_mute_keyword("运营商通知", "回复TD退订", &keywords));
        assert!(matches_mute_keyword("DITO", "Unlimited Data Promo", &keywords));
        assert!(!matches_mute_keyword("意赋科技", "验证码 267427", &keywords));

        // Overnight DND 23:00 - 07:30
        assert!(is_within_dnd(23 * 60, "23:00", "07:30"));
        assert!(is_within_dnd(2 * 60 + 15, "23:00", "07:30"));
        assert!(!is_within_dnd(7 * 60 + 30, "23:00", "07:30"));
        assert!(!is_within_dnd(14 * 60, "23:00", "07:30"));

        // Daytime DND 12:00 - 13:30
        assert!(is_within_dnd(12 * 60 + 30, "12:00", "13:30"));
        assert!(!is_within_dnd(14 * 60, "12:00", "13:30"));
    }
}
