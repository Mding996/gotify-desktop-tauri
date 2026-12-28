use crate::models::{
    AppSettings, ApplicationDto, ClearLocalMessagesRequest, ExportMessagesRequest, MessageDto,
    QueryMessagesRequest, ServerDto, StorageStatsDto, WindowBounds,
};
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct Database {
    conn: Connection,
    db_path: PathBuf,
}

impl Database {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建数据库目录失败: {e}"))?;
        }
        let conn = Connection::open(db_path).map_err(|e| format!("打开 SQLite 失败: {e}"))?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            ",
        )
        .map_err(|e| format!("配置 SQLite PRAGMA 失败: {e}"))?;

        let db = Self {
            conn,
            db_path: db_path.to_path_buf(),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn init_schema(&self) -> Result<(), String> {
        let fts_existed: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='messages_fts')",
                [],
                |r| r.get(0),
            )
            .map_err(|e| format!("检查 FTS5 表状态失败: {e}"))?;

        self.conn
            .execute_batch(
                "
                CREATE TABLE IF NOT EXISTS servers (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    url TEXT NOT NULL,
                    auth_mode TEXT NOT NULL,
                    username TEXT,
                    status TEXT NOT NULL DEFAULT 'connecting',
                    last_error TEXT,
                    min_priority INTEGER,
                    enabled INTEGER NOT NULL DEFAULT 1,
                    allow_insecure_tls INTEGER NOT NULL DEFAULT 0,
                    last_synced_remote_id INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS applications (
                    id TEXT PRIMARY KEY,
                    server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                    remote_id INTEGER NOT NULL,
                    name TEXT NOT NULL,
                    description TEXT NOT NULL DEFAULT '',
                    image_url TEXT,
                    local_icon_path TEXT,
                    has_app_token INTEGER NOT NULL DEFAULT 0,
                    app_token_preview TEXT,
                    min_priority INTEGER,
                    default_priority INTEGER NOT NULL DEFAULT 0,
                    internal INTEGER NOT NULL DEFAULT 0,
                    last_used TEXT,
                    UNIQUE(server_id, remote_id)
                );

                CREATE TABLE IF NOT EXISTS messages (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                    app_id TEXT REFERENCES applications(id) ON DELETE SET NULL,
                    remote_app_id INTEGER NOT NULL,
                    remote_msg_id INTEGER NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    message TEXT NOT NULL DEFAULT '',
                    priority INTEGER NOT NULL DEFAULT 0,
                    extras_json TEXT,
                    direction TEXT NOT NULL DEFAULT 'received',
                    is_read INTEGER NOT NULL DEFAULT 0,
                    is_starred INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    created_ts INTEGER NOT NULL DEFAULT 0,
                    UNIQUE(server_id, remote_msg_id)
                );

                CREATE INDEX IF NOT EXISTS idx_messages_server_time
                    ON messages(server_id, created_at DESC, id DESC);
                CREATE INDEX IF NOT EXISTS idx_messages_app_time
                    ON messages(app_id, created_at DESC, id DESC);
                CREATE INDEX IF NOT EXISTS idx_messages_unread
                    ON messages(is_read, id DESC);

                CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                    title,
                    message,
                    content='messages',
                    content_rowid='id',
                    tokenize='unicode61'
                );

                CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
                    INSERT INTO messages_fts(rowid, title, message)
                    VALUES (new.id, new.title, new.message);
                END;

                CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
                    INSERT INTO messages_fts(messages_fts, rowid, title, message)
                    VALUES ('delete', old.id, old.title, old.message);
                END;

                DROP TRIGGER IF EXISTS messages_au;
                CREATE TRIGGER messages_au AFTER UPDATE OF title, message ON messages BEGIN
                    INSERT INTO messages_fts(messages_fts, rowid, title, message)
                    VALUES ('delete', old.id, old.title, old.message);
                    INSERT INTO messages_fts(rowid, title, message)
                    VALUES (new.id, new.title, new.message);
                END;

                CREATE TABLE IF NOT EXISTS settings (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                ",
            )
            .map_err(|e| format!("初始化数据库表结构失败: {e}"))?;
        if !fts_existed {
            self.conn
                .execute("INSERT INTO messages_fts(messages_fts) VALUES('rebuild')", [])
                .map_err(|e| format!("重建 FTS5 索引失败: {e}"))?;
        }
        self.ensure_messages_created_ts()?;
        self.ensure_applications_metadata()?;
        self.ensure_messages_is_starred()?;
        Ok(())
    }

    fn parse_created_ts(created_at: &str) -> i64 {
        chrono::DateTime::parse_from_rfc3339(created_at)
            .map(|dt| dt.timestamp_millis())
            .unwrap_or_else(|_| chrono::Utc::now().timestamp_millis())
    }

    fn ensure_messages_created_ts(&self) -> Result<(), String> {
        let mut has_col = false;
        {
            let mut stmt = self
                .conn
                .prepare("PRAGMA table_info(messages)")
                .map_err(|e| format!("检查 messages 表结构失败: {e}"))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|e| format!("读取表字段失败: {e}"))?;
            for r in rows {
                if r.map_err(|e| format!("解析字段名失败: {e}"))? == "created_ts" {
                    has_col = true;
                    break;
                }
            }
        }
        if !has_col {
            self.conn
                .execute(
                    "ALTER TABLE messages ADD COLUMN created_ts INTEGER NOT NULL DEFAULT 0",
                    [],
                )
                .map_err(|e| format!("迁移 created_ts 列失败: {e}"))?;
        }
        self.conn
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_messages_created_ts ON messages(created_ts DESC, id DESC)",
                [],
            )
            .map_err(|e| format!("创建 created_ts 索引失败: {e}"))?;

        let mut pending: Vec<(i64, String)> = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT id, created_at FROM messages WHERE created_ts = 0")
                .map_err(|e| format!("查询待回填时间戳失败: {e}"))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))
                .map_err(|e| format!("读取待回填记录失败: {e}"))?;
            for r in rows {
                pending.push(r.map_err(|e| format!("解析待回填记录失败: {e}"))?);
            }
        }
        if !pending.is_empty() {
            let tx = self
                .conn
                .unchecked_transaction()
                .map_err(|e| format!("开启时间戳回填事务失败: {e}"))?;
            for (id, created_at) in pending {
                let ts = Self::parse_created_ts(&created_at);
                tx.execute(
                    "UPDATE messages SET created_ts = ?2 WHERE id = ?1",
                    params![id, ts],
                )
                .map_err(|e| format!("回填 created_ts 失败: {e}"))?;
            }
            tx.commit().map_err(|e| format!("提交时间戳回填失败: {e}"))?;
        }
        Ok(())
    }

    fn ensure_applications_metadata(&self) -> Result<(), String> {
        let mut has_internal = false;
        let mut has_last_used = false;
        {
            let mut stmt = self
                .conn
                .prepare("PRAGMA table_info(applications)")
                .map_err(|e| format!("检查 applications 表结构失败: {e}"))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|e| format!("读取 applications 字段失败: {e}"))?;
            for r in rows {
                let col = r.map_err(|e| format!("解析 applications 字段名失败: {e}"))?;
                if col == "internal" {
                    has_internal = true;
                } else if col == "last_used" {
                    has_last_used = true;
                }
            }
        }
        if !has_internal {
            self.conn
                .execute(
                    "ALTER TABLE applications ADD COLUMN internal INTEGER NOT NULL DEFAULT 0",
                    [],
                )
                .map_err(|e| format!("迁移 applications.internal 列失败: {e}"))?;
        }
        if !has_last_used {
            self.conn
                .execute("ALTER TABLE applications ADD COLUMN last_used TEXT", [])
                .map_err(|e| format!("迁移 applications.last_used 列失败: {e}"))?;
        }
        Ok(())
    }

    fn ensure_messages_is_starred(&self) -> Result<(), String> {
        let mut has_col = false;
        {
            let mut stmt = self
                .conn
                .prepare("PRAGMA table_info(messages)")
                .map_err(|e| format!("检查 messages 表结构失败: {e}"))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|e| format!("读取表字段失败: {e}"))?;
            for r in rows {
                if r.map_err(|e| format!("解析字段名失败: {e}"))? == "is_starred" {
                    has_col = true;
                    break;
                }
            }
        }
        if !has_col {
            self.conn
                .execute(
                    "ALTER TABLE messages ADD COLUMN is_starred INTEGER NOT NULL DEFAULT 0",
                    [],
                )
                .map_err(|e| format!("迁移 is_starred 列失败: {e}"))?;
        }
        self.conn
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_messages_starred ON messages(is_starred, created_ts DESC, id DESC)",
                [],
            )
            .map_err(|e| format!("创建 is_starred 索引失败: {e}"))?;
        Ok(())
    }

    pub fn list_servers(&self) -> Result<Vec<ServerDto>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, url, auth_mode, username, status, last_error, min_priority,
                        enabled, allow_insecure_tls, last_synced_remote_id, created_at
                 FROM servers ORDER BY created_at ASC",
            )
            .map_err(|e| format!("查询服务器失败: {e}"))?;

        let rows = stmt
            .query_map([], |row| {
                Ok(ServerDto {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    url: row.get(2)?,
                    auth_mode: row.get(3)?,
                    username: row.get(4)?,
                    status: row.get(5)?,
                    last_error: row.get(6)?,
                    min_priority: row.get(7)?,
                    enabled: row.get::<_, i64>(8)? != 0,
                    allow_insecure_tls: row.get::<_, i64>(9)? != 0,
                    last_synced_remote_id: row.get(10)?,
                    created_at: row.get(11)?,
                })
            })
            .map_err(|e| format!("读取服务器列表失败: {e}"))?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| format!("解析服务器行失败: {e}"))?);
        }
        Ok(list)
    }

    pub fn get_server(&self, id: &str) -> Result<Option<ServerDto>, String> {
        self.conn
            .query_row(
                "SELECT id, name, url, auth_mode, username, status, last_error, min_priority,
                        enabled, allow_insecure_tls, last_synced_remote_id, created_at
                 FROM servers WHERE id = ?1",
                params![id],
                |row| {
                    Ok(ServerDto {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        url: row.get(2)?,
                        auth_mode: row.get(3)?,
                        username: row.get(4)?,
                        status: row.get(5)?,
                        last_error: row.get(6)?,
                        min_priority: row.get(7)?,
                        enabled: row.get::<_, i64>(8)? != 0,
                        allow_insecure_tls: row.get::<_, i64>(9)? != 0,
                        last_synced_remote_id: row.get(10)?,
                        created_at: row.get(11)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("查询服务器失败: {e}"))
    }

    pub fn insert_server(&self, server: &ServerDto) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO servers (
                    id, name, url, auth_mode, username, status, last_error, min_priority,
                    enabled, allow_insecure_tls, last_synced_remote_id, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    server.id,
                    server.name,
                    server.url,
                    server.auth_mode,
                    server.username,
                    server.status,
                    server.last_error,
                    server.min_priority,
                    if server.enabled { 1 } else { 0 },
                    if server.allow_insecure_tls { 1 } else { 0 },
                    server.last_synced_remote_id,
                    server.created_at,
                ],
            )
            .map_err(|e| format!("保存服务器失败: {e}"))?;
        Ok(())
    }

    pub fn update_server_full(
        &self,
        id: &str,
        name: &str,
        url: &str,
        auth_mode: &str,
        username: Option<&str>,
        enabled: bool,
        min_priority: Option<i64>,
        allow_insecure_tls: bool,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE servers
                 SET name = ?2, url = ?3, auth_mode = ?4, username = ?5,
                     enabled = ?6, min_priority = ?7, allow_insecure_tls = ?8
                 WHERE id = ?1",
                params![
                    id,
                    name,
                    url,
                    auth_mode,
                    username,
                    if enabled { 1 } else { 0 },
                    min_priority,
                    if allow_insecure_tls { 1 } else { 0 },
                ],
            )
            .map_err(|e| format!("更新服务器设置失败: {e}"))?;
        Ok(())
    }

    pub fn update_server_status(
        &self,
        id: &str,
        status: &str,
        last_error: Option<&str>,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE servers SET status = ?2, last_error = ?3 WHERE id = ?1",
                params![id, status, last_error],
            )
            .map_err(|e| format!("更新服务器状态失败: {e}"))?;
        Ok(())
    }

    pub fn update_last_synced_remote_id(&self, id: &str, remote_msg_id: i64) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE servers SET last_synced_remote_id = MAX(last_synced_remote_id, ?2) WHERE id = ?1",
                params![id, remote_msg_id],
            )
            .map_err(|e| format!("更新同步游标失败: {e}"))?;
        Ok(())
    }

    pub fn delete_server(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM servers WHERE id = ?1", params![id])
            .map_err(|e| format!("删除服务器失败: {e}"))?;
        Ok(())
    }

    pub fn upsert_applications(&self, server_id: &str, apps: &[ApplicationDto]) -> Result<(), String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| format!("开启事务失败: {e}"))?;

        for app in apps {
            tx.execute(
                "INSERT INTO applications (
                    id, server_id, remote_id, name, description, image_url, local_icon_path,
                    has_app_token, app_token_preview, min_priority, default_priority, internal, last_used
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(server_id, remote_id) DO UPDATE SET
                    name = excluded.name,
                    description = excluded.description,
                    image_url = excluded.image_url,
                    local_icon_path = COALESCE(excluded.local_icon_path, applications.local_icon_path),
                    has_app_token = MAX(applications.has_app_token, excluded.has_app_token),
                    app_token_preview = COALESCE(excluded.app_token_preview, applications.app_token_preview),
                    default_priority = excluded.default_priority,
                    internal = excluded.internal,
                    last_used = COALESCE(excluded.last_used, applications.last_used)",
                params![
                    app.id,
                    server_id,
                    app.remote_id,
                    app.name,
                    app.description,
                    app.image_url,
                    app.local_icon_path,
                    if app.has_app_token { 1 } else { 0 },
                    app.app_token_preview,
                    app.min_priority,
                    app.default_priority,
                    if app.internal { 1 } else { 0 },
                    app.last_used,
                ],
            )
            .map_err(|e| format!("同步应用失败: {e}"))?;
        }

        tx.commit().map_err(|e| format!("提交应用事务失败: {e}"))?;
        Ok(())
    }

    pub fn list_applications(&self, server_id: Option<&str>) -> Result<Vec<ApplicationDto>, String> {
        let sql = if server_id.is_some() {
            "SELECT id, server_id, remote_id, name, description, image_url, local_icon_path,
                    has_app_token, app_token_preview, min_priority, default_priority, internal, last_used
             FROM applications WHERE server_id = ?1 ORDER BY remote_id ASC"
        } else {
            "SELECT id, server_id, remote_id, name, description, image_url, local_icon_path,
                    has_app_token, app_token_preview, min_priority, default_priority, internal, last_used
             FROM applications ORDER BY server_id ASC, remote_id ASC"
        };

        let mut stmt = self
            .conn
            .prepare(sql)
            .map_err(|e| format!("准备应用查询失败: {e}"))?;

        let map_row = |row: &rusqlite::Row<'_>| {
            Ok(ApplicationDto {
                id: row.get(0)?,
                server_id: row.get(1)?,
                remote_id: row.get(2)?,
                name: row.get(3)?,
                description: row.get(4)?,
                image_url: row.get(5)?,
                local_icon_path: row.get(6)?,
                has_app_token: row.get::<_, i64>(7)? != 0,
                app_token_preview: row.get(8)?,
                min_priority: row.get(9)?,
                default_priority: row.get(10)?,
                internal: row.get::<_, i64>(11)? != 0,
                last_used: row.get(12)?,
            })
        };

        let rows = if let Some(sid) = server_id {
            stmt.query_map(params![sid], map_row)
        } else {
            stmt.query_map([], map_row)
        }
        .map_err(|e| format!("查询应用列表失败: {e}"))?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| format!("读取应用记录失败: {e}"))?);
        }
        Ok(list)
    }

    pub fn get_application(&self, app_id: &str) -> Result<Option<ApplicationDto>, String> {
        self.conn
            .query_row(
                "SELECT id, server_id, remote_id, name, description, image_url, local_icon_path,
                        has_app_token, app_token_preview, min_priority, default_priority, internal, last_used
                 FROM applications WHERE id = ?1",
                params![app_id],
                |row| {
                    Ok(ApplicationDto {
                        id: row.get(0)?,
                        server_id: row.get(1)?,
                        remote_id: row.get(2)?,
                        name: row.get(3)?,
                        description: row.get(4)?,
                        image_url: row.get(5)?,
                        local_icon_path: row.get(6)?,
                        has_app_token: row.get::<_, i64>(7)? != 0,
                        app_token_preview: row.get(8)?,
                        min_priority: row.get(9)?,
                        default_priority: row.get(10)?,
                        internal: row.get::<_, i64>(11)? != 0,
                        last_used: row.get(12)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("查询应用失败: {e}"))
    }

    pub fn update_application_local(
        &self,
        app_id: &str,
        name: &str,
        description: &str,
        default_priority: i64,
        min_priority: Option<i64>,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE applications
                 SET name = ?2, description = ?3, default_priority = ?4, min_priority = ?5
                 WHERE id = ?1",
                params![app_id, name, description, default_priority, min_priority],
            )
            .map_err(|e| format!("更新应用设置失败: {e}"))?;
        Ok(())
    }

    pub fn set_application_token_meta(&self, app_id: &str, preview: &str) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE applications SET has_app_token = 1, app_token_preview = ?2 WHERE id = ?1",
                params![app_id, preview],
            )
            .map_err(|e| format!("更新应用 Token 标记失败: {e}"))?;
        Ok(())
    }

    pub fn update_application_image_url(
        &self,
        app_id: &str,
        image_url: Option<&str>,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE applications SET image_url = ?2 WHERE id = ?1",
                params![app_id, image_url],
            )
            .map_err(|e| format!("更新应用图标路径失败: {e}"))?;
        Ok(())
    }

    pub fn delete_application_local(&self, app_id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM applications WHERE id = ?1", params![app_id])
            .map_err(|e| format!("删除本地应用记录失败: {e}"))?;
        Ok(())
    }

    pub fn upsert_message(
        &self,
        server_id: &str,
        remote_app_id: i64,
        remote_msg_id: i64,
        title: &str,
        message: &str,
        priority: i64,
        extras: Option<&Value>,
        direction: &str,
        is_read: bool,
        created_at: &str,
    ) -> Result<(MessageDto, bool), String> {
        let app_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM applications WHERE server_id = ?1 AND remote_id = ?2",
                params![server_id, remote_app_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("查找消息所属应用失败: {e}"))?;

        let existing_id: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM messages WHERE server_id = ?1 AND remote_msg_id = ?2",
                params![server_id, remote_msg_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("检查重复消息失败: {e}"))?;

        let extras_json = extras.map(|v| v.to_string());
        let created_ts = Self::parse_created_ts(created_at);

        let is_new = existing_id.is_none();
        let local_id = if let Some(eid) = existing_id {
            self.conn
                .execute(
                    "UPDATE messages SET app_id = COALESCE(?2, app_id), created_ts = CASE WHEN created_ts = 0 THEN ?3 ELSE created_ts END WHERE id = ?1",
                    params![eid, app_id, created_ts],
                )
                .map_err(|e| format!("更新消息应用关联失败: {e}"))?;
            eid
        } else {
            self.conn
                .execute(
                    "INSERT INTO messages (
                        server_id, app_id, remote_app_id, remote_msg_id, title, message,
                        priority, extras_json, direction, is_read, created_at, created_ts
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        server_id,
                        app_id,
                        remote_app_id,
                        remote_msg_id,
                        title,
                        message,
                        priority,
                        extras_json,
                        direction,
                        if is_read { 1 } else { 0 },
                        created_at,
                        created_ts,
                    ],
                )
                .map_err(|e| format!("写入本地消息失败: {e}"))?;
            self.conn.last_insert_rowid()
        };

        let dto = self
            .get_message_by_id(local_id)?
            .ok_or_else(|| "写入消息后未找到记录".to_string())?;
        Ok((dto, is_new))
    }

    pub fn get_message_by_id(&self, id: i64) -> Result<Option<MessageDto>, String> {
        self.conn
            .query_row(
                "SELECT id, server_id, app_id, remote_app_id, remote_msg_id, title, message,
                        priority, extras_json, direction, is_read, is_starred, created_at
                 FROM messages WHERE id = ?1",
                params![id],
                |row| Self::row_to_message(row),
            )
            .optional()
            .map_err(|e| format!("查询消息详情失败: {e}"))
    }

    fn row_to_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageDto> {
        let extras_str: Option<String> = row.get(8)?;
        let extras = extras_str.and_then(|s| serde_json::from_str::<Value>(&s).ok());
        Ok(MessageDto {
            id: row.get(0)?,
            server_id: row.get(1)?,
            app_id: row.get(2)?,
            remote_app_id: row.get(3)?,
            remote_msg_id: row.get(4)?,
            title: row.get(5)?,
            message: row.get(6)?,
            priority: row.get(7)?,
            extras,
            direction: row.get(9)?,
            is_read: row.get::<_, i64>(10)? != 0,
            is_starred: row.get::<_, i64>(11)? != 0,
            created_at: row.get(12)?,
        })
    }

    fn build_query_clauses(
        server_id: Option<&str>,
        app_id: Option<&str>,
        filter: &str,
        search: Option<&str>,
        start_ts: Option<i64>,
        end_ts: Option<i64>,
        table_prefix: &str,
    ) -> (String, Vec<SqlValue>) {
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<SqlValue> = Vec::new();

        if let Some(sid) = server_id.filter(|s| !s.is_empty() && *s != "all") {
            values.push(SqlValue::Text(sid.to_string()));
            clauses.push(format!("{table_prefix}server_id = ?{}", values.len()));
        }
        if let Some(aid) = app_id.filter(|s| !s.is_empty() && *s != "all") {
            values.push(SqlValue::Text(aid.to_string()));
            clauses.push(format!("{table_prefix}app_id = ?{}", values.len()));
        }
        match filter {
            "unread" => clauses.push(format!("{table_prefix}is_read = 0")),
            "high" => clauses.push(format!("{table_prefix}priority >= 4")),
            "starred" => clauses.push(format!("{table_prefix}is_starred = 1")),
            _ => {}
        }
        if let Some(st) = start_ts {
            values.push(SqlValue::Integer(st));
            clauses.push(format!("{table_prefix}created_ts >= ?{}", values.len()));
        }
        if let Some(et) = end_ts {
            values.push(SqlValue::Integer(et));
            clauses.push(format!("{table_prefix}created_ts <= ?{}", values.len()));
        }
        if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
            let escaped = q
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let pattern = format!("%{escaped}%");
            values.push(SqlValue::Text(pattern.clone()));
            let p1 = values.len();
            values.push(SqlValue::Text(pattern));
            let p2 = values.len();
            clauses.push(format!(
                "({table_prefix}title LIKE ?{p1} ESCAPE '\\' OR {table_prefix}message LIKE ?{p2} ESCAPE '\\')"
            ));
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        (where_sql, values)
    }

    pub fn query_messages(&self, req: &QueryMessagesRequest) -> Result<Vec<MessageDto>, String> {
        let (where_sql, mut values) = Self::build_query_clauses(
            req.server_id.as_deref(),
            req.app_id.as_deref(),
            req.filter.as_str(),
            req.search.as_deref(),
            req.start_ts,
            req.end_ts,
            "",
        );

        let limit = req.limit.unwrap_or(200).clamp(1, 500);
        let offset = req.offset.unwrap_or(0).max(0);
        values.push(SqlValue::Integer(limit));
        let limit_idx = values.len();
        values.push(SqlValue::Integer(offset));
        let offset_idx = values.len();

        let sql = format!(
            "SELECT id, server_id, app_id, remote_app_id, remote_msg_id, title, message,
                    priority, extras_json, direction, is_read, is_starred, created_at
             FROM messages {where_sql}
             ORDER BY created_ts DESC, remote_msg_id DESC, id DESC
             LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
        );

        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| format!("查询消息 SQL 编译失败: {e}"))?;

        let rows = stmt
            .query_map(rusqlite::params_from_iter(values.iter()), Self::row_to_message)
            .map_err(|e| format!("执行消息查询失败: {e}"))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| format!("读取消息行失败: {e}"))?);
        }
        Ok(out)
    }

    pub fn set_message_read(&self, id: i64, is_read: bool) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE messages SET is_read = ?2 WHERE id = ?1",
                params![id, if is_read { 1 } else { 0 }],
            )
            .map_err(|e| format!("更新已读状态失败: {e}"))?;
        Ok(())
    }

    pub fn set_message_starred(&self, id: i64, is_starred: bool) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE messages SET is_starred = ?2 WHERE id = ?1",
                params![id, if is_starred { 1 } else { 0 }],
            )
            .map_err(|e| format!("更新标星状态失败: {e}"))?;
        Ok(())
    }

    pub fn mark_all_read(
        &self,
        server_id: Option<&str>,
        app_id: Option<&str>,
    ) -> Result<usize, String> {
        let mut clauses = vec!["is_read = 0".to_string()];
        let mut values: Vec<SqlValue> = Vec::new();
        if let Some(sid) = server_id.filter(|s| !s.is_empty() && *s != "all") {
            values.push(SqlValue::Text(sid.to_string()));
            clauses.push(format!("server_id = ?{}", values.len()));
        }
        if let Some(aid) = app_id.filter(|s| !s.is_empty() && *s != "all") {
            values.push(SqlValue::Text(aid.to_string()));
            clauses.push(format!("app_id = ?{}", values.len()));
        }
        let sql = format!("UPDATE messages SET is_read = 1 WHERE {}", clauses.join(" AND "));
        self.conn
            .execute(&sql, rusqlite::params_from_iter(values.iter()))
            .map_err(|e| format!("批量已读失败: {e}"))
    }

    pub fn delete_message_local(&self, id: i64) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM messages WHERE id = ?1", params![id])
            .map_err(|e| format!("删除本地消息失败: {e}"))?;
        Ok(())
    }

    pub fn clean_read_messages(&self, server_id: Option<&str>) -> Result<usize, String> {
        if let Some(sid) = server_id.filter(|s| !s.is_empty() && *s != "all") {
            self.conn
                .execute(
                    "DELETE FROM messages WHERE is_read = 1 AND is_starred = 0 AND server_id = ?1",
                    params![sid],
                )
                .map_err(|e| format!("清理已读消息失败: {e}"))
        } else {
            self.conn
                .execute("DELETE FROM messages WHERE is_read = 1 AND is_starred = 0", [])
                .map_err(|e| format!("清理已读消息失败: {e}"))
        }
    }

    fn build_clear_where(req: &ClearLocalMessagesRequest) -> (String, Vec<SqlValue>) {
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<SqlValue> = Vec::new();

        if let Some(sid) = req.server_id.as_deref().filter(|s| !s.is_empty() && *s != "all") {
            values.push(SqlValue::Text(sid.to_string()));
            clauses.push(format!("server_id = ?{}", values.len()));
        }
        if let Some(aid) = req.app_id.as_deref().filter(|s| !s.is_empty() && *s != "all") {
            values.push(SqlValue::Text(aid.to_string()));
            clauses.push(format!("app_id = ?{}", values.len()));
        }
        if let Some(start_ts) = req.start_ts {
            values.push(SqlValue::Integer(start_ts));
            clauses.push(format!("created_ts >= ?{}", values.len()));
        }
        if let Some(end_ts) = req.end_ts {
            values.push(SqlValue::Integer(end_ts));
            clauses.push(format!("created_ts <= ?{}", values.len()));
        }
        if req.only_read {
            clauses.push("is_read = 1".to_string());
        }
        if req.skip_starred {
            clauses.push("is_starred = 0".to_string());
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        (where_sql, values)
    }

    pub fn count_local_messages(&self, req: &ClearLocalMessagesRequest) -> Result<i64, String> {
        let (where_sql, values) = Self::build_clear_where(req);
        let sql = format!("SELECT COUNT(*) FROM messages {where_sql}");
        self.conn
            .query_row(&sql, rusqlite::params_from_iter(values.iter()), |r| r.get(0))
            .map_err(|e| format!("统计待清空本地消息失败: {e}"))
    }

    pub fn clear_local_messages(&self, req: &ClearLocalMessagesRequest) -> Result<usize, String> {
        let (where_sql, values) = Self::build_clear_where(req);
        let sql = format!("DELETE FROM messages {where_sql}");
        let deleted = self
            .conn
            .execute(&sql, rusqlite::params_from_iter(values.iter()))
            .map_err(|e| format!("清空本地消息失败: {e}"))?;
        if deleted > 0 {
            let _ = self.conn.execute_batch("VACUUM;");
        }
        Ok(deleted)
    }

    pub fn get_unread_counts(&self) -> Result<(i64, Vec<(String, i64)>, Vec<(String, i64)>), String> {
        let total_unread: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM messages WHERE is_read = 0", [], |r| r.get(0))
            .map_err(|e| format!("统计未读数失败: {e}"))?;

        let mut by_server = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT server_id, COUNT(*) FROM messages WHERE is_read = 0 GROUP BY server_id")
                .map_err(|e| format!("统计服务器未读失败: {e}"))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| format!("读取服务器未读失败: {e}"))?;
            for row in rows {
                by_server.push(row.map_err(|e| format!("解析服务器未读失败: {e}"))?);
            }
        }

        let mut by_app = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT app_id, COUNT(*) FROM messages WHERE is_read = 0 AND app_id IS NOT NULL GROUP BY app_id")
                .map_err(|e| format!("统计应用未读失败: {e}"))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| format!("读取应用未读失败: {e}"))?;
            for row in rows {
                by_app.push(row.map_err(|e| format!("解析应用未读失败: {e}"))?);
            }
        }

        Ok((total_unread, by_server, by_app))
    }

    pub fn get_storage_stats(&self) -> Result<StorageStatsDto, String> {
        let total_messages: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
            .map_err(|e| format!("统计消息总数失败: {e}"))?;
        let unread_messages: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM messages WHERE is_read = 0", [], |r| r.get(0))
            .map_err(|e| format!("统计未读数失败: {e}"))?;
        let db_size_bytes = std::fs::metadata(&self.db_path).map(|m| m.len()).unwrap_or(0);
        Ok(StorageStatsDto {
            total_messages,
            unread_messages,
            db_size_bytes,
        })
    }

    pub fn get_settings(&self) -> Result<AppSettings, String> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("读取系统设置失败: {e}"))?;
        if let Some(json) = raw {
            serde_json::from_str::<AppSettings>(&json)
                .map_err(|e| format!("解析系统设置失败: {e}"))
        } else {
            Ok(AppSettings::default())
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let json = serde_json::to_string(settings)
            .map_err(|e| format!("序列化系统设置失败: {e}"))?;
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES ('app_settings', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![json],
            )
            .map_err(|e| format!("保存系统设置失败: {e}"))?;
        Ok(())
    }

    pub fn get_window_bounds(&self) -> Result<Option<WindowBounds>, String> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'window_bounds'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("读取窗口位置失败: {e}"))?;
        match raw {
            Some(json) => Ok(serde_json::from_str::<WindowBounds>(&json).ok()),
            None => Ok(None),
        }
    }

    pub fn save_window_bounds(&self, bounds: &WindowBounds) -> Result<(), String> {
        let json = serde_json::to_string(bounds)
            .map_err(|e| format!("序列化窗口位置失败: {e}"))?;
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES ('window_bounds', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![json],
            )
            .map_err(|e| format!("保存窗口位置失败: {e}"))?;
        Ok(())
    }

    pub fn backfill_message_app_ids(&self, server_id: &str) -> Result<usize, String> {
        self.conn
            .execute(
                "UPDATE messages
                 SET app_id = (
                     SELECT id FROM applications a
                     WHERE a.server_id = messages.server_id AND a.remote_id = messages.remote_app_id
                     LIMIT 1
                 )
                 WHERE server_id = ?1 AND app_id IS NULL",
                params![server_id],
            )
            .map_err(|e| format!("回填消息所属应用失败: {e}"))
    }

    pub fn find_latest_otp_source(&self, limit: i64) -> Result<Vec<(i64, String, String)>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, title, message
                 FROM messages
                 ORDER BY created_ts DESC, id DESC
                 LIMIT ?1",
            )
            .map_err(|e| format!("查询最近消息失败: {e}"))?;
        let rows = stmt
            .query_map(params![limit.clamp(1, 100)], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| format!("读取最近消息失败: {e}"))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| format!("解析最近消息失败: {e}"))?);
        }
        Ok(out)
    }

    pub fn get_effective_min_priority(
        &self,
        server_id: &str,
        remote_app_id: i64,
    ) -> Result<i64, String> {
        let app_p: Option<i64> = self
            .conn
            .query_row(
                "SELECT min_priority FROM applications WHERE server_id = ?1 AND remote_id = ?2",
                params![server_id, remote_app_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("读取应用通知阈值失败: {e}"))?
            .flatten();
        if let Some(p) = app_p {
            return Ok(p);
        }

        let srv_p: Option<i64> = self
            .conn
            .query_row(
                "SELECT min_priority FROM servers WHERE id = ?1",
                params![server_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("读取服务器通知阈值失败: {e}"))?
            .flatten();
        if let Some(p) = srv_p {
            return Ok(p);
        }

        Ok(self.get_settings()?.global_min_priority)
    }

    pub fn export_messages(&self, req: &ExportMessagesRequest) -> Result<usize, String> {
        let (where_sql, values) = Self::build_query_clauses(
            req.server_id.as_deref(),
            req.app_id.as_deref(),
            req.filter.as_str(),
            req.search.as_deref(),
            req.start_ts,
            req.end_ts,
            "m.",
        );

        let sql = format!(
            "SELECT m.id, m.created_at, COALESCE(s.name, m.server_id),
                    COALESCE(a.name, 'App #' || m.remote_app_id),
                    m.title, m.message, m.priority, m.direction, m.is_read, m.is_starred,
                    m.remote_msg_id, m.extras_json
             FROM messages m
             LEFT JOIN servers s ON s.id = m.server_id
             LEFT JOIN applications a ON a.id = m.app_id
             {where_sql}
             ORDER BY m.created_ts DESC, m.remote_msg_id DESC, m.id DESC"
        );

        struct ExportRow {
            id: i64,
            created_at: String,
            server_name: String,
            app_name: String,
            title: String,
            message: String,
            priority: i64,
            direction: String,
            is_read: bool,
            is_starred: bool,
            remote_msg_id: i64,
            extras: Option<Value>,
        }

        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| format!("编译导出查询失败: {e}"))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(values.iter()), |row| {
                let extras_str: Option<String> = row.get(11)?;
                Ok(ExportRow {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    server_name: row.get(2)?,
                    app_name: row.get(3)?,
                    title: row.get(4)?,
                    message: row.get(5)?,
                    priority: row.get(6)?,
                    direction: row.get(7)?,
                    is_read: row.get::<_, i64>(8)? != 0,
                    is_starred: row.get::<_, i64>(9)? != 0,
                    remote_msg_id: row.get(10)?,
                    extras: extras_str.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
                })
            })
            .map_err(|e| format!("执行导出查询失败: {e}"))?;

        let mut items = Vec::new();
        for r in rows {
            items.push(r.map_err(|e| format!("读取导出记录失败: {e}"))?);
        }
        let count = items.len();

        let dest = Path::new(&req.dest_path);
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建导出目录失败: {e}"))?;
            }
        }

        if req.format.eq_ignore_ascii_case("csv") {
            fn csv_cell(v: &str) -> String {
                if v.contains([',', '"', '\n', '\r']) {
                    format!("\"{}\"", v.replace('"', "\"\""))
                } else {
                    v.to_string()
                }
            }

            let mut out = String::from(
                "\u{FEFF}id,created_at,server_name,app_name,title,message,priority,direction,is_read,is_starred,remote_msg_id\r\n",
            );
            for item in &items {
                let line = format!(
                    "{},{},{},{},{},{},{},{},{},{},{}\r\n",
                    item.id,
                    csv_cell(&item.created_at),
                    csv_cell(&item.server_name),
                    csv_cell(&item.app_name),
                    csv_cell(&item.title),
                    csv_cell(&item.message),
                    item.priority,
                    csv_cell(&item.direction),
                    item.is_read,
                    item.is_starred,
                    item.remote_msg_id
                );
                out.push_str(&line);
            }
            std::fs::write(dest, out.as_bytes()).map_err(|e| format!("写入 CSV 文件失败: {e}"))?;
        } else {
            let json_items: Vec<Value> = items
                .into_iter()
                .map(|item| {
                    json!({
                        "id": item.id,
                        "createdAt": item.created_at,
                        "serverName": item.server_name,
                        "appName": item.app_name,
                        "title": item.title,
                        "message": item.message,
                        "priority": item.priority,
                        "direction": item.direction,
                        "isRead": item.is_read,
                        "isStarred": item.is_starred,
                        "remoteMsgId": item.remote_msg_id,
                        "extras": item.extras
                    })
                })
                .collect();
            let text = serde_json::to_string_pretty(&json_items)
                .map_err(|e| format!("序列化 JSON 失败: {e}"))?;
            std::fs::write(dest, text.as_bytes()).map_err(|e| format!("写入 JSON 文件失败: {e}"))?;
        }

        Ok(count)
    }

    pub fn backup_database_to(&self, dest_path: &Path) -> Result<u64, String> {
        let same_target = match (
            std::fs::canonicalize(&self.db_path),
            dest_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .and_then(|p| std::fs::canonicalize(p).ok())
                .map(|p| dest_path.file_name().map(|n| p.join(n)))
                .flatten(),
        ) {
            (Ok(cur), Some(target)) => cur == target,
            _ => dest_path == self.db_path,
        };
        if same_target {
            return Err("备份目标不能与当前正在使用的数据库文件相同".to_string());
        }

        if let Some(parent) = dest_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建备份目录失败: {e}"))?;
            }
        }
        if dest_path.exists() {
            std::fs::remove_file(dest_path)
                .map_err(|e| format!("覆盖已有备份文件失败: {e}"))?;
        }
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = dest_path.as_os_str().to_os_string();
            sidecar.push(suffix);
            let sidecar_path = PathBuf::from(sidecar);
            if sidecar_path.exists() {
                let _ = std::fs::remove_file(sidecar_path);
            }
        }

        let dest_str = dest_path.to_string_lossy().to_string();
        self.conn
            .execute("VACUUM INTO ?1", params![dest_str])
            .map_err(|e| format!("执行 SQLite 热备份失败: {e}"))?;

        let meta =
            std::fs::metadata(dest_path).map_err(|e| format!("读取备份文件大小失败: {e}"))?;
        Ok(meta.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("gotify_desktop_test_{}_{}.db", name, std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn test_dedup_search_and_priority_fallback() {
        let path = temp_db_path("core");
        let db = Database::open(&path).expect("open temp db");

        let srv1 = ServerDto {
            id: "s1".into(),
            name: "NAS".into(),
            url: "https://nas.local".into(),
            auth_mode: "password".into(),
            username: Some("admin".into()),
            status: "online".into(),
            last_error: None,
            min_priority: Some(6),
            enabled: true,
            allow_insecure_tls: false,
            last_synced_remote_id: 0,
            created_at: "2026-11-25T10:00:00Z".into(),
        };
        let srv2 = ServerDto {
            id: "s2".into(),
            name: "Cloud".into(),
            url: "https://cloud.local".into(),
            auth_mode: "token".into(),
            username: None,
            status: "online".into(),
            last_error: None,
            min_priority: None,
            enabled: true,
            allow_insecure_tls: false,
            last_synced_remote_id: 0,
            created_at: "2026-11-25T10:01:00Z".into(),
        };
        db.insert_server(&srv1).unwrap();
        db.insert_server(&srv2).unwrap();

        let app1 = ApplicationDto {
            id: "s1:1".into(),
            server_id: "s1".into(),
            remote_id: 1,
            name: "Monitor".into(),
            description: "Alerts".into(),
            image_url: None,
            local_icon_path: None,
            has_app_token: true,
            app_token_preview: Some("A123...xyz".into()),
            min_priority: Some(2),
            default_priority: 0,
            internal: false,
            last_used: None,
        };
        db.upsert_applications("s1", &[app1]).unwrap();

        assert_eq!(db.get_effective_min_priority("s1", 1).unwrap(), 2);
        assert_eq!(db.get_effective_min_priority("s1", 99).unwrap(), 6);
        assert_eq!(db.get_effective_min_priority("s2", 1).unwrap(), 4);

        let (_, new1) = db
            .upsert_message("s1", 1, 10, "CPU 告警", "负载 95%", 8, None, "received", false, "2026-11-25T10:02:00Z")
            .unwrap();
        let (_, dup1) = db
            .upsert_message("s1", 1, 10, "CPU 告警", "负载 95%", 8, None, "received", false, "2026-11-25T10:02:00Z")
            .unwrap();
        let (_, new2) = db
            .upsert_message("s2", 1, 10, "Cloud 通知", "100% 完成", 3, None, "received", false, "2026-11-25T10:03:00Z")
            .unwrap();

        assert!(new1);
        assert!(!dup1);
        assert!(new2);

        let found = db
            .query_messages(&QueryMessagesRequest {
                server_id: None,
                app_id: None,
                filter: "all".into(),
                search: Some("100%".into()),
                start_ts: None,
                end_ts: None,
                limit: Some(50),
                offset: Some(0),
            })
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].server_id, "s2");

        // Test time-range filtering (s1 msg is 10:02:00Z, s2 msg is 10:03:00Z)
        let start_s2 = chrono::DateTime::parse_from_rfc3339("2026-11-25T10:02:30Z")
            .unwrap()
            .timestamp_millis();
        let range_found = db
            .query_messages(&QueryMessagesRequest {
                server_id: None,
                app_id: None,
                filter: "all".into(),
                search: None,
                start_ts: Some(start_s2),
                end_ts: None,
                limit: Some(50),
                offset: Some(0),
            })
            .unwrap();
        assert_eq!(range_found.len(), 1);
        assert_eq!(range_found[0].server_id, "s2");

        let (total_unread, _, _) = db.get_unread_counts().unwrap();
        assert_eq!(total_unread, 2);

        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_created_ts_migration_backfill() {
        let path = temp_db_path("migrate");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "
                CREATE TABLE servers (
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, url TEXT NOT NULL, auth_mode TEXT NOT NULL,
                    username TEXT, status TEXT NOT NULL, last_error TEXT, min_priority INTEGER,
                    enabled INTEGER NOT NULL, allow_insecure_tls INTEGER NOT NULL,
                    last_synced_remote_id INTEGER NOT NULL, created_at TEXT NOT NULL
                );
                CREATE TABLE applications (
                    id TEXT PRIMARY KEY, server_id TEXT NOT NULL, remote_id INTEGER NOT NULL,
                    name TEXT NOT NULL, description TEXT NOT NULL, image_url TEXT, local_icon_path TEXT,
                    has_app_token INTEGER NOT NULL, app_token_preview TEXT, min_priority INTEGER,
                    default_priority INTEGER NOT NULL
                );
                CREATE TABLE messages (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, server_id TEXT NOT NULL, app_id TEXT,
                    remote_app_id INTEGER NOT NULL, remote_msg_id INTEGER NOT NULL, title TEXT NOT NULL,
                    message TEXT NOT NULL, priority INTEGER NOT NULL, extras_json TEXT,
                    direction TEXT NOT NULL, is_read INTEGER NOT NULL, created_at TEXT NOT NULL
                );
                INSERT INTO servers VALUES ('s1','S1','https://a','token',NULL,'online',NULL,NULL,1,0,0,'2026-11-25T00:00:00Z');
                INSERT INTO messages VALUES (1,'s1',NULL,1,1,'Old','Msg',5,NULL,'received',0,'2026-11-25T08:00:00+08:00');
                ",
            )
            .unwrap();
        }
        let db = Database::open(&path).expect("reopen and migrate");
        let ts = chrono::DateTime::parse_from_rfc3339("2026-11-25T08:00:00+08:00")
            .unwrap()
            .timestamp_millis();
        let list = db
            .query_messages(&QueryMessagesRequest {
                server_id: None,
                app_id: None,
                filter: "all".into(),
                search: None,
                start_ts: Some(ts),
                end_ts: Some(ts),
                limit: Some(10),
                offset: Some(0),
            })
            .unwrap();
        assert_eq!(list.len(), 1);
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_clear_local_messages_filters() {
        let path = temp_db_path("clear");
        let db = Database::open(&path).expect("open temp db");

        let make_srv = |id: &str| ServerDto {
            id: id.into(),
            name: id.into(),
            url: "https://a.local".into(),
            auth_mode: "token".into(),
            username: None,
            status: "online".into(),
            last_error: None,
            min_priority: None,
            enabled: true,
            allow_insecure_tls: false,
            last_synced_remote_id: 0,
            created_at: "2026-11-25T00:00:00Z".into(),
        };
        db.insert_server(&make_srv("s1")).unwrap();
        db.insert_server(&make_srv("s2")).unwrap();

        let make_app = |sid: &str, rid: i64| ApplicationDto {
            id: format!("{sid}:{rid}"),
            server_id: sid.into(),
            remote_id: rid,
            name: format!("App{rid}"),
            description: "".into(),
            image_url: None,
            local_icon_path: None,
            has_app_token: false,
            app_token_preview: None,
            min_priority: None,
            default_priority: 0,
            internal: false,
            last_used: None,
        };
        db.upsert_applications("s1", &[make_app("s1", 1), make_app("s1", 2)])
            .unwrap();
        db.upsert_applications("s2", &[make_app("s2", 1)]).unwrap();

        db.upsert_message("s1", 1, 1, "T1", "B1", 4, None, "received", true, "2026-11-20T10:00:00Z")
            .unwrap();
        db.upsert_message("s1", 1, 2, "T2", "B2", 4, None, "received", false, "2026-11-24T10:00:00Z")
            .unwrap();
        db.upsert_message("s1", 2, 3, "T3", "B3", 4, None, "received", true, "2026-11-24T10:00:00Z")
            .unwrap();
        db.upsert_message("s2", 1, 1, "T4", "B4", 4, None, "received", true, "2026-11-20T10:00:00Z")
            .unwrap();

        let cutoff = chrono::DateTime::parse_from_rfc3339("2026-11-22T00:00:00Z")
            .unwrap()
            .timestamp_millis();

        // Preview s1 + app s1:1 + only_read=true -> 1 message (msg id 1)
        let req_preview = ClearLocalMessagesRequest {
            server_id: Some("s1".into()),
            app_id: Some("s1:1".into()),
            start_ts: None,
            end_ts: Some(cutoff),
            only_read: true,
            skip_starred: false,
        };
        assert_eq!(db.count_local_messages(&req_preview).unwrap(), 1);
        assert_eq!(db.clear_local_messages(&req_preview).unwrap(), 1);

        // Remaining total = 3 (s1:1 unread, s1:2 read, s2:1 read)
        assert_eq!(
            db.count_local_messages(&ClearLocalMessagesRequest {
                server_id: None,
                app_id: None,
                start_ts: None,
                end_ts: None,
                only_read: false,
                skip_starred: false,
            })
            .unwrap(),
            3
        );

        // Clear all of s1 -> removes 2, leaving s2's 1 message
        assert_eq!(
            db.clear_local_messages(&ClearLocalMessagesRequest {
                server_id: Some("s1".into()),
                app_id: Some("all".into()),
                start_ts: None,
                end_ts: None,
                only_read: false,
                skip_starred: false,
            })
            .unwrap(),
            2
        );
        assert_eq!(db.get_storage_stats().unwrap().total_messages, 1);

        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_star_export_backup_and_metadata_migrations() {
        let path = temp_db_path("star_export_backup");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "
                CREATE TABLE servers (
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, url TEXT NOT NULL, auth_mode TEXT NOT NULL,
                    username TEXT, status TEXT NOT NULL, last_error TEXT, min_priority INTEGER,
                    enabled INTEGER NOT NULL, allow_insecure_tls INTEGER NOT NULL,
                    last_synced_remote_id INTEGER NOT NULL, created_at TEXT NOT NULL
                );
                CREATE TABLE applications (
                    id TEXT PRIMARY KEY, server_id TEXT NOT NULL, remote_id INTEGER NOT NULL,
                    name TEXT NOT NULL, description TEXT NOT NULL, image_url TEXT, local_icon_path TEXT,
                    has_app_token INTEGER NOT NULL, app_token_preview TEXT, min_priority INTEGER,
                    default_priority INTEGER NOT NULL
                );
                CREATE TABLE messages (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, server_id TEXT NOT NULL, app_id TEXT,
                    remote_app_id INTEGER NOT NULL, remote_msg_id INTEGER NOT NULL, title TEXT NOT NULL,
                    message TEXT NOT NULL, priority INTEGER NOT NULL, extras_json TEXT,
                    direction TEXT NOT NULL, is_read INTEGER NOT NULL, created_at TEXT NOT NULL,
                    created_ts INTEGER NOT NULL DEFAULT 0
                );
                INSERT INTO servers VALUES ('s1','NAS','https://nas.local','token',NULL,'online',NULL,NULL,1,0,0,'2026-11-26T00:00:00Z');
                INSERT INTO applications VALUES ('s1:1','s1',1,'OTP','验证码转发',NULL,NULL,0,NULL,NULL,5);
                INSERT INTO messages VALUES (1,'s1','s1:1',1,101,'银行通知','验证码 123456',8,NULL,'received',1,'2026-11-26T09:00:00Z',1795683600000);
                INSERT INTO messages VALUES (2,'s1','s1:1',1,102,'日常告警','磁盘空间 80%, 请注意 \"清理\"',5,NULL,'received',1,'2026-11-26T09:05:00Z',1795683900000);
                ",
            )
            .unwrap();
        }

        let db = Database::open(&path).expect("migrate existing schema");
        let apps = db.list_applications(Some("s1")).unwrap();
        assert_eq!(apps.len(), 1);
        assert!(!apps[0].internal);
        assert!(apps[0].last_used.is_none());

        // Star message 1 and filter by "starred"
        db.set_message_starred(1, true).unwrap();
        let starred = db
            .query_messages(&QueryMessagesRequest {
                server_id: None,
                app_id: None,
                filter: "starred".into(),
                search: None,
                start_ts: None,
                end_ts: None,
                limit: Some(20),
                offset: Some(0),
            })
            .unwrap();
        assert_eq!(starred.len(), 1);
        assert_eq!(starred[0].id, 1);
        assert!(starred[0].is_starred);

        // clean_read_messages and skip_starred=true must preserve starred message 1
        assert_eq!(db.clean_read_messages(None).unwrap(), 1);
        assert_eq!(db.get_storage_stats().unwrap().total_messages, 1);
        assert!(db.get_message_by_id(1).unwrap().unwrap().is_starred);

        // Export JSON and CSV
        let json_path = std::env::temp_dir().join(format!("gotify_export_{}.json", std::process::id()));
        let csv_path = std::env::temp_dir().join(format!("gotify_export_{}.csv", std::process::id()));
        let backup_path = std::env::temp_dir().join(format!("gotify_backup_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&json_path);
        let _ = std::fs::remove_file(&csv_path);
        let _ = std::fs::remove_file(&backup_path);

        let exported_json = db
            .export_messages(&ExportMessagesRequest {
                dest_path: json_path.to_string_lossy().to_string(),
                format: "json".into(),
                server_id: None,
                app_id: None,
                filter: "starred".into(),
                search: None,
                start_ts: None,
                end_ts: None,
            })
            .unwrap();
        assert_eq!(exported_json, 1);
        let json_content = std::fs::read_to_string(&json_path).unwrap();
        assert!(json_content.contains("123456"));
        assert!(json_content.contains("\"isStarred\": true"));

        let exported_csv = db
            .export_messages(&ExportMessagesRequest {
                dest_path: csv_path.to_string_lossy().to_string(),
                format: "csv".into(),
                server_id: None,
                app_id: None,
                filter: "all".into(),
                search: None,
                start_ts: None,
                end_ts: None,
            })
            .unwrap();
        assert_eq!(exported_csv, 1);
        let csv_bytes = std::fs::read(&csv_path).unwrap();
        assert!(csv_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));

        let backup_size = db.backup_database_to(&backup_path).unwrap();
        assert!(backup_size > 0);
        let backup_db = Database::open(&backup_path).expect("open backed-up sqlite db");
        assert_eq!(backup_db.get_storage_stats().unwrap().total_messages, 1);

        drop(backup_db);
        drop(db);
        let _ = std::fs::remove_file(&json_path);
        let _ = std::fs::remove_file(&csv_path);
        let _ = std::fs::remove_file(&backup_path);
        let _ = std::fs::remove_file(&path);
    }
}
