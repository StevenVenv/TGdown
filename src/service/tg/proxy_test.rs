use crate::common::error::{Error, Result};
use crate::model::tg::args::atg_proxy::TgProxyTest;
use std::{
    future::Future,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

#[derive(Clone, Debug, serde::Serialize)]
pub struct DirectResult {
    account: DirectCheck,
    bot: DirectCheck,
}

#[derive(Clone, Debug, serde::Serialize)]
struct DirectCheck {
    ok: bool,
    latency_ms: u64,
    message: &'static str,
}

async fn measure(probe: impl Future<Output = bool>) -> DirectCheck {
    let start = Instant::now();
    let (ok, message) = match tokio::time::timeout(Duration::from_secs(5), probe).await {
        Ok(true) => (true, "可直连"),
        Ok(false) => (false, "直连失败"),
        Err(_) => (false, "连接超时"),
    };
    DirectCheck {
        ok,
        message,
        latency_ms: start.elapsed().as_millis() as u64,
    }
}

/// Ask the same default DC as a fresh login for its initial MTProto response.
/// Stop before authorization. A TCP connection alone does not prove MTProto is reachable.
async fn account_direct() -> bool {
    use grammers_mtproto::{mtp, transport};
    use grammers_mtsender::{Sender, ServerAddr};
    let defaults = grammers_session::SessionData::default();
    let Some(dc) = defaults.dc_options.get(&defaults.home_dc) else {
        return false;
    };
    let addr = ServerAddr::Tcp {
        address: dc.ipv4.into(),
    };
    let Ok(mut sender) = Sender::connect(transport::Full::new(), mtp::Plain::new(), addr).await
    else {
        return false;
    };
    let Ok((request, _)) = grammers_mtproto::authentication::step1() else {
        return false;
    };
    matches!(sender.invoke(&request).await, Ok(grammers_tl_types::enums::ResPq::Pq(response)) if response.nonce == request.nonce)
}

async fn bot_direct() -> bool {
    // The public Bot API root normally redirects to the documentation.
    let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return false;
    };
    client
        .get("https://api.telegram.org/")
        .send()
        .await
        .is_ok_and(|response| response.status().is_success() || response.status().is_redirection())
}

type DirectCache = Mutex<Option<(Instant, DirectResult)>>;

/// Concurrent tabs share one probe. A later manual check always gets a fresh result.
async fn check_direct_once(
    cache: &DirectCache,
    account: impl Future<Output = bool>,
    bot: impl Future<Output = bool>,
) -> DirectResult {
    let requested = Instant::now();
    let mut last = cache.lock().await;
    if let Some((completed, result)) = last.as_ref() {
        if *completed >= requested {
            return result.clone();
        }
    }
    let (account, bot) = tokio::join!(measure(account), measure(bot));
    let result = DirectResult { account, bot };
    *last = Some((Instant::now(), result.clone()));
    result
}

pub async fn test_direct() -> DirectResult {
    static LAST: DirectCache = Mutex::const_new(None);
    check_direct_once(&LAST, account_direct(), bot_direct()).await
}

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

/// 测试通过 SOCKS5 访问 Cloudflare Trace 的 HTTPS 连通性。这里不写入已保存配置。
pub async fn test_proxy(arg: &TgProxyTest) -> Result<ProxyTestResult> {
    let proxy_url = build_proxy_url(&arg.host, arg.port, &arg.username, &arg.password)?;

    // 构建带 socks5 代理的 HTTP 客户端
    let client = build_client(&proxy_url)?;

    // 此项检测不代表 Telegram 服务可用。
    let start = Instant::now();
    let resp = client
        .get("https://www.cloudflare.com/cdn-cgi/trace")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await;

    let latency = start.elapsed().as_millis() as i32;

    match resp {
        Ok(r) if r.status().is_success() => {
            let body = r
                .text()
                .await
                .map_err(|_| Error::Message("代理检测响应读取失败".into()))?;
            let exit_ip = body
                .lines()
                .find(|l| l.starts_with("ip="))
                .map(|l| l.trim_start_matches("ip=").to_string());

            Ok(ProxyTestResult {
                ok: true,
                latency_ms: latency,
                message: format!("代理连通正常，延迟 {latency} ms"),
                exit_ip,
            })
        }
        Ok(r) => {
            let msg = format!("代理返回异常状态: HTTP {}", r.status());
            Err(Error::Message(msg))
        }
        Err(e) => {
            let msg = format!("代理连接失败: {}", e.without_url());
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
    use super::{build_proxy_url, check_direct_once, measure, DirectCache};

    #[tokio::test]
    async fn direct_checks_share_inflight_work_but_a_retry_uses_new_results() {
        let cache = DirectCache::new(None);
        let account = async {
            tokio::task::yield_now().await;
            true
        };
        let (first, other_tab) = tokio::join!(biased;
            check_direct_once(&cache, account, async { false }),
            check_direct_once(&cache, async { panic!("duplicate account check") }, async { panic!("duplicate bot check") })
        );
        assert!(first.account.ok && !first.bot.ok);
        assert_eq!(other_tab.account.message, "可直连");
        assert_eq!(other_tab.bot.message, "直连失败");
        let retry = check_direct_once(&cache, async { false }, async { true }).await;
        assert!(!retry.account.ok && retry.bot.ok);
    }

    #[tokio::test]
    async fn direct_check_reports_timeout_for_a_stalled_peer() {
        let result = measure(std::future::pending()).await;
        assert!(!result.ok);
        assert_eq!(result.message, "连接超时");
    }

    /// Optional server diagnostic. No account, token or proxy settings are used.
    #[tokio::test]
    #[ignore = "requires direct access to Telegram"]
    async fn probe_telegram_direct() {
        let result = super::test_direct().await;
        println!("direct={}", serde_json::to_string(&result).unwrap());
    }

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
