use crate::model::sys::model::msys_login_info::{
    LoginInfoEdit, LoginInfoMsg, LoginInfoSearch, SysLoginInfoModel,
};
use crate::service::prelude::*;

pub async fn list(
    VQuery(arg): VQuery<PageParams>,
    VQuery(search): VQuery<LoginInfoSearch>,
) -> impl IntoResponse {
    let rlist = SysLoginInfoModel::list(arg, search).await;
    ApiResponse::from_result(rlist)
}

pub async fn update_login_info(arg: LoginInfoMsg) {
    let client_info = login_info_function::get_city_by_ip(&arg.ipaddr).await;

    let logadd = LoginInfoEdit {
        info_id: arg.info_id,
        login_location: Some(client_info.location),
        ipaddr: Some(client_info.ip),
        net_work: Some(client_info.net_work),
        ..Default::default()
    };
    let _ = SysLoginInfoModel::edit(logadd).await;
}

pub mod login_info_function {
    use crate::model::sys::args::asys_login_info::*;
    use once_cell::sync::Lazy;
    use std::path::Path;
    use std::{borrow::Cow, time::Duration};
    use user_agent_parser::UserAgentParser;

    static UA_PARSER: Lazy<Option<UserAgentParser>> =
        Lazy::new(|| load_parser(Path::new("config/regexes.yaml")));

    fn load_parser(path: &Path) -> Option<UserAgentParser> {
        match UserAgentParser::from_path(path) {
            Ok(parser) => Some(parser),
            Err(error) => {
                tracing::warn!(file = %path.display(), %error, "无法加载浏览器识别规则，登录记录将使用未知设备");
                None
            }
        }
    }

    fn unknown_agent() -> UserAgentInfo {
        UserAgentInfo {
            browser: "Other".into(),
            os: "Other".into(),
            device: "Other".into(),
        }
    }

    pub async fn get_user_agent_info(user_agent: &str) -> UserAgentInfo {
        let user_agent = user_agent.to_owned();
        // Loading and compiling the rules on first use must not stall the HTTP runtime.
        tokio::task::spawn_blocking(move || parse_agent(UA_PARSER.as_ref(), &user_agent))
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "无法解析登录设备信息");
                unknown_agent()
            })
    }

    fn parse_agent(parser: Option<&UserAgentParser>, user_agent: &str) -> UserAgentInfo {
        let Some(ua_parser) = parser else {
            return unknown_agent();
        };
        let product_v = ua_parser.parse_product(user_agent);
        let os_v = ua_parser.parse_os(user_agent);
        let device_v = ua_parser.parse_device(user_agent);
        let browser = product_v.name.unwrap_or(Cow::Borrowed("")).to_string()
            + " "
            + product_v
                .major
                .unwrap_or(Cow::Borrowed(""))
                .to_string()
                .as_str();
        let os = os_v.name.unwrap_or(Cow::Borrowed("")).to_string()
            + " "
            + os_v.major.unwrap_or(Cow::Borrowed("")).to_string().as_str();
        let device = device_v.name.unwrap_or(Cow::Borrowed("")).to_string();
        UserAgentInfo {
            browser: browser.trim().to_string(),
            os: os.trim().to_string(),
            device,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn partial_or_invalid_location_metadata_keeps_login_ip() {
            for body in ["", "{}", r#"{"addr":"单段", "city":null}"#] {
                let info = city_from_response("192.0.2.1", body);
                assert_eq!(info.ip, "192.0.2.1");
                assert_eq!(info.net_work, "Unknown Network");
                assert_eq!(info.location, "Unknown City");
            }
            let info = city_from_response(
                "192.0.2.1",
                r#"{"ip":"192.0.2.2","pro":"浙江","city":"杭州","addr":"浙江杭州   电信"}"#,
            );
            assert_eq!(info.ip, "192.0.2.1");
            assert_eq!(info.location, "浙江杭州");
            assert_eq!(info.net_work, "电信");
        }

        #[tokio::test]
        async fn concurrent_logins_keep_their_own_browser_and_version() {
            let (firefox, chrome) = tokio::join!(
                get_user_agent_info("Mozilla/5.0 (X11; Linux x86_64; rv:115.0) Gecko/20100101 Firefox/115.0"),
                get_user_agent_info("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/122.0.0.0 Safari/537.36")
            );
            assert_eq!(firefox.browser, "Firefox 115");
            assert_eq!(chrome.browser, "Chrome 122");
        }

        #[test]
        fn missing_rules_only_lose_device_metadata() {
            let parser = load_parser(Path::new("config/nonexistent-ua-test.yaml"));
            let info = parse_agent(parser.as_ref(), "Firefox/115.0");
            assert_eq!(
                (
                    info.browser.as_str(),
                    info.os.as_str(),
                    info.device.as_str()
                ),
                ("Other", "Other", "Other")
            );
        }
    }

    static IP_CLIENT: Lazy<Option<reqwest::Client>> = Lazy::new(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .pool_max_idle_per_host(1)
            .build()
            .ok()
    });

    fn city_from_response(ip: &str, body: &str) -> ClientNetInfo {
        let mut info = ClientNetInfo {
            ip: ip.to_owned(),
            location: "Unknown City".into(),
            net_work: "Unknown Network".into(),
        };
        let Ok(data) = serde_json::from_str::<serde_json::Value>(body) else {
            return info;
        };
        let field = |name: &str| data.get(name).and_then(|v| v.as_str()).unwrap_or("").trim();
        let location = format!("{}{}", field("pro"), field("city"));
        if !location.is_empty() {
            info.location = location;
        }
        if let Some(network) = field("addr").split_whitespace().nth(1) {
            info.net_work = network.to_owned();
        }
        info
    }

    async fn lookup_city(ip: &str) -> Option<String> {
        let mut url =
            reqwest::Url::parse("http://whois.pconline.com.cn/ipJson.jsp?json=true").ok()?;
        url.query_pairs_mut().append_pair("ip", ip);
        let response = IP_CLIENT
            .as_ref()?
            .get(url)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let (text, truncated) = crate::common::response_text::read_prefix(response, 16 * 1024)
            .await
            .ok()?;
        (!truncated).then_some(text)
    }

    pub async fn get_city_by_ip(ip: &str) -> ClientNetInfo {
        city_from_response(ip, &lookup_city(ip).await.unwrap_or_default())
    }
}
