use crate::model::tg::model::mtg_account::{
    TgAccountAdd, TgAccountDel, TgAccountEdit, TgAccountModel, TgAccountSearch,
};
use crate::service::prelude::*;
use validator::Validate;

/// 分页查询账号列表
pub async fn list(
    VQuery(arg): VQuery<PageParams>,
    VQuery(search): VQuery<TgAccountSearch>,
) -> impl IntoResponse {
    let rlist = TgAccountModel::list(arg, search).await;
    ApiResponse::from_result(rlist)
}

/// 新增账号
pub async fn add(VJson(arg): VJson<TgAccountAdd>) -> impl IntoResponse {
    if let Err(e) = arg.validate() {
        return ApiResponse::bad_request(format!("参数校验失败: {e}"));
    }
    // 个人账号可以在登录时再提供手机号。
    match arg.account_type.as_str() {
        "bot" => {
            if arg.bot_token.trim().is_empty() {
                return ApiResponse::bad_request("机器人账号必须填写 Bot Token");
            }
        }
        "tg" => {}
        other => {
            return ApiResponse::bad_request(format!("不支持的账号类型: {other}（应为 tg 或 bot）"))
        }
    }
    let r = TgAccountModel::add(arg).await;
    ApiResponse::from_result(r)
}

/// 编辑账号
pub async fn edit(VJson(arg): VJson<TgAccountEdit>) -> impl IntoResponse {
    if let Err(e) = arg.validate() {
        return ApiResponse::bad_request(format!("参数校验失败: {e}"));
    }
    let id = arg.id;
    let reset_client =
        arg.api_id.is_some() || arg.api_hash.is_some() || arg.status.as_deref() == Some("1");
    let r = TgAccountModel::edit(arg).await;
    if reset_client && r.is_ok() {
        super::login_pool::clear(id).await;
    }
    ApiResponse::from_result(r)
}

/// 删除账号
pub async fn delete(VQuery(arg): VQuery<TgAccountDel>) -> impl IntoResponse {
    let id = arg.id;
    let r = TgAccountModel::del(arg).await;
    if r.is_ok() {
        super::login_pool::clear(id).await;
    }
    ApiResponse::from_result(r)
}

/// 检测单个账号状态（机器人用 getMe 校验 Token）
pub async fn check(
    VQuery(arg): VQuery<crate::model::tg::args::atg_account::TgAccountDel>,
) -> impl IntoResponse {
    let r = super::bot_check::check_bot(arg.id).await;
    match r {
        Ok(res) => {
            if let Err(error) = TgAccountModel::update_status(arg.id, &res.status).await {
                return ApiResponse::<()>::from_result(Err(error));
            }
            ApiResponse::ok(serde_json::json!({
                "status": res.status,
                "message": res.message,
            }))
        }
        Err(e) => ApiResponse::bad_request(format!("{e}")),
    }
}

/// 批量刷新所有机器人账号状态
pub async fn refresh_status() -> impl IntoResponse {
    match super::bot_check::refresh_all_bot_status().await {
        Ok((ok, bad)) => ApiResponse::ok(serde_json::json!({
            "ok": ok,
            "bad": bad,
            "message": format!("检测完成：{ok} 个正常，{bad} 个异常"),
        })),
        Err(e) => ApiResponse::bad_request(format!("{e}")),
    }
}
