use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerDto {
    pub id: String,
    pub name: String,
    pub url: String,
    pub auth_mode: String, // "password" | "token"
    pub username: Option<String>,
    pub status: String, // "online" | "connecting" | "reconnecting" | "error" | "disabled"
    pub last_error: Option<String>,
    pub min_priority: Option<i64>,
    pub enabled: bool,
    pub allow_insecure_tls: bool,
    pub last_synced_remote_id: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationDto {
    pub id: String,
    pub server_id: String,
    pub remote_id: i64,
    pub name: String,
    pub description: String,
    pub image_url: Option<String>,
    pub local_icon_path: Option<String>,
    pub has_app_token: bool,
    pub app_token_preview: Option<String>,
    pub min_priority: Option<i64>,
    pub default_priority: i64,
    pub internal: bool,
    pub last_used: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientDto {
    pub id: i64,
    pub name: String,
    pub token_preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageDto {
    pub id: i64,
    pub server_id: String,
    pub app_id: Option<String>,
    pub remote_app_id: i64,
    pub remote_msg_id: i64,
    pub title: String,
    pub message: String,
    pub priority: i64,
    pub extras: Option<Value>,
    pub direction: String, // "received" | "sent"
    pub is_read: bool,
    pub is_starred: bool,
    pub created_at: String,
}

fn default_true() -> bool {
    true
}

fn default_font_size() -> String {
    "normal".to_string()
}

fn default_dnd_start() -> String {
    "23:00".to_string()
}

fn default_dnd_end() -> String {
    "07:30".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub global_min_priority: i64,
    pub close_to_tray: bool,
    pub auto_start: bool,
    pub silent_start: bool,
    pub theme: String, // "system" | "light" | "dark"
    pub notifications_paused: bool,
    #[serde(default = "default_true")]
    pub always_popup_otp: bool,
    #[serde(default)]
    pub notification_sound: bool,
    #[serde(default = "default_font_size")]
    pub font_size: String, // "compact" | "normal" | "comfortable"
    #[serde(default = "default_true")]
    pub auto_mark_read_on_otp_copy: bool,
    #[serde(default)]
    pub mute_keywords: Vec<String>,
    #[serde(default)]
    pub mute_keywords_mark_read: bool,
    #[serde(default)]
    pub dnd_enabled: bool,
    #[serde(default = "default_dnd_start")]
    pub dnd_start: String,
    #[serde(default = "default_dnd_end")]
    pub dnd_end: String,
    #[serde(default = "default_true")]
    pub dnd_allow_otp: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            global_min_priority: 4,
            close_to_tray: true,
            auto_start: false,
            silent_start: true,
            theme: "system".to_string(),
            notifications_paused: false,
            always_popup_otp: true,
            notification_sound: false,
            font_size: default_font_size(),
            auto_mark_read_on_otp_copy: true,
            mute_keywords: Vec::new(),
            mute_keywords_mark_read: false,
            dnd_enabled: false,
            dnd_start: default_dnd_start(),
            dnd_end: default_dnd_end(),
            dnd_allow_otp: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToastNotificationPayload {
    pub message_id: i64,
    pub server_name: String,
    pub app_name: String,
    pub title: String,
    pub message: String,
    pub priority: i64,
    pub otp_code: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToastQueueState {
    pub items: Vec<ToastNotificationPayload>,
    pub sound_enabled: bool,
    pub auto_mark_read_on_otp_copy: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAppResult {
    pub app: ApplicationDto,
    pub token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStatsDto {
    pub total_messages: i64,
    pub unread_messages: i64,
    pub db_size_bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddServerRequest {
    pub name: String,
    pub url: String,
    pub auth_mode: String, // "password" | "token"
    pub username: Option<String>,
    pub password: Option<String>,
    pub client_token: Option<String>,
    pub allow_insecure_tls: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateServerRequest {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub min_priority: Option<i64>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub allow_insecure_tls: Option<bool>,
    #[serde(default)]
    pub auth_mode: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub client_token: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryMessagesRequest {
    pub server_id: Option<String>,
    pub app_id: Option<String>,
    pub filter: String, // "all" | "unread" | "high"
    pub search: Option<String>,
    pub start_ts: Option<i64>,
    pub end_ts: Option<i64>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageRequest {
    pub server_id: String,
    pub app_id: String,
    pub title: Option<String>,
    pub message: String,
    pub priority: i64,
    pub use_markdown: bool,
    pub big_image_url: Option<String>,
    pub click_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAppRequest {
    pub server_id: String,
    pub name: String,
    pub description: Option<String>,
    pub default_priority: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAppRequest {
    pub server_id: String,
    pub app_id: String,
    pub name: String,
    pub description: Option<String>,
    pub default_priority: Option<i64>,
    pub min_priority: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetManualAppTokenRequest {
    pub server_id: String,
    pub app_id: String,
    pub app_token: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadAppImageRequest {
    pub server_id: String,
    pub app_id: String,
    pub file_name: String,
    pub mime_type: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegenerateAppTokenRequest {
    pub server_id: String,
    pub app_id: String,
    pub username: Option<String>,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHistoryRequest {
    pub server_id: Option<String>,
    pub app_id: Option<String>,
    pub start_ts: Option<i64>,
    pub end_ts: Option<i64>,
    pub max_messages: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHistoryResult {
    pub fetched: usize,
    pub inserted: usize,
    pub reached_end: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearLocalMessagesRequest {
    pub server_id: Option<String>,
    pub app_id: Option<String>,
    pub start_ts: Option<i64>,
    pub end_ts: Option<i64>,
    pub only_read: bool,
    #[serde(default)]
    pub skip_starred: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportMessagesRequest {
    pub dest_path: String,
    pub format: String, // "json" | "csv"
    pub server_id: Option<String>,
    pub app_id: Option<String>,
    pub filter: String, // "all" | "unread" | "high" | "starred"
    pub search: Option<String>,
    pub start_ts: Option<i64>,
    pub end_ts: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearServerMessagesRequest {
    pub server_id: String,
    pub app_id: Option<String>,
    pub start_ts: Option<i64>,
    pub end_ts: Option<i64>,
    pub username: Option<String>,
    pub password: String,
    pub also_clear_local: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearServerMessagesResult {
    pub deleted_remote: Option<usize>,
    pub deleted_local: usize,
    pub bulk_cleared_all: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatusEvent {
    pub server_id: String,
    pub status: String,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoragePathInfoDto {
    pub db_path: String,
    pub db_dir: String,
    pub default_db_dir: String,
    pub is_custom: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageDirInspectDto {
    pub target_dir: String,
    pub target_db_path: String,
    pub is_same_dir: bool,
    pub has_existing_db: bool,
    pub existing_db_size_bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeStorageDirRequest {
    pub target_dir: String,
    pub mode: String, // "migrate" | "use_existing"
}
