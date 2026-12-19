use crate::model::prelude::*;
use serde::{Deserialize, Serialize};
use validator::Validate;

/// 应用配置（返回给前端，hash 做掩码处理）
#[derive(Debug, Clone, Serialize, Deserialize, FromQueryResult, Validate)]
pub struct TgAppConfigResp {
    #[serde(with = "i64_to_string")]
    pub id: i64,
    pub app_id: i32,
    /// 掩码后的 api_hash
    pub app_hash: String,
    /// 是否已配置
    pub configured: bool,
    /// 是否使用内置回退凭据
    pub using_fallback: bool,
    /// 实际生效的 API ID
    pub effective_app_id: i32,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct TgAppConfigSave {
    #[validate(range(min = 1))]
    pub app_id: i32,
    #[validate(length(min = 1, max = 128))]
    pub app_hash: Option<String>,
    #[validate(length(max = 255))]
    pub remark: Option<String>,
}
