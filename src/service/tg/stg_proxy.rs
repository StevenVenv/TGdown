use super::proxy_test;
use crate::model::tg::args::atg_proxy::{TgProxySave, TgProxyTest};
use crate::model::tg::model::mtg_proxy::TgProxyModel;
use crate::service::prelude::*;
use validator::Validate;

/// No proxy configuration or account credentials are needed for direct probes.
pub async fn test_direct() -> impl IntoResponse {
    ApiResponse::ok(proxy_test::test_direct().await)
}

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
    if !matches!(arg.enable.as_str(), "0" | "1") || arg.proxy_type != "socks5" {
        return ApiResponse::bad_request("代理状态或类型无效");
    }
    if let Err(e) = crate::common::util::normalize_proxy_host(&arg.host) {
        return ApiResponse::bad_request(format!("代理地址格式错误: {e}"));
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
    let result = async {
        let saved = TgProxyModel::saved_for_check().await?;
        let started = std::time::Instant::now();
        let result = proxy_test::test_proxy(&saved).await;
        let (latency, error) = match &result {
            Ok(check) => (check.latency_ms, None),
            Err(error) => (
                started.elapsed().as_millis() as i32,
                Some(format!("{error}")),
            ),
        };
        TgProxyModel::record_check(&saved, latency, error).await?;
        result.map_err(|error| crate::common::error::Error::bad_request(format!("{error}")))
    }
    .await;
    ApiResponse::from_result(result)
}
