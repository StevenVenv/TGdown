//! Reusable rules for creating Telegram download monitoring tasks.

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "tg_download_template")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    pub name: String,
    pub remark: Option<String>,
    pub initial_limit: i32,
    #[sea_orm(column_name = "download_order")]
    pub download_order: String,
    /// Empty means all supported media; otherwise stores comma-separated media type keys.
    pub media_types: String,
    /// Empty means no caption keyword filter.
    pub caption_keywords: String,
    #[sea_orm(default_value = "{}")]
    pub rules_json: String,
    pub created_at: Option<DateTime>,
    pub updated_at: Option<DateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
