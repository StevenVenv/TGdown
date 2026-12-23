use crate::model::prelude::*;
pub use crate::model::tg::args::atg_proxy::*;
pub use crate::model::tg::entity::tg_proxy_config::{self, ActiveModel, Model as TgProxyModel};
use chrono::Local;

/// 固定使用这一条记录作为全局代理配置
const PROXY_CONFIG_ID: i64 = 1;
// Serialize only the brief read/compare/write sections. Never hold during a network check.
static CONFIG_WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn same_connection(saved: &TgProxyModel, check: &TgProxyTest) -> bool {
    saved.host == check.host
        && saved.port == check.port
        && saved.username == check.username
        && saved.password == check.password
}

impl TgProxyModel {
    /// 读取代理配置（不存在则返回默认空配置）
    pub async fn get() -> Result<TgProxyResp> {
        let db = DB_WRITE().await;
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
        let _guard = CONFIG_WRITES.lock().await;
        Self::save_on(DB_WRITE().await, arg).await
    }

    async fn save_on(db: &DatabaseConnection, arg: TgProxySave) -> Result<String> {
        let now = Local::now().naive_local();

        let existing = tg_proxy_config::Entity::find_by_id(PROXY_CONFIG_ID)
            .one(db)
            .await?;

        match existing {
            Some(m) => {
                let changed =
                    m.host != arg.host || m.port != arg.port || m.username != arg.username;
                if changed && !m.password.is_empty() && arg.password.is_none() {
                    return Err(Error::bad_request(
                        "更换代理地址、端口或用户名时，请重新输入密码或明确清除密码",
                    ));
                }
                let reset_check = changed
                    || arg
                        .password
                        .as_ref()
                        .is_some_and(|value| value != &m.password);
                let mut am: ActiveModel = m.into();
                if reset_check {
                    am.last_check_at = Set(None);
                    am.last_check_ok = Set("0".into());
                    am.last_latency = Set(0);
                    am.last_error = Set(None);
                }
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

    /// Only the saved-config endpoint can use stored authentication. Never
    /// combine it with a user-provided draft address or return it in a DTO.
    pub(crate) async fn saved_for_check() -> Result<TgProxyTest> {
        Self::saved_for_check_on(DB_WRITE().await).await
    }

    async fn saved_for_check_on(db: &DatabaseConnection) -> Result<TgProxyTest> {
        let model = tg_proxy_config::Entity::find_by_id(PROXY_CONFIG_ID)
            .one(db)
            .await?
            .ok_or_else(|| Error::bad_request("尚未配置代理地址"))?;
        Ok(TgProxyTest {
            host: model.host,
            port: model.port,
            username: model.username,
            password: model.password,
        })
    }

    pub(crate) async fn record_check(
        checked: &TgProxyTest,
        latency_ms: i32,
        error: Option<String>,
    ) -> Result<()> {
        let _guard = CONFIG_WRITES.lock().await;
        Self::record_check_on(DB_WRITE().await, checked, latency_ms, error).await
    }

    async fn record_check_on(
        db: &DatabaseConnection,
        checked: &TgProxyTest,
        latency_ms: i32,
        error: Option<String>,
    ) -> Result<()> {
        let model = tg_proxy_config::Entity::find_by_id(PROXY_CONFIG_ID)
            .one(db)
            .await?
            .filter(|model| same_connection(model, checked))
            .ok_or_else(|| Error::conflict("检测期间代理配置已变更，已忽略本次结果，请重新检测"))?;
        let mut am: ActiveModel = model.into();
        am.last_check_at = Set(Some(Local::now().naive_local()));
        am.last_check_ok = Set(if error.is_none() { "1" } else { "0" }.into());
        am.last_latency = Set(latency_ms);
        am.last_error = Set(error);
        am.update(db).await?;
        Ok(())
    }

    /// 取出当前生效的代理 URL（未启用或未配置则返回 None）
    pub async fn active_proxy_url() -> Result<Option<String>> {
        let db = DB_WRITE().await;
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

#[cfg(all(test, feature = "sqlite"))]
mod sqlite_tests {
    use super::*;
    #[tokio::test]
    async fn only_current_saved_proxy_can_receive_check_results() {
        let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
        crate::model::tg::schema::ensure_schema_on(&db)
            .await
            .unwrap();
        let mut draft = TgProxySave {
            enable: "0".into(),
            proxy_type: "socks5".into(),
            host: "localhost".into(),
            port: 1080,
            username: "local".into(),
            password: Some("fixture".into()),
            remark: None,
        };
        TgProxyModel::save_on(&db, draft.clone()).await.unwrap();
        let saved = TgProxyModel::saved_for_check_on(&db).await.unwrap();
        assert_eq!(saved.password, "fixture");
        TgProxyModel::record_check_on(&db, &saved, 12, None)
            .await
            .unwrap();
        draft.password = None;
        draft.remark = Some("change notes".into());
        TgProxyModel::save_on(&db, draft.clone()).await.unwrap();
        let row = tg_proxy_config::Entity::find_by_id(1_i64)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.last_latency, 12);
        draft.port = 1081;
        assert!(TgProxyModel::save_on(&db, draft.clone()).await.is_err());
        draft.password = Some(String::new());
        TgProxyModel::save_on(&db, draft).await.unwrap();
        assert!(TgProxyModel::record_check_on(&db, &saved, 14, None)
            .await
            .is_err());
        let row = tg_proxy_config::Entity::find_by_id(1_i64)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert!(row.last_check_at.is_none());
        assert_eq!(row.last_latency, 0);
        assert!(row.password.is_empty());
    }
}
