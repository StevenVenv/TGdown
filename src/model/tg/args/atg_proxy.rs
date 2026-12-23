use crate::model::prelude::*;
use serde::{Deserialize, Serialize};
use validator::Validate;

/// 代理配置（返回给前端，密码不回显）
#[derive(Debug, Clone, Serialize, Deserialize, FromQueryResult, Validate)]
pub struct TgProxyResp {
    #[serde(with = "i64_to_string")]
    pub id: i64,
    pub enable: String,
    pub proxy_type: String,
    pub host: String,
    pub port: i32,
    pub username: String,
    /// 是否已设置密码（不返回明文）
    pub has_password: bool,
    pub remark: Option<String>,
    pub last_check_at: Option<DateTime>,
    pub last_check_ok: String,
    pub last_latency: i32,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct TgProxySave {
    /// 是否启用
    pub enable: String,
    #[validate(length(min = 1, max = 16))]
    pub proxy_type: String,
    #[validate(length(min = 1, max = 255))]
    pub host: String,
    #[validate(range(min = 1, max = 65535))]
    pub port: i32,
    #[validate(length(max = 128))]
    pub username: String,
    /// 为 None 表示不修改密码；为空字符串表示清除密码
    #[validate(length(max = 512))]
    pub password: Option<String>,
    #[validate(length(max = 255))]
    pub remark: Option<String>,
}

/// 连通性测试参数（允许不保存直接测试）
#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct TgProxyTest {
    #[validate(length(min = 1, max = 255))]
    pub host: String,
    #[validate(range(min = 1, max = 65535))]
    pub port: i32,
    #[validate(length(max = 128))]
    pub username: String,
    #[validate(length(max = 512))]
    pub password: String,
}
