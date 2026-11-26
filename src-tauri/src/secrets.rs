use keyring::Entry;

const SERVICE_NAME: &str = "com.gotify.desktop";

fn make_entry(key: &str) -> Result<Entry, String> {
    Entry::new(SERVICE_NAME, key).map_err(|e| format!("凭据库初始化失败: {e}"))
}

pub fn set_secret(key: &str, value: &str) -> Result<(), String> {
    let entry = make_entry(key)?;
    entry
        .set_password(value)
        .map_err(|e| format!("保存凭据失败 ({key}): {e}"))
}

pub fn get_secret(key: &str) -> Result<Option<String>, String> {
    let entry = make_entry(key)?;
    match entry.get_password() {
        Ok(val) => Ok(Some(val)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("读取凭据失败 ({key}): {e}")),
    }
}

pub fn delete_secret(key: &str) -> Result<(), String> {
    let entry = make_entry(key)?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("删除凭据失败 ({key}): {e}")),
    }
}

pub fn server_password_key(server_id: &str) -> String {
    format!("server:{server_id}:password")
}

pub fn server_client_token_key(server_id: &str) -> String {
    format!("server:{server_id}:client_token")
}

pub fn app_token_key(server_id: &str, remote_app_id: i64) -> String {
    format!("app:{server_id}:{remote_app_id}:token")
}

pub fn mask_token(token: &str) -> String {
    let chars: Vec<char> = token.chars().collect();
    if chars.len() <= 6 {
        return "***".to_string();
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars.iter().skip(chars.len() - 3).collect();
    format!("{head}...{tail}")
}
