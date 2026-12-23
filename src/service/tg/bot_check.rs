use super::bot_api::BotApiClient;
use crate::common::error::{Error, Result};
use crate::model::tg::model::mtg_account::TgAccountModel;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

/// 账号状态检测结果
#[derive(Debug, Clone)]
pub struct CheckResult {
    /// 0=正常 1=停用 2=未配置
    pub status: String,
    /// 检测说明，用于前端展示
    pub message: String,
}

/// 检测机器人账号：调用 getMe 校验 Token 是否有效
pub async fn check_bot(bot_id: i64) -> Result<CheckResult> {
    let token = TgAccountModel::get_bot_token(bot_id).await?;

    let proxy = crate::model::tg::model::mtg_proxy::TgProxyModel::active_proxy_url().await?;
    let client = BotApiClient::with_proxy(&token, proxy.as_deref())?;
    match client.get_me().await {
        Ok(username) => Ok(CheckResult {
            status: "0".to_string(),
            message: format!("@{username} 连接正常"),
        }),
        Err(e) => {
            let msg = format!("{e}");
            // Token 无效或被撤销
            let status = if msg.contains("401") || msg.contains("Unauthorized") {
                "1"
            } else {
                "2"
            };
            Ok(CheckResult {
                status: status.to_string(),
                message: if status == "1" {
                    format!("Token 无效：{msg}")
                } else {
                    format!("暂时无法确认连接：{msg}")
                },
            })
        }
    }
}

/// 批量检测所有机器人账号并落库
pub async fn refresh_all_bot_status() -> Result<(usize, usize)> {
    let db = crate::model::prelude::DB().await;
    let bots = crate::model::tg::entity::tg_account::Entity::find()
        .filter(crate::model::tg::entity::tg_account::Column::AccountType.eq("bot"))
        .all(db)
        .await?;

    let mut ok = 0usize;
    let mut bad = 0usize;
    let mut failed_writes = 0;
    for bot in &bots {
        let status = match check_bot(bot.id).await {
            Ok(check) => check.status,
            Err(_) => "2".into(),
        };
        if TgAccountModel::update_status(bot.id, &status)
            .await
            .is_err()
        {
            failed_writes += 1;
        } else if status == "0" {
            ok += 1;
        } else {
            bad += 1;
        }
    }
    if failed_writes > 0 {
        return Err(Error::Message(format!(
            "检测完成，{ok} 个正常，{bad} 个异常，{failed_writes} 个状态写入失败"
        )));
    }
    Ok((ok, bad))
}

/// 校验机器人账号是否可用（供同步前调用）
pub async fn ensure_bot_available(bot_id: i64) -> Result<String> {
    let token = TgAccountModel::get_bot_token(bot_id).await?;
    let proxy = crate::model::tg::model::mtg_proxy::TgProxyModel::active_proxy_url().await?;
    let client = BotApiClient::with_proxy(&token, proxy.as_deref())?;
    let username = client
        .get_me()
        .await
        .map_err(|e| Error::Message(format!("机器人不可用，请检查 Bot Token 是否有效：{e}")))?;
    Ok(username)
}
