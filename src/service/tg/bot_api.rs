use crate::common::error::{Error, Result};
use serde_json::Value;
use std::time::Duration;

/// Telegram Bot API 客户端，用于查询机器人身份与所在会话
pub struct BotApiClient {
    http: reqwest::Client,
    token: String,
}

/// 从 getUpdates 中解析出的会话
#[derive(Debug, Clone)]
pub struct ChatInfo {
    pub chat_id: i64,
    pub chat_type: String,
    pub title: String,
    pub username: String,
}

#[derive(Debug, Clone)]
pub struct BotInfo {
    pub id: i64,
    pub username: String,
    pub first_name: String,
}

impl BotApiClient {
    pub fn new(token: &str) -> Self {
        Self::with_proxy(token, None).unwrap_or_else(|_| Self {
            http: reqwest::Client::new(),
            token: token.to_string(),
        })
    }

    pub fn with_proxy(token: &str, proxy_url: Option<&str>) -> Result<Self> {
        let mut builder = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none());
        if let Some(proxy_url) = proxy_url {
            let normalized = proxy_url
                .replace("socks5h://", "socks5://")
                .replace("socks://", "socks5://");
            let proxy = reqwest::Proxy::all(normalized)
                .map_err(|error| Error::Message(format!("代理地址无效: {error}")))?;
            builder = builder.proxy(proxy);
        }
        let http = builder
            .build()
            .map_err(|error| Error::Message(format!("创建 Telegram API 客户端失败: {error}")))?;
        Ok(Self {
            http,
            token: token.to_string(),
        })
    }

    fn url(&self, method: &str) -> String {
        format!("https://api.telegram.org/bot{}/{}", self.token, method)
    }

    /// 校验 Token 并返回机器人用户名
    pub async fn get_me(&self) -> Result<String> {
        Ok(self.get_me_info().await?.username)
    }

    pub async fn get_me_info(&self) -> Result<BotInfo> {
        let v = self.call("getMe", None).await?;
        let user = &v["result"];
        let id = user["id"]
            .as_i64()
            .ok_or_else(|| Error::Message("无法获取机器人 ID".into()))?;
        Ok(BotInfo {
            id,
            username: user["username"].as_str().unwrap_or_default().to_string(),
            first_name: user["first_name"].as_str().unwrap_or_default().to_string(),
        })
    }

    /// 调用 Bot API 并检查 ok 字段
    async fn call(&self, method: &str, body: Option<Value>) -> Result<Value> {
        let mut req = self.http.post(self.url(method));
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::Message(format!("请求 {method} 失败: {}", e.without_url())))?;

        let status = resp.status();
        let text = resp.text().await.map_err(|error| {
            Error::Message(format!("读取 {method} 响应失败: {}", error.without_url()))
        })?;
        let v: Value = serde_json::from_str(&text).map_err(|error| {
            Error::Message(format!("Bot API {method} 返回了无效 JSON: {error}"))
        })?;

        if !status.is_success() {
            let desc = v
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("未知错误")
                .replace(&self.token, "[已隐藏]");
            return Err(Error::Message(format!(
                "Bot API {method} 失败 (HTTP {status}): {desc}"
            )));
        }
        if v.get("ok").and_then(Value::as_bool) != Some(true) {
            let desc = v
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("未知错误")
                .replace(&self.token, "[已隐藏]");
            return Err(Error::Message(format!("Bot API {method} 返回失败: {desc}")));
        }
        Ok(v)
    }

    /// 从 getUpdates 中提取机器人收到过消息的会话（按 chat_id 去重）
    ///
    /// 注意：Bot API 没有「列出全部会话」的接口，只能从最近的 update 中收集。
    /// 更新最多保留 24 小时；已过期或被其他程序消费的更新无法找回。
    pub async fn collect_chats(&self) -> Result<Vec<ChatInfo>> {
        let webhook = self.call("getWebhookInfo", None).await?;
        if webhook["result"]["url"]
            .as_str()
            .is_some_and(|url| !url.is_empty())
        {
            return Err(Error::Message(
                "机器人已配置 Webhook，Telegram 不允许同时使用 getUpdates；请先关闭 Webhook 再同步会话".into(),
            ));
        }

        let mut offset: Option<i64> = None;
        let mut updates = Vec::new();
        let mut reached_scan_limit = true;
        // The API returns at most 100 updates per request. Advance the offset to
        // scan past old traffic so new chats do not stay hidden behind the same page.
        for _ in 0..10 {
            let mut body = serde_json::json!({
                "limit": 100,
                "timeout": 0,
                "allowed_updates": ["message", "edited_message", "channel_post", "edited_channel_post", "my_chat_member", "chat_member", "chat_join_request"]
            });
            if let Some(offset) = offset {
                body["offset"] = serde_json::json!(offset);
            }
            let response = self.call("getUpdates", Some(body)).await?;
            let page = response["result"].as_array().cloned().unwrap_or_default();
            let page_len = page.len();
            if let Some(last_id) = page.last().and_then(|u| u["update_id"].as_i64()) {
                offset = Some(last_id.saturating_add(1));
            }
            updates.extend(page);
            if page_len < 100 {
                reached_scan_limit = false;
                break;
            }
        }
        if reached_scan_limit {
            return Err(Error::Message(
                "机器人待处理更新较多，本次最多检查 1000 条；请稍后再次同步".into(),
            ));
        }

        Ok(Self::parse_chats(&serde_json::json!({ "result": updates })))
    }

    pub async fn collect_chat_ids(&self) -> Result<Vec<i64>> {
        let webhook = self.call("getWebhookInfo", None).await?;
        if webhook["result"]["url"]
            .as_str()
            .is_some_and(|url| !url.is_empty())
        {
            return Err(Error::Message(
                "机器人已配置 Webhook，Telegram 不允许同时使用 getUpdates；请先关闭 Webhook 再同步会话".into(),
            ));
        }
        let mut offset = None;
        let mut chat_ids = std::collections::HashSet::new();
        let mut reached_scan_limit = true;
        for _ in 0..10 {
            let mut body = serde_json::json!({
                "limit": 100,
                "timeout": 0,
                "allowed_updates": ["message", "edited_message", "channel_post", "edited_channel_post", "my_chat_member", "chat_member", "chat_join_request"]
            });
            if let Some(value) = offset {
                body["offset"] = serde_json::json!(value);
            }
            let response = self.call("getUpdates", Some(body)).await?;
            let page = response["result"].as_array().cloned().unwrap_or_default();
            let len = page.len();
            if let Some(last_id) = page.last().and_then(|update| update["update_id"].as_i64()) {
                offset = Some(last_id.saturating_add(1));
            }
            for update in page {
                let chat_id = update
                    .pointer("/message/chat/id")
                    .or_else(|| update.pointer("/edited_message/chat/id"))
                    .or_else(|| update.pointer("/channel_post/chat/id"))
                    .or_else(|| update.pointer("/edited_channel_post/chat/id"))
                    .or_else(|| update.pointer("/my_chat_member/chat/id"))
                    .or_else(|| update.pointer("/chat_member/chat/id"))
                    .or_else(|| update.pointer("/chat_join_request/chat/id"))
                    .and_then(Value::as_i64);
                if let Some(chat_id) = chat_id {
                    chat_ids.insert(chat_id);
                }
            }
            if len < 100 {
                reached_scan_limit = false;
                break;
            }
        }
        if reached_scan_limit {
            return Err(Error::Message(
                "机器人待处理更新较多，本次最多检查 1000 条；请稍后再次同步".into(),
            ));
        }
        Ok(chat_ids.into_iter().collect())
    }

    fn parse_chats(v: &Value) -> Vec<ChatInfo> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();

        for upd in v["result"].as_array().into_iter().flatten() {
            let chat = upd
                .pointer("/message/chat")
                .or_else(|| upd.pointer("/edited_message/chat"))
                .or_else(|| upd.pointer("/channel_post/chat"))
                .or_else(|| upd.pointer("/edited_channel_post/chat"))
                .or_else(|| upd.pointer("/my_chat_member/chat"))
                .or_else(|| upd.pointer("/chat_member/chat"))
                .or_else(|| upd.pointer("/chat_join_request/chat"));

            let chat = match chat {
                Some(c) => c,
                None => continue,
            };
            let chat_id = chat["id"].as_i64().unwrap_or(0);
            if chat_id == 0 || !seen.insert(chat_id) {
                continue;
            }

            out.push(ChatInfo {
                chat_id,
                chat_type: chat["type"].as_str().unwrap_or("").to_string(),
                title: chat["title"]
                    .as_str()
                    .or_else(|| chat["first_name"].as_str())
                    .unwrap_or("")
                    .to_string(),
                username: chat["username"].as_str().unwrap_or("").to_string(),
            });
        }

        out
    }

    /// Resolve a known group/channel even when its join update has expired.
    pub async fn get_chat(&self, reference: &str) -> Result<ChatInfo> {
        let chat_id = chat_reference(reference)?;
        let response = self
            .call("getChat", Some(serde_json::json!({ "chat_id": chat_id })))
            .await?;
        let chat = &response["result"];
        let chat_id = chat["id"]
            .as_i64()
            .ok_or_else(|| Error::Message("Telegram 返回的会话 ID 无效".into()))?;
        let chat_type = chat["type"].as_str().unwrap_or_default();
        if !matches!(chat_type, "group" | "supergroup" | "channel") {
            return Err(Error::bad_request("只支持添加群组或频道"));
        }
        Ok(ChatInfo {
            chat_id,
            chat_type: chat_type.to_string(),
            title: chat["title"].as_str().unwrap_or_default().to_string(),
            username: chat["username"].as_str().unwrap_or_default().to_string(),
        })
    }

    /// 查询机器人在指定 chat 中的身份与管理员权限
    /// 返回：(是否管理员, 权限明细, 成员数)
    pub async fn get_chat_member(&self, chat_id: i64, bot_id: i64) -> Result<(bool, String, i32)> {
        let v = self
            .call(
                "getChatMember",
                Some(serde_json::json!({
                    "chat_id": chat_id,
                    "user_id": bot_id
                })),
            )
            .await?;

        let status = v["result"]["status"].as_str().unwrap_or("").to_string();
        if matches!(status.as_str(), "left" | "kicked")
            || (status == "restricted" && v["result"]["is_member"].as_bool() != Some(true))
        {
            return Err(Error::bad_request(
                "机器人不在该群组或频道中，请先将机器人加入",
            ));
        }
        let is_admin = matches!(status.as_str(), "creator" | "administrator");

        let rights = if is_admin {
            let r = &v["result"];
            let mut rights = Vec::new();
            for key in [
                "can_post_messages",
                "can_edit_messages",
                "can_delete_messages",
                "can_invite_users",
                "can_restrict_members",
                "can_promote_members",
                "can_change_info",
                "can_pin_messages",
                "can_manage_chat",
                "can_manage_topics",
                "can_manage_video_chats",
                "can_post_stories",
                "can_edit_stories",
                "can_delete_stories",
                "can_manage_direct_messages",
            ] {
                if r[key].as_bool() == Some(true) {
                    rights.push(key.trim_start_matches("can_").to_string());
                }
            }
            rights.join(",")
        } else {
            String::new()
        };

        let member_count = self.get_chat_member_count(chat_id).await.unwrap_or(0);

        Ok((is_admin, rights, member_count))
    }

    async fn get_chat_member_count(&self, chat_id: i64) -> Result<i32> {
        let value = self
            .call(
                "getChatMemberCount",
                Some(serde_json::json!({ "chat_id": chat_id })),
            )
            .await?;
        value["result"]
            .as_i64()
            .and_then(|count| i32::try_from(count).ok())
            .ok_or_else(|| Error::Message("Telegram 返回的成员数无效".into()))
    }

    /// 返回机器人自己的头像；Token 只用于服务端请求，绝不会交给浏览器。
    pub async fn bot_avatar(&self, bot_id: i64) -> Result<Option<String>> {
        let photos = self
            .call(
                "getUserProfilePhotos",
                Some(serde_json::json!({ "user_id": bot_id, "limit": 1 })),
            )
            .await?;
        let Some(photo) = photos["result"]["photos"]
            .as_array()
            .and_then(|v| v.first())
        else {
            return Ok(None);
        };
        let size = photo
            .as_array()
            .and_then(|sizes| {
                sizes.iter().min_by_key(|size| {
                    size["file_size"].as_u64().unwrap_or_else(|| {
                        let width = size["width"].as_u64().unwrap_or(u64::MAX / 2);
                        let height = size["height"].as_u64().unwrap_or(u64::MAX / 2);
                        width.saturating_mul(height)
                    })
                })
            })
            .ok_or_else(|| Error::Message("机器人头像文件信息无效".into()))?;
        let Some(file_id) = size["file_id"].as_str() else {
            return Err(Error::Message("机器人头像文件信息无效".into()));
        };
        self.download_file(file_id).await.map(Some)
    }

    /// Download a small group or channel avatar without exposing its file path.
    pub async fn chat_avatar(&self, chat_id: i64) -> Result<Option<String>> {
        let chat = self
            .call("getChat", Some(serde_json::json!({ "chat_id": chat_id })))
            .await?;
        let Some(file_id) = chat_photo_id(&chat["result"]["photo"]) else {
            return Ok(None);
        };
        self.download_file(file_id).await.map(Some)
    }

    /// 返回指定会话的小尺寸头像。
    async fn download_file(&self, file_id: &str) -> Result<String> {
        const MAX_AVATAR_BYTES: usize = 512 * 1024;
        let file = self
            .call("getFile", Some(serde_json::json!({ "file_id": file_id })))
            .await?;
        let path = file["result"]["file_path"]
            .as_str()
            .filter(|path| is_safe_bot_file_path(path))
            .ok_or_else(|| Error::Message("Telegram 没有返回有效的头像文件".into()))?;
        self.download_path_with_limit(path, MAX_AVATAR_BYTES).await
    }

    async fn download_path_with_limit(&self, path: &str, max_bytes: usize) -> Result<String> {
        let response = self
            .http
            .get(format!(
                "https://api.telegram.org/file/bot{}/{path}",
                self.token
            ))
            .send()
            .await
            .map_err(|e| Error::Message(format!("下载 Telegram 头像失败: {}", e.without_url())))?;
        if !response.status().is_success() {
            return Err(Error::Message(format!(
                "下载 Telegram 头像失败 (HTTP {})",
                response.status()
            )));
        }
        if response
            .content_length()
            .is_some_and(|length| length > max_bytes as u64)
        {
            return Err(Error::Message("Telegram 头像超过允许大小".into()));
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .filter(|value| value.starts_with("image/"))
            .unwrap_or("image/jpeg")
            .split(';')
            .next()
            .unwrap_or("image/jpeg")
            .to_string();
        let bytes = response
            .bytes()
            .await
            .map_err(|e| Error::Message(format!("读取 Telegram 头像失败: {}", e.without_url())))?;
        if bytes.is_empty() || bytes.len() > max_bytes {
            return Err(Error::Message("Telegram 头像内容无效".into()));
        }
        use base64::Engine as _;
        Ok(format!(
            "data:{content_type};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    }
}

fn chat_photo_id(photo: &Value) -> Option<&str> {
    ["small_file_id", "big_file_id"]
        .iter()
        .find_map(|key| photo[*key].as_str().filter(|id| !id.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::BotApiClient;

    #[test]
    fn prefer_small_chat_photos_and_allow_missing_photos() {
        use serde_json::json;
        assert_eq!(
            super::chat_photo_id(&json!({"small_file_id":"a", "big_file_id":"b"})),
            Some("a")
        );
        assert_eq!(super::chat_photo_id(&json!({"big_file_id":"b"})), Some("b"));
        assert_eq!(super::chat_photo_id(&json!(null)), None);
    }

    #[test]
    fn parses_each_chat_once_from_supported_update_shapes() {
        let updates = serde_json::json!({
            "result": [
                {"update_id": 1, "message": {"chat": {"id": -1001, "type": "supergroup", "title": "A"}}},
                {"update_id": 2, "my_chat_member": {"chat": {"id": -1001, "type": "supergroup", "title": "A"}}},
                {"update_id": 3, "chat_join_request": {"chat": {"id": -1002, "type": "channel", "title": "B", "username": "b"}}}
            ]
        });

        let chats = BotApiClient::parse_chats(&updates);
        assert_eq!(chats.len(), 2);
        assert_eq!(chats[0].chat_id, -1001);
        assert_eq!(chats[1].username, "b");
    }
    #[test]
    fn bot_api_file_paths_reject_absolute_and_parent_paths() {
        for path in ["/etc/passwd", "../secret", "photos/../../secret"] {
            assert!(!super::is_safe_bot_file_path(path));
        }
        assert!(super::is_safe_bot_file_path("photos/file_1.jpg"));
    }

    #[test]
    fn known_chat_references_accept_usernames_and_negative_ids() {
        assert_eq!(
            super::chat_reference(" @my_channel ").unwrap(),
            serde_json::json!("@my_channel")
        );
        assert_eq!(
            super::chat_reference("-1001234567890").unwrap(),
            serde_json::json!(-1001234567890i64)
        );
        for invalid in [
            "",
            "0",
            "123",
            "-",
            "https://t.me/+invite",
            "@",
            "@bad/name",
            "-999999999999999999999999",
        ] {
            assert!(
                super::chat_reference(invalid).is_err(),
                "accepted {invalid}"
            );
        }
    }
}

fn chat_reference(reference: &str) -> Result<Value> {
    let reference = reference.trim();
    if let Ok(id) = reference.parse::<i64>() {
        if id < 0 {
            return Ok(serde_json::json!(id));
        }
    } else if let Some(username) = reference.strip_prefix('@') {
        if !username.is_empty()
            && username.len() <= 32
            && username
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Ok(serde_json::json!(reference));
        }
    }
    Err(Error::bad_request(
        "请输入群组或频道的 @用户名，或以负号开头的 Chat ID；邀请链接不支持",
    ))
}

fn is_safe_bot_file_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains("..")
        && !path.contains('\\')
        && !path.contains('?')
        && !path.contains('#')
        && path
            .split('/')
            .all(|segment| !segment.is_empty() && segment != ".")
}
