use crate::models::{ApplicationDto, ClientDto};
use crate::secrets::mask_token;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Deserialize)]
pub struct GotifyUser {
    pub name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GotifyApplication {
    pub id: i64,
    pub token: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub image: Option<String>,
    pub default_priority: Option<i64>,
    #[serde(default)]
    pub internal: bool,
    pub last_used: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct GotifyClient {
    pub id: i64,
    pub token: Option<String>,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct GotifyMessage {
    pub id: i64,
    pub appid: i64,
    pub message: String,
    pub title: Option<String>,
    pub priority: Option<i64>,
    pub extras: Option<Value>,
    pub date: String,
}

#[derive(Debug, Deserialize)]
pub struct GotifyPagedMessages {
    pub messages: Vec<GotifyMessage>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SecurityUpdateActionResponse {
    regenerate_token: Option<RegenerateTokenResponse>,
}

#[derive(Debug, Deserialize)]
struct RegenerateTokenResponse {
    token: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SecurityUpdateActionBody {
    regenerate_token: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateClientBody<'a> {
    name: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppWriteBody<'a> {
    name: &'a str,
    description: &'a str,
    default_priority: i64,
}

#[derive(Debug, Serialize)]
struct SendMessageBody<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    appid: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<&'a str>,
    message: &'a str,
    priority: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    extras: Option<Value>,
}

pub enum SendAuth<'a> {
    AppToken(&'a str),
    ClientToken(&'a str, i64),
    Basic(&'a str, &'a str, i64),
}

pub fn normalize_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("服务器地址不能为空".to_string());
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    url::Url::parse(&with_scheme).map_err(|e| format!("无效的服务器地址: {e}"))?;
    Ok(with_scheme)
}

pub fn build_client(allow_insecure_tls: bool) -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .danger_accept_invalid_certs(allow_insecure_tls)
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))
}

async fn check_status(resp: reqwest::Response) -> Result<reqwest::Response, String> {
    let status = resp.status();
    if status.is_success() {
        Ok(resp)
    } else {
        let text = resp.text().await.unwrap_or_default();
        Err(format!("Gotify 返回错误 ({}): {}", status.as_u16(), text))
    }
}

pub async fn login_with_password(
    base_url: &str,
    username: &str,
    password: &str,
    allow_insecure_tls: bool,
) -> Result<(GotifyUser, String, Vec<(ApplicationDto, Option<String>)>), String> {
    let client = build_client(allow_insecure_tls)?;

    // 1. 验证用户名密码
    let user_resp = client
        .get(format!("{base_url}/current/user"))
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| format!("连接服务器失败: {e}"))?;
    let user: GotifyUser = check_status(user_resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析用户信息失败: {e}"))?;

    // 2. 为本机创建一个专用 Client Token
    let hostname = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Desktop".to_string());
    let client_name = format!("Gotify Desktop ({hostname})");

    let created_client_resp = client
        .post(format!("{base_url}/client"))
        .basic_auth(username, Some(password))
        .json(&CreateClientBody { name: &client_name })
        .send()
        .await
        .map_err(|e| format!("创建客户端凭据失败: {e}"))?;
    let created_client: GotifyClient = check_status(created_client_resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析客户端凭据失败: {e}"))?;

    let client_token = created_client
        .token
        .ok_or_else(|| "服务端未返回 Client Token".to_string())?;

    // 3. 拉取应用列表（用账号密码可以拿到完整的 app token）
    let apps = fetch_applications_basic(&client, base_url, username, password, "").await?;
    Ok((user, client_token, apps))
}

pub async fn verify_client_token(
    base_url: &str,
    client_token: &str,
    allow_insecure_tls: bool,
) -> Result<(GotifyUser, Vec<(ApplicationDto, Option<String>)>), String> {
    let client = build_client(allow_insecure_tls)?;
    let user_resp = client
        .get(format!("{base_url}/current/user"))
        .header("X-Gotify-Key", client_token)
        .send()
        .await
        .map_err(|e| format!("连接服务器失败: {e}"))?;
    let user: GotifyUser = check_status(user_resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析用户信息失败: {e}"))?;

    let apps = fetch_applications_token(&client, base_url, client_token, "").await?;
    Ok((user, apps))
}

pub async fn fetch_applications_basic(
    client: &Client,
    base_url: &str,
    username: &str,
    password: &str,
    server_id: &str,
) -> Result<Vec<(ApplicationDto, Option<String>)>, String> {
    let resp = client
        .get(format!("{base_url}/application"))
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| format!("拉取应用列表失败: {e}"))?;
    let raw: Vec<GotifyApplication> = check_status(resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析应用列表失败: {e}"))?;
    Ok(map_apps(raw, base_url, server_id))
}

pub async fn fetch_applications_token(
    client: &Client,
    base_url: &str,
    client_token: &str,
    server_id: &str,
) -> Result<Vec<(ApplicationDto, Option<String>)>, String> {
    let resp = client
        .get(format!("{base_url}/application"))
        .header("X-Gotify-Key", client_token)
        .send()
        .await
        .map_err(|e| format!("拉取应用列表失败: {e}"))?;
    let raw: Vec<GotifyApplication> = check_status(resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析应用列表失败: {e}"))?;
    Ok(map_apps(raw, base_url, server_id))
}

fn map_apps(
    raw: Vec<GotifyApplication>,
    base_url: &str,
    server_id: &str,
) -> Vec<(ApplicationDto, Option<String>)> {
    raw.into_iter()
        .map(|a| {
            let token = a.token.filter(|t| !t.is_empty());
            let has_token = token.is_some();
            let preview = token.as_deref().map(mask_token);
            let image_url = a.image.filter(|img| !img.is_empty()).map(|img| {
                if img.starts_with("http://") || img.starts_with("https://") {
                    img
                } else {
                    format!("{base_url}/{}", img.trim_start_matches('/'))
                }
            });
            let dto = ApplicationDto {
                id: format!("{server_id}:{}", a.id),
                server_id: server_id.to_string(),
                remote_id: a.id,
                name: a.name,
                description: a.description.unwrap_or_default(),
                image_url,
                local_icon_path: None,
                has_app_token: has_token,
                app_token_preview: preview,
                min_priority: None,
                default_priority: a.default_priority.unwrap_or(0),
                internal: a.internal,
                last_used: a.last_used.filter(|s| !s.is_empty()),
            };
            (dto, token)
        })
        .collect()
}

pub async fn create_application(
    base_url: &str,
    username: &str,
    password: &str,
    server_id: &str,
    name: &str,
    description: &str,
    default_priority: i64,
    allow_insecure_tls: bool,
) -> Result<(ApplicationDto, Option<String>), String> {
    let client = build_client(allow_insecure_tls)?;
    let resp = client
        .post(format!("{base_url}/application"))
        .basic_auth(username, Some(password))
        .json(&AppWriteBody {
            name,
            description,
            default_priority,
        })
        .send()
        .await
        .map_err(|e| format!("创建应用失败: {e}"))?;
    let app: GotifyApplication = check_status(resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析新建应用失败: {e}"))?;
    Ok(map_apps(vec![app], base_url, server_id)
        .into_iter()
        .next()
        .unwrap())
}

pub async fn update_application(
    base_url: &str,
    username: Option<&str>,
    password: Option<&str>,
    client_token: Option<&str>,
    remote_id: i64,
    name: &str,
    description: &str,
    default_priority: i64,
    allow_insecure_tls: bool,
) -> Result<(), String> {
    let client = build_client(allow_insecure_tls)?;
    let req = client.put(format!("{base_url}/application/{remote_id}"));
    let req = match (username, password, client_token) {
        (Some(u), Some(p), _) => req.basic_auth(u, Some(p)),
        (_, _, Some(t)) => req.header("X-Gotify-Key", t),
        _ => return Err("缺少更新应用的认证凭据".to_string()),
    };
    let resp = req
        .json(&AppWriteBody {
            name,
            description,
            default_priority,
        })
        .send()
        .await
        .map_err(|e| format!("更新应用失败: {e}"))?;
    check_status(resp).await?;
    Ok(())
}

pub async fn upload_application_image(
    base_url: &str,
    username: Option<&str>,
    password: Option<&str>,
    client_token: Option<&str>,
    server_id: &str,
    remote_id: i64,
    file_name: &str,
    mime_type: &str,
    bytes: Vec<u8>,
    allow_insecure_tls: bool,
) -> Result<ApplicationDto, String> {
    let client = build_client(allow_insecure_tls)?;
    let part = reqwest::multipart::Part::bytes(bytes)
        .file_name(file_name.to_string())
        .mime_str(mime_type)
        .map_err(|e| format!("图片 MIME 类型无效: {e}"))?;
    let form = reqwest::multipart::Form::new().part("file", part);

    let req = client.post(format!("{base_url}/application/{remote_id}/image"));
    let req = match (username, password, client_token) {
        (Some(u), Some(p), _) => req.basic_auth(u, Some(p)),
        (_, _, Some(t)) => req.header("X-Gotify-Key", t),
        _ => return Err("缺少上传应用图标的认证凭据".to_string()),
    };
    let resp = req
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("上传应用图标失败: {e}"))?;
    let app: GotifyApplication = check_status(resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析应用图标响应失败: {e}"))?;

    let (mut dto, _) = map_apps(vec![app], base_url, server_id)
        .into_iter()
        .next()
        .unwrap();
    if let Some(ref url) = dto.image_url {
        if !url.contains("static/defaultapp.png") {
            let sep = if url.contains('?') { '&' } else { '?' };
            dto.image_url = Some(format!(
                "{url}{sep}v={}",
                chrono::Utc::now().timestamp_millis()
            ));
        }
    }
    Ok(dto)
}

pub async fn delete_application_image(
    base_url: &str,
    username: Option<&str>,
    password: Option<&str>,
    client_token: Option<&str>,
    remote_id: i64,
    allow_insecure_tls: bool,
) -> Result<(), String> {
    let client = build_client(allow_insecure_tls)?;
    let req = client.delete(format!("{base_url}/application/{remote_id}/image"));
    let req = match (username, password, client_token) {
        (Some(u), Some(p), _) => req.basic_auth(u, Some(p)),
        (_, _, Some(t)) => req.header("X-Gotify-Key", t),
        _ => return Err("缺少删除应用图标的认证凭据".to_string()),
    };
    let resp = req
        .send()
        .await
        .map_err(|e| format!("删除应用图标失败: {e}"))?;
    check_status(resp).await?;
    Ok(())
}

pub async fn regenerate_application_token(
    base_url: &str,
    username: &str,
    password: &str,
    remote_id: i64,
    allow_insecure_tls: bool,
) -> Result<String, String> {
    let client = build_client(allow_insecure_tls)?;
    let resp = client
        .put(format!("{base_url}/application/{remote_id}/security"))
        .basic_auth(username, Some(password))
        .json(&SecurityUpdateActionBody {
            regenerate_token: true,
        })
        .send()
        .await
        .map_err(|e| format!("重置 App Token 失败: {e}"))?;
    let parsed: SecurityUpdateActionResponse = check_status(resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析重置 Token 响应失败: {e}"))?;
    parsed
        .regenerate_token
        .map(|r| r.token)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "服务端未返回新的 App Token".to_string())
}

pub async fn delete_application(
    base_url: &str,
    username: &str,
    password: &str,
    remote_id: i64,
    allow_insecure_tls: bool,
) -> Result<(), String> {
    let client = build_client(allow_insecure_tls)?;
    let resp = client
        .delete(format!("{base_url}/application/{remote_id}"))
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| format!("删除应用失败: {e}"))?;
    check_status(resp).await?;
    Ok(())
}

pub async fn fetch_clients(
    base_url: &str,
    username: Option<&str>,
    password: Option<&str>,
    client_token: Option<&str>,
    allow_insecure_tls: bool,
) -> Result<Vec<ClientDto>, String> {
    let client = build_client(allow_insecure_tls)?;
    let req = client.get(format!("{base_url}/client"));
    let req = match (username, password, client_token) {
        (Some(u), Some(p), _) => req.basic_auth(u, Some(p)),
        (_, _, Some(t)) => req.header("X-Gotify-Key", t),
        _ => return Err("缺少认证凭据".to_string()),
    };
    let resp = req.send().await.map_err(|e| format!("拉取客户端列表失败: {e}"))?;
    let raw: Vec<GotifyClient> = check_status(resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析客户端列表失败: {e}"))?;

    Ok(raw
        .into_iter()
        .map(|c| ClientDto {
            id: c.id,
            name: c.name,
            token_preview: c
                .token
                .as_deref()
                .map(mask_token)
                .unwrap_or_else(|| "受限隐藏".to_string()),
        })
        .collect())
}

pub async fn delete_client(
    base_url: &str,
    username: &str,
    password: &str,
    client_id: i64,
    allow_insecure_tls: bool,
) -> Result<(), String> {
    let client = build_client(allow_insecure_tls)?;
    let resp = client
        .delete(format!("{base_url}/client/{client_id}"))
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| format!("删除客户端失败: {e}"))?;
    check_status(resp).await?;
    Ok(())
}

pub async fn fetch_recent_messages(
    base_url: &str,
    client_token: &str,
    limit: i64,
    allow_insecure_tls: bool,
) -> Result<Vec<GotifyMessage>, String> {
    fetch_messages_page(base_url, client_token, None, limit, None, allow_insecure_tls).await
}

pub async fn fetch_messages_page(
    base_url: &str,
    client_token: &str,
    remote_app_id: Option<i64>,
    limit: i64,
    since: Option<i64>,
    allow_insecure_tls: bool,
) -> Result<Vec<GotifyMessage>, String> {
    let client = build_client(allow_insecure_tls)?;
    let path = match remote_app_id {
        Some(aid) => format!("{base_url}/application/{aid}/message"),
        None => format!("{base_url}/message"),
    };
    let url = match since {
        Some(s) if s > 0 => format!("{path}?limit={limit}&since={s}"),
        _ => format!("{path}?limit={limit}"),
    };
    let resp = client
        .get(url)
        .header("X-Gotify-Key", client_token)
        .send()
        .await
        .map_err(|e| format!("拉取历史消息失败: {e}"))?;
    let paged: GotifyPagedMessages = check_status(resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析历史消息失败: {e}"))?;
    Ok(paged.messages)
}

pub async fn send_message(
    base_url: &str,
    auth: SendAuth<'_>,
    title: Option<&str>,
    message: &str,
    priority: i64,
    extras: Option<Value>,
    allow_insecure_tls: bool,
) -> Result<GotifyMessage, String> {
    let client = build_client(allow_insecure_tls)?;
    let (req, appid) = match auth {
        SendAuth::AppToken(tok) => (
            client
                .post(format!("{base_url}/message"))
                .header("X-Gotify-Key", tok),
            None,
        ),
        SendAuth::ClientToken(tok, id) => (
            client
                .post(format!("{base_url}/message"))
                .header("X-Gotify-Key", tok),
            Some(id),
        ),
        SendAuth::Basic(user, pass, id) => (
            client
                .post(format!("{base_url}/message"))
                .basic_auth(user, Some(pass)),
            Some(id),
        ),
    };
    let resp = req
        .json(&SendMessageBody {
            appid,
            title: title.filter(|s| !s.trim().is_empty()),
            message,
            priority,
            extras,
        })
        .send()
        .await
        .map_err(|e| format!("发送消息失败: {e}"))?;
    let msg: GotifyMessage = check_status(resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析发送响应失败: {e}"))?;
    Ok(msg)
}

pub async fn verify_user_password(
    base_url: &str,
    username: &str,
    password: &str,
    allow_insecure_tls: bool,
) -> Result<(), String> {
    let client = build_client(allow_insecure_tls)?;
    let resp = client
        .get(format!("{base_url}/current/user"))
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| format!("连接服务器校验密码失败: {e}"))?;
    let status = resp.status();
    if status.is_success() {
        Ok(())
    } else if status.as_u16() == 401 || status.as_u16() == 403 {
        Err("服务器密码校验失败，请检查用户名与密码是否正确".to_string())
    } else {
        let text = resp.text().await.unwrap_or_default();
        Err(format!("校验服务器密码失败 ({}): {}", status.as_u16(), text))
    }
}

pub async fn fetch_messages_page_basic(
    base_url: &str,
    username: &str,
    password: &str,
    remote_app_id: Option<i64>,
    limit: i64,
    since: Option<i64>,
    allow_insecure_tls: bool,
) -> Result<Vec<GotifyMessage>, String> {
    let client = build_client(allow_insecure_tls)?;
    let path = match remote_app_id {
        Some(aid) => format!("{base_url}/application/{aid}/message"),
        None => format!("{base_url}/message"),
    };
    let url = match since {
        Some(s) if s > 0 => format!("{path}?limit={limit}&since={s}"),
        _ => format!("{path}?limit={limit}"),
    };
    let resp = client
        .get(url)
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| format!("拉取服务端消息失败: {e}"))?;
    let paged: GotifyPagedMessages = check_status(resp)
        .await?
        .json()
        .await
        .map_err(|e| format!("解析服务端消息失败: {e}"))?;
    Ok(paged.messages)
}

pub async fn delete_remote_message_basic(
    base_url: &str,
    username: &str,
    password: &str,
    remote_msg_id: i64,
    allow_insecure_tls: bool,
) -> Result<(), String> {
    let client = build_client(allow_insecure_tls)?;
    let resp = client
        .delete(format!("{base_url}/message/{remote_msg_id}"))
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| format!("删除服务端消息失败: {e}"))?;
    check_status(resp).await?;
    Ok(())
}

pub async fn delete_all_remote_messages(
    base_url: &str,
    username: &str,
    password: &str,
    remote_app_id: Option<i64>,
    allow_insecure_tls: bool,
) -> Result<(), String> {
    let client = build_client(allow_insecure_tls)?;
    let url = match remote_app_id {
        Some(aid) => format!("{base_url}/application/{aid}/message"),
        None => format!("{base_url}/message"),
    };
    let resp = client
        .delete(url)
        .basic_auth(username, Some(password))
        .send()
        .await
        .map_err(|e| format!("清空服务端消息失败: {e}"))?;
    check_status(resp).await?;
    Ok(())
}
