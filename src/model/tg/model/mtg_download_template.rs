use crate::common::error::{Error, Result};
use crate::model::prelude::*;
use crate::model::tg::args::atg_download_template::*;
use crate::model::tg::entity::tg_download_template::{self, ActiveModel};
use chrono::Local;
use sea_orm::{ConnectionTrait, EntityTrait, QueryOrder, Set};

pub struct TgDownloadTemplateModel;

const ALLOWED_MEDIA_TYPES: [&str; 4] = ["image", "video", "sticker", "file"];

impl TgDownloadTemplateModel {
    /// The existing TG tables are managed outside the legacy migration runner.
    /// Keep this small additive table idempotent and compatible with configured DB backends.
    async fn ensure_table() -> Result<()> {
        let db = DB().await;
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS tg_download_template (\
                id BIGINT NOT NULL PRIMARY KEY, \
                name VARCHAR(80) NOT NULL, \
                remark VARCHAR(255), \
                initial_limit INTEGER NOT NULL, \
                download_order VARCHAR(4) NOT NULL, \
                media_types TEXT NOT NULL, \
                caption_keywords TEXT NOT NULL, \
                rules_json TEXT NOT NULL DEFAULT '{}', \
                created_at TIMESTAMP, \
                updated_at TIMESTAMP\
            )",
        )
        .await?;
        Self::ensure_rules_column().await?;
        Ok(())
    }

    async fn ensure_rules_column() -> Result<()> {
        let db = DB().await;
        let sql = match db.get_database_backend() {
            sea_orm::DatabaseBackend::Sqlite => {
                "SELECT 1 FROM pragma_table_info('tg_download_template') WHERE name = 'rules_json'"
            }
            sea_orm::DatabaseBackend::MySql => "SELECT 1 FROM information_schema.columns WHERE table_schema = DATABASE() AND table_name = 'tg_download_template' AND column_name = 'rules_json'",
            sea_orm::DatabaseBackend::Postgres => "SELECT 1 FROM information_schema.columns WHERE table_schema = current_schema() AND table_name = 'tg_download_template' AND column_name = 'rules_json'",
        };
        let column_exists = db
            .query_one(sea_orm::Statement::from_string(
                db.get_database_backend(),
                sql.to_string(),
            ))
            .await?
            .is_some();
        if !column_exists {
            db.execute_unprepared(
                "ALTER TABLE tg_download_template ADD COLUMN rules_json TEXT NOT NULL DEFAULT '{}'",
            )
            .await?;
        }
        Ok(())
    }

    fn to_dto(model: tg_download_template::Model) -> TgDownloadTemplate {
        // `upload_mode` was added after the first template schema. Keep old
        // templates that already publish through their historical Bot API
        // route instead of silently switching them to the logged-in account.
        let mut rules: TgTemplateRules =
            serde_json::from_str(&model.rules_json).unwrap_or_default();
        if !model.rules_json.contains("\"upload_mode\"") && rules.publish_mode != "none" {
            rules.upload_mode = "bot".into();
        }
        TgDownloadTemplate {
            id: model.id,
            name: model.name,
            remark: model.remark,
            initial_limit: model.initial_limit.clamp(1, 5000) as u16,
            order: model.download_order,
            media_types: split_values(&model.media_types),
            caption_keywords: split_values(&model.caption_keywords),
            rules,
            created_at: model
                .created_at
                .map(|value| value.to_string())
                .unwrap_or_default(),
            updated_at: model
                .updated_at
                .map(|value| value.to_string())
                .unwrap_or_default(),
        }
    }

    pub async fn list() -> Result<Vec<TgDownloadTemplate>> {
        Self::ensure_table().await?;
        let db = DB().await;
        Ok(tg_download_template::Entity::find()
            .order_by_desc(tg_download_template::Column::UpdatedAt)
            .all(db)
            .await?
            .into_iter()
            .map(Self::to_dto)
            .collect())
    }

    pub async fn get(id: i64) -> Result<Option<TgDownloadTemplate>> {
        Self::ensure_table().await?;
        let db = DB().await;
        Ok(tg_download_template::Entity::find_by_id(id)
            .one(db)
            .await?
            .map(Self::to_dto))
    }

    pub async fn get_model(id: i64) -> Result<Option<tg_download_template::Model>> {
        Self::ensure_table().await?;
        let db = DB().await;
        Ok(tg_download_template::Entity::find_by_id(id).one(db).await?)
    }

    pub async fn save(arg: TgDownloadTemplateSave) -> Result<TgDownloadTemplate> {
        Self::ensure_table().await?;
        arg.validate()
            .map_err(|error| Error::bad_request(format!("模板校验失败: {error}")))?;
        if !matches!(arg.order.as_str(), "asc" | "desc") {
            return Err(Error::bad_request("下载顺序必须为 asc 或 desc"));
        }
        arg.rules
            .validate_rules()
            .map_err(|message| Error::bad_request(format!("模板校验失败: {message}")))?;
        if arg
            .media_types
            .iter()
            .any(|value| !ALLOWED_MEDIA_TYPES.contains(&value.as_str()))
        {
            return Err(Error::bad_request("模板包含不支持的媒体类型"));
        }
        if arg
            .caption_keywords
            .iter()
            .any(|value| value.chars().count() > 100)
        {
            return Err(Error::bad_request("单个说明文字关键词最多 100 个字符"));
        }
        if arg.caption_keywords.len() > 100 {
            return Err(Error::bad_request("模板关键词数量不能超过 100 个"));
        }
        let name = arg.name.trim().to_string();
        if name.is_empty() {
            return Err(Error::bad_request("模板名称不能为空"));
        }
        let media_types = join_values(arg.media_types);
        let caption_keywords = join_values(arg.caption_keywords);
        let rules_json = serde_json::to_string(&arg.rules)
            .map_err(|error| Error::Message(format!("序列化模板规则失败: {error}")))?;
        let now = Local::now().naive_local();
        let db = DB().await;
        let model = if let Some(id) = arg.id {
            let existing = tg_download_template::Entity::find_by_id(id)
                .one(db)
                .await?
                .ok_or_else(|| Error::not_found("任务模板不存在"))?;
            let mut active: ActiveModel = existing.into();
            active.name = Set(name);
            active.remark = Set(arg.remark);
            active.initial_limit = Set(arg.initial_limit as i32);
            active.download_order = Set(arg.order);
            active.media_types = Set(media_types);
            active.caption_keywords = Set(caption_keywords);
            active.rules_json = Set(rules_json);
            active.updated_at = Set(Some(now));
            active.update(db).await?
        } else {
            tg_download_template::Entity::insert(ActiveModel {
                id: Set(GID().await),
                name: Set(name),
                remark: Set(arg.remark),
                initial_limit: Set(arg.initial_limit as i32),
                download_order: Set(arg.order),
                media_types: Set(media_types),
                caption_keywords: Set(caption_keywords),
                rules_json: Set(rules_json),
                created_at: Set(Some(now)),
                updated_at: Set(Some(now)),
            })
            .exec_with_returning(db)
            .await?
        };
        Ok(Self::to_dto(model))
    }

    pub async fn delete(id: i64) -> Result<()> {
        Self::ensure_table().await?;
        let db = DB().await;
        let result = tg_download_template::Entity::delete_by_id(id)
            .exec(db)
            .await?;
        if result.rows_affected == 0 {
            return Err(Error::not_found("任务模板不存在"));
        }
        Ok(())
    }
}

fn split_values(value: &str) -> Vec<String> {
    value
        .split('\n')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}

fn join_values(values: Vec<String>) -> String {
    values
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
