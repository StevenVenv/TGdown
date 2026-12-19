//! `SeaORM` Entity for tg_proxy_config — SOCKS5 代理设置

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "tg_proxy_config")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    /// 是否启用：0=关闭 1=启用
    pub enable: String,
    /// 代理类型，目前仅支持 socks5
    pub proxy_type: String,
    pub host: String,
    pub port: i32,
    pub username: String,
    pub password: String,
    pub remark: Option<String>,
    pub last_check_at: Option<DateTime>,
    /// 最近一次连通性测试是否成功：0=失败 1=成功
    pub last_check_ok: String,
    /// 最近一次测试延迟（毫秒）
    pub last_latency: i32,
    pub last_error: Option<String>,
    pub created_at: Option<DateTime>,
    pub updated_at: Option<DateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
