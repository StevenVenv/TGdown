use super::proxy_test;
use crate::model::tg::args::atg_proxy::{TgProxySave, TgProxyTest};
use crate::model::tg::model::mtg_proxy::TgProxyModel;
use crate::service::prelude::*;
use validator::Validate;

/// 获取代理配置
pub async fn get() -> impl IntoResponse {
    let r = TgProxyModel::get().await;
    ApiResponse::from_result(r)
}

/// 保存代理配置
pub async fn save(VJson(arg): VJson<TgProxySave>) -> impl IntoResponse {
    if let Err(e) = arg.validate() {
        return ApiResponse::bad_request(format!("参数校验失败: {e}"));
    }
    if arg.enable == "1" {
        if let Err(e) = crate::common::util::normalize_proxy_host(&arg.host) {
            return ApiResponse::bad_request(format!("代理地址格式错误: {e}"));
        }
    }
    let r = TgProxyModel::save(arg).await;
    if r.is_ok() {
        super::login_pool::clear_all().await;
    }
    ApiResponse::from_result(r)
}

/// 测试代理连通性（不保存配置，直接按传入参数测试）
pub async fn test(VJson(arg): VJson<TgProxyTest>) -> impl IntoResponse {
    if let Err(e) = arg.validate() {
        return ApiResponse::bad_request(format!("参数校验失败: {e}"));
    }
    match proxy_test::test_proxy(&arg).await {
        Ok(res) => ApiResponse::ok(res),
        Err(e) => ApiResponse::bad_request(format!("{e}")),
    }
}

/// 测试当前已保存的代理配置
pub async fn test_saved() -> impl IntoResponse {
    let cfg = match TgProxyModel::get().await {
        Ok(c) => c,
        Err(e) => return ApiResponse::bad_request(format!("{e}")),
    };

    if cfg.host.trim().is_empty() || cfg.port <= 0 {
        return ApiResponse::bad_request("尚未配置代理地址");
    }

    let arg = TgProxyTest {
        host: cfg.host,
        port: cfg.port,
        username: cfg.username,
        // 已保存的密码无法还原明文，此处为空
        // 如需带密码测试，请在页面上重新输入密码后使用「测试」按钮
        password: String::new(),
    };

    match proxy_test::test_proxy(&arg).await {
        Ok(res) => ApiResponse::ok(res),
        Err(e) => ApiResponse::bad_request(format!("{e}")),
    }
}
