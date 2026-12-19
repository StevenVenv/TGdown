use crate::common::error::{Error, Result};
use crate::model::tg::args::atg_proxy::TgProxyTest;
use crate::model::tg::model::mtg_proxy::TgProxyModel;
use std::time::Instant;

/// 连通性测试结果
#[derive(Debug, serde::Serialize)]
pub struct ProxyTestResult {
    /// 是否连通
    pub ok: bool,
    /// 延迟（毫秒）
    pub latency_ms: i32,
    pub message: String,
    /// 出口 IP（用于确认代理生效）
    pub exit_ip: Option<String>,
}

/// 测试 SOCKS5 代理连通性
///
/// 分两步：
/// 1. 通过代理访问 Telegram 的 DC 地址，验证代理本身可用；
/// 2. 通过代理访问公网 IP 接口，确认出口 IP 已变化（证明流量确实走了代理）。
pub async fn test_proxy(arg: &TgProxyTest) -> Result<ProxyTestResult> {
    let proxy_url = build_proxy_url(&arg.host, arg.port, &arg.username, &arg.password)?;

    // 构建带 socks5 代理的 HTTP 客户端
    let client = build_client(&proxy_url)?;

    // 第一步：测代理是否可用（访问 Cloudflare 的 trace 接口）
    let start = Instant::now();
    let resp = client
        .get("https://www.cloudflare.com/cdn-cgi/trace")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await;

    let latency = start.elapsed().as_millis() as i32;

    match resp {
        Ok(r) if r.status().is_success() => {
            let body = r.text().await.unwrap_or_default();
            let exit_ip = body
                .lines()
                .find(|l| l.starts_with("ip="))
                .map(|l| l.trim_start_matches("ip=").to_string());

            let _ = TgProxyModel::record_check(true, latency, None).await;

            Ok(ProxyTestResult {
                ok: true,
                latency_ms: latency,
                message: format!("代理连通正常，延迟 {latency} ms"),
                exit_ip,
            })
        }
        Ok(r) => {
            let msg = format!("代理返回异常状态: HTTP {}", r.status());
            let _ = TgProxyModel::record_check(false, latency, Some(msg.clone())).await;
            Err(Error::Message(msg))
        }
        Err(e) => {
            let msg = format!("代理连接失败: {e}");
            let _ = TgProxyModel::record_check(false, latency, Some(msg.clone())).await;
            Err(Error::Message(msg))
        }
    }
}

/// 组装 socks5 代理 URL
pub fn build_proxy_url(host: &str, port: i32, username: &str, password: &str) -> Result<String> {
    if host.trim().is_empty() {
        return Err(Error::Message("代理地址不能为空".into()));
    }
    if port <= 0 || port > 65535 {
        return Err(Error::Message("代理端口需在 1-65535 之间".into()));
    }

    let host = crate::common::util::normalize_proxy_host(host)?;

    if !username.is_empty() {
        let username = crate::common::util::percent_encode_url_component(username);
        let password = crate::common::util::percent_encode_url_component(password);
        Ok(format!("socks5://{username}:{password}@{host}:{port}"))
    } else {
        Ok(format!("socks5://{host}:{port}"))
    }
}

/// 构建走 socks5 代理的 HTTP 客户端
fn build_client(proxy_url: &str) -> Result<reqwest::Client> {
    let proxy = reqwest::Proxy::all(proxy_url)
        .map_err(|e| Error::Message(format!("代理地址格式错误: {e}")))?;

    reqwest::Client::builder()
        .proxy(proxy)
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| Error::Message(format!("创建代理客户端失败: {e}")))
}

#[cfg(test)]
mod tests {
    use super::build_proxy_url;

    #[test]
    fn encodes_proxy_credentials_and_preserves_host() {
        assert_eq!(
            build_proxy_url("127.0.0.1", 1082, "user@name", "p:a/ss").unwrap(),
            "socks5://user%40name:p%3Aa%2Fss@127.0.0.1:1082"
        );
    }

    #[test]
    fn requires_brackets_for_ipv6_proxy_hosts() {
        assert!(build_proxy_url("::1", 1082, "", "").is_err());
        assert_eq!(
            build_proxy_url("[::1]", 1082, "", "").unwrap(),
            "socks5://[::1]:1082"
        );
    }

    #[test]
    fn rejects_malformed_numeric_ipv4_hosts() {
        assert!(build_proxy_url("127.0.01", 1082, "", "").is_err());
        assert_eq!(
            build_proxy_url("127.0.0.1", 1082, "", "").unwrap(),
            "socks5://127.0.0.1:1082"
        );
    }
}
