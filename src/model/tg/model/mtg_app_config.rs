use crate::model::prelude::*;
pub use crate::model::tg::args::atg_app_config::*;
pub use crate::model::tg::entity::tg_app_config::{self, ActiveModel, Model as TgAppConfigModel};
use chrono::Local;

/// 固定使用这一条记录
const APP_CONFIG_ID: i64 = 1;

/// Telegram Desktop 的公开应用凭据（作为未配置时的回退值）
pub const FALLBACK_APP_ID: i32 = 2040;
pub const FALLBACK_APP_HASH: &str = "b18441a1ff607e10a989891a5462e627";

impl TgAppConfigModel {
    /// 读取配置（不存在则返回默认值，hash 掩码）
    pub async fn get() -> Result<TgAppConfigResp> {
        let db = DB().await;
        match tg_app_config::Entity::find_by_id(APP_CONFIG_ID)
            .one(db)
            .await?
        {
            Some(m) => {
                let using_fallback = !is_custom_config(m.app_id, &m.app_hash);
                let configured = !using_fallback;
                Ok(TgAppConfigResp {
                    id: m.id,
                    app_id: m.app_id,
                    app_hash: mask_hash(&m.app_hash),
                    configured,
                    using_fallback,
                    effective_app_id: if using_fallback {
                        FALLBACK_APP_ID
                    } else {
                        m.app_id
                    },
                    remark: m.remark,
                })
            }
            None => Ok(TgAppConfigResp {
                id: APP_CONFIG_ID,
                app_id: FALLBACK_APP_ID,
                app_hash: mask_hash(FALLBACK_APP_HASH),
                configured: false,
                using_fallback: true,
                effective_app_id: FALLBACK_APP_ID,
                remark: Some("尚未配置，当前使用 Telegram Desktop 的公开默认值".to_string()),
            }),
        }
    }

    /// 保存配置
    pub async fn save(arg: TgAppConfigSave) -> Result<String> {
        let db = DB().await;
        let now = Local::now().naive_local();
        let next_hash = arg
            .app_hash
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| {
                if !is_valid_api_hash(value) {
                    return Err(crate::common::error::Error::bad_request(
                        "API Hash 必须是 32 位十六进制字符串",
                    ));
                }
                Ok(value.to_ascii_lowercase())
            })
            .transpose()?;

        match tg_app_config::Entity::find_by_id(APP_CONFIG_ID)
            .one(db)
            .await?
        {
            Some(m) => {
                let mut am: ActiveModel = m.into();
                am.app_id = Set(arg.app_id);
                if let Some(hash) = next_hash {
                    am.app_hash = Set(hash);
                }
                am.remark = Set(arg.remark);
                am.updated_at = Set(Some(now));
                am.update(db).await?;
            }
            None => {
                let Some(app_hash) = next_hash else {
                    return Err(crate::common::error::Error::bad_request(
                        "首次配置必须提供 API Hash",
                    ));
                };
                tg_app_config::Entity::insert(ActiveModel {
                    id: Set(APP_CONFIG_ID),
                    app_id: Set(arg.app_id),
                    app_hash: Set(app_hash),
                    remark: Set(arg.remark),
                    created_at: Set(Some(now)),
                    updated_at: Set(Some(now)),
                })
                .exec(db)
                .await?;
            }
        }
        Ok("Success".to_string())
    }

    /// 取出实际生效的 api_id / api_hash（供登录使用）
    ///
    /// 优先使用全局配置；未配置则回退到 Telegram Desktop 的公开值。
    pub async fn effective() -> Result<(i32, String)> {
        let db = DB().await;
        if let Some(m) = tg_app_config::Entity::find_by_id(APP_CONFIG_ID)
            .one(db)
            .await?
        {
            if is_custom_config(m.app_id, &m.app_hash) {
                return Ok((m.app_id, m.app_hash));
            }
        }
        Ok((FALLBACK_APP_ID, FALLBACK_APP_HASH.to_string()))
    }
}

/// 对 api_hash 做掩码，避免明文回显
fn mask_hash(hash: &str) -> String {
    let len = hash.chars().count();
    if len <= 8 {
        return "*".repeat(len);
    }
    let head: String = hash.chars().take(4).collect();
    let tail: String = hash.chars().skip(len - 4).collect();
    format!("{head}{}{tail}", "*".repeat(len - 8))
}

fn is_valid_api_hash(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_custom_config(app_id: i32, app_hash: &str) -> bool {
    app_id > 0
        && is_valid_api_hash(app_hash)
        && !(app_id == FALLBACK_APP_ID && app_hash.eq_ignore_ascii_case(FALLBACK_APP_HASH))
}

#[cfg(test)]
mod tests {
    use super::{is_custom_config, is_valid_api_hash, FALLBACK_APP_HASH, FALLBACK_APP_ID};

    #[test]
    fn api_hash_requires_32_hex_ascii_bytes() {
        assert!(is_valid_api_hash("b18441a1ff607e10a989891a5462e627"));
        assert!(is_valid_api_hash("B18441A1FF607E10A989891A5462E627"));
        assert!(!is_valid_api_hash("abc"));
        assert!(!is_valid_api_hash("b18441a1ff607e10a989891a5462e62z"));
        assert!(!is_valid_api_hash(" b18441a1ff607e10a989891a5462e627"));
    }

    #[test]
    fn bundled_credentials_are_reported_as_fallback() {
        assert!(!is_custom_config(FALLBACK_APP_ID, FALLBACK_APP_HASH));
        assert!(is_custom_config(12345, FALLBACK_APP_HASH));
    }
}
