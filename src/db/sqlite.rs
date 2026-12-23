use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, DbErr, Statement, TransactionTrait};

/// Keep the emptiness check and all base schema / seed writes on one connection.
/// Existing databases, including incomplete ones, must never be reseeded.
pub(super) async fn bootstrap(db: &DatabaseConnection) -> Result<(), DbErr> {
    let tx = db.begin().await?;
    let existing = tx
        .query_one(Statement::from_string(
            DbBackend::Sqlite,
            "SELECT 1 FROM sqlite_master WHERE name NOT GLOB 'sqlite_*' LIMIT 1",
        ))
        .await?;
    if existing.is_none() {
        tx.execute_unprepared(include_str!("../../qiluo_sqlite.sql"))
            .await?;
    }
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tg::{
        entity::tg_download_template, model::mtg_download_template::TgDownloadTemplateModel,
    };
    use sea_orm::{Database, EntityTrait};

    #[tokio::test]
    async fn first_start_seeds_once_and_keeps_edits() {
        let db = Database::connect("sqlite::memory:").await.unwrap();
        bootstrap(&db).await.unwrap();
        let deleted = db.execute_unprepared("DELETE FROM sys_user").await.unwrap();
        assert!(deleted.rows_affected() > 0);
        bootstrap(&db).await.unwrap();
        let deleted = db.execute_unprepared("DELETE FROM sys_user").await.unwrap();
        assert_eq!(deleted.rows_affected(), 0);
    }

    #[tokio::test]
    async fn existing_schema_is_not_reseeded_and_templates_round_trip() {
        let db = Database::connect("sqlite::memory:").await.unwrap();
        TgDownloadTemplateModel::ensure_table_on(&db).await.unwrap();
        db.execute_unprepared(
            "INSERT INTO tg_download_template (id, name, initial_limit, download_order, \
             media_types, caption_keywords, created_at) VALUES \
             (7467808818831725569, '测试', 10, 'desc', 'image', '', '2026-01-02 03:04:05')",
        )
        .await
        .unwrap();
        bootstrap(&db).await.unwrap();
        TgDownloadTemplateModel::ensure_table_on(&db).await.unwrap();
        let row = tg_download_template::Entity::find_by_id(7467808818831725569_i64)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.name, "测试");
        assert_eq!(row.rules_json, "{}");
        assert!(row.created_at.is_some());
        assert!(db
            .query_one(Statement::from_string(
                DbBackend::Sqlite,
                "SELECT 1 FROM sqlite_master WHERE name = 'sys_user'"
            ))
            .await
            .unwrap()
            .is_none());
    }
}
