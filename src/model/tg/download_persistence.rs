use crate::common::error::Result;
use crate::model::tg::args::atg_download::{TgDownloadRecord, TgDownloadTask};
use crate::service::prelude::*;
use sea_orm::{ConnectionTrait, DbBackend, QueryResult, Statement};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadSnapshot {
    pub task: TgDownloadTask,
    pub records: Vec<TgDownloadRecord>,
    pub last_scanned_message_id: Option<i32>,
    pub pause_requested: bool,
}

pub struct TgDownloadPersistence;

impl TgDownloadPersistence {
    pub async fn ensure_schema() -> Result<()> {
        let db = DB_WRITE().await;
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS tg_download_task_state (\
                task_id BIGINT NOT NULL PRIMARY KEY,\
                snapshot_json TEXT NOT NULL,\
                updated_at TIMESTAMP\
            )",
        )
        .await?;
        Ok(())
    }

    pub async fn save_state(snapshot: &DownloadSnapshot) -> Result<()> {
        Self::ensure_schema().await?;
        let json = serde_json::to_string(snapshot).map_err(|error| {
            crate::common::error::Error::Message(format!("序列化下载任务失败: {error}"))
        })?;
        let db = DB_WRITE().await;
        let backend = db.get_database_backend();
        let statement = match backend {
            DbBackend::Sqlite => Statement::from_sql_and_values(
                backend,
                "INSERT INTO tg_download_task_state (task_id, snapshot_json, updated_at) VALUES (?, ?, CURRENT_TIMESTAMP) ON CONFLICT(task_id) DO UPDATE SET snapshot_json = excluded.snapshot_json, updated_at = CURRENT_TIMESTAMP",
                [snapshot.task.task_id.into(), json.into()],
            ),
            DbBackend::MySql => Statement::from_sql_and_values(
                backend,
                "INSERT INTO tg_download_task_state (task_id, snapshot_json, updated_at) VALUES (?, ?, CURRENT_TIMESTAMP) ON DUPLICATE KEY UPDATE snapshot_json = VALUES(snapshot_json), updated_at = CURRENT_TIMESTAMP",
                [snapshot.task.task_id.into(), json.into()],
            ),
            _ => Statement::from_sql_and_values(
                backend,
                "INSERT INTO tg_download_task_state (task_id, snapshot_json, updated_at) VALUES ($1, $2, CURRENT_TIMESTAMP) ON CONFLICT(task_id) DO UPDATE SET snapshot_json = EXCLUDED.snapshot_json, updated_at = CURRENT_TIMESTAMP",
                [snapshot.task.task_id.into(), json.into()],
            ),
        };
        db.execute(statement).await?;
        Ok(())
    }

    pub async fn load_all() -> Result<Vec<DownloadSnapshot>> {
        Self::ensure_schema().await?;
        let db = DB_WRITE().await;
        let rows: Vec<QueryResult> = db
            .query_all(Statement::from_string(
                db.get_database_backend(),
                "SELECT snapshot_json FROM tg_download_task_state ORDER BY updated_at ASC"
                    .to_string(),
            ))
            .await?;
        rows.into_iter()
            .map(|row| {
                let json: String = row.try_get("", "snapshot_json")?;
                serde_json::from_str(&json).map_err(|error| {
                    crate::common::error::Error::Message(format!("读取下载任务快照失败: {error}"))
                })
            })
            .collect()
    }

    pub async fn delete_state(task_id: i64) -> Result<()> {
        Self::ensure_schema().await?;
        let db = DB_WRITE().await;
        let statement = match db.get_database_backend() {
            DbBackend::Postgres => Statement::from_sql_and_values(
                DbBackend::Postgres,
                "DELETE FROM tg_download_task_state WHERE task_id = $1",
                [task_id.into()],
            ),
            backend => Statement::from_sql_and_values(
                backend,
                "DELETE FROM tg_download_task_state WHERE task_id = ?",
                [task_id.into()],
            ),
        };
        db.execute(statement).await?;
        Ok(())
    }
}
