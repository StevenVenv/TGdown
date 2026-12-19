use crate::model::prelude::*;
pub use crate::model::tg::args::atg_proxy::*;
pub use crate::model::tg::entity::tg_proxy_config::{self, ActiveModel, Model as TgProxyModel};
use chrono::Local;

/// 固定使用这一条记录作为全局代理配置
const PROXY_CONFIG_ID: i64 = 1;

impl TgProxyModel {
    /// 读取代理配置（不存在则返回默认空配置）
    pub async fn get() -> Result<TgProxyResp> {
        let db = DB().await;
        let m = tg_proxy_config::Entity::find_by_id(PROXY_CONFIG_ID)
            .one(db)
            .await?;

        Ok(match m {
            Some(m) => TgProxyResp {
                id: m.id,
                enable: m.enable,
                proxy_type: m.proxy_type,
                host: m.host,
                port: m.port,
                username: m.username,
                has_password: !m.password.is_empty(),
                remark: m.remark,
                last_check_at: m.last_check_at,
                last_check_ok: m.last_check_ok,
                last_latency: m.last_latency,
                last_error: m.last_error,
            },
            None => TgProxyResp {
                id: PROXY_CONFIG_ID,
                enable: "0".to_string(),
                proxy_type: "socks5".to_string(),
                host: String::new(),
                port: 0,
                username: String::new(),
                has_password: false,
                remark: None,
                last_check_at: None,
                last_check_ok: "0".to_string(),
                last_latency: 0,
                last_error: None,
            },
        })
    }

    /// 保存代理配置
    pub async fn save(arg: TgProxySave) -> Result<String> {
        let db = DB().await;
        let now = Local::now().naive_local();

        let existing = tg_proxy_config::Entity::find_by_id(PROXY_CONFIG_ID)
            .one(db)
            .await?;

        match existing {
            Some(m) => {
                let mut am: ActiveModel = m.into();
                am.enable = Set(arg.enable);
                am.proxy_type = Set(arg.proxy_type);
                am.host = Set(arg.host);
                am.port = Set(arg.port);
                am.username = Set(arg.username);
                // 仅当前端明确传入 password 时才更新
                if let Some(pwd) = arg.password {
                    am.password = Set(pwd);
                }
                am.remark = Set(arg.remark);
                am.updated_at = Set(Some(now));
                am.update(db).await?;
            }
            None => {
                let am = ActiveModel {
                    id: Set(PROXY_CONFIG_ID),
                    enable: Set(arg.enable),
                    proxy_type: Set(arg.proxy_type),
                    host: Set(arg.host),
                    port: Set(arg.port),
                    username: Set(arg.username),
                    password: Set(arg.password.unwrap_or_default()),
                    remark: Set(arg.remark),
                    last_check_at: Set(None),
                    last_check_ok: Set("0".to_string()),
                    last_latency: Set(0),
                    last_error: Set(None),
                    created_at: Set(Some(now)),
                    updated_at: Set(Some(now)),
                };
                tg_proxy_config::Entity::insert(am).exec(db).await?;
            }
        }

        Ok("Success".to_string())
    }

    /// 记录一次连通性测试结果
    pub async fn record_check(ok: bool, latency_ms: i32, error: Option<String>) -> Result<String> {
        let db = DB().await;
        let now = Local::now().naive_local();

        if let Some(m) = tg_proxy_config::Entity::find_by_id(PROXY_CONFIG_ID)
            .one(db)
            .await?
        {
            let mut am: ActiveModel = m.into();
            am.last_check_at = Set(Some(now));
            am.last_check_ok = Set(if ok { "1" } else { "0" }.to_string());
            am.last_latency = Set(latency_ms);
            am.last_error = Set(error);
            am.updated_at = Set(Some(now));
            am.update(db).await?;
            return Ok("Success".to_string());
        }
        Ok("Skipped".to_string())
    }

    /// 取出当前生效的代理 URL（未启用或未配置则返回 None）
    pub async fn active_proxy_url() -> Result<Option<String>> {
        let db = DB().await;
        let m = tg_proxy_config::Entity::find_by_id(PROXY_CONFIG_ID)
            .one(db)
            .await?;
        let Some(m) = m else { return Ok(None) };
        if m.enable != "1" || m.host.trim().is_empty() || m.port <= 0 {
            return Ok(None);
        }

        let host = crate::common::util::normalize_proxy_host(&m.host)?;
        let credentials = if m.username.is_empty() {
            String::new()
        } else {
            let username = crate::common::util::percent_encode_url_component(&m.username);
            let password = crate::common::util::percent_encode_url_component(&m.password);
            format!("{username}:{password}@")
        };
        Ok(Some(format!("socks5://{credentials}{host}:{}", m.port)))
    }
}
