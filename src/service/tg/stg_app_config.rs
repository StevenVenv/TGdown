use crate::model::tg::args::atg_app_config::TgAppConfigSave;
use crate::model::tg::model::mtg_app_config::TgAppConfigModel;
use crate::service::prelude::*;
use validator::Validate;

/// 获取应用配置
pub async fn get() -> impl IntoResponse {
    let r = TgAppConfigModel::get().await;
    ApiResponse::from_result(r)
}

/// 保存应用配置
pub async fn save(VJson(arg): VJson<TgAppConfigSave>) -> impl IntoResponse {
    if let Err(e) = arg.validate() {
        return ApiResponse::bad_request(format!("参数校验失败: {e}"));
    }
    let r = TgAppConfigModel::save(arg).await;
    if r.is_ok() {
        super::login_pool::clear_all().await;
    }
    ApiResponse::from_result(r)
}
