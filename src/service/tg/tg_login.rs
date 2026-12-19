use crate::common::error::{Error, Result};

use super::login_pool::{LoginSession, Phase};
use base64::Engine;
use grammers_client::{client::PasswordToken, Client, SignInError};
use grammers_session::Session as _;

/// 默认使用 Telegram Desktop 的公开应用凭据
pub const DEFAULT_APP_ID: i32 = 2040;
pub const DEFAULT_APP_HASH: &str = "b18441a1ff607e10a989891a5462e627";

/// 另一组公开应用凭据（iyear 的 application）
pub const APP_BUILTIN_ID: i32 = 15055931;
pub const APP_BUILTIN_HASH: &str = "021d433426cbb920eeb95164498fe3d3";

impl LoginSession {
    pub async fn phone(
        &mut self,
        phone: Option<&str>,
        code: Option<&str>,
        hash: &str,
    ) -> Result<()> {
        let Some(code) = code else {
            let phone = phone.unwrap_or_default().trim();
            if phone.is_empty() {
                return Err(Error::Message("请输入手机号".into()));
            }
            let token = match tokio::time::timeout(
                std::time::Duration::from_secs(20),
                self.client.request_login_code(phone, hash),
            )
            .await
            {
                Ok(result) => result.map_err(|e| map_phone_error(&e.to_string()))?,
                Err(_) => {
                    self.reset_pending_auth();
                    return Err(Error::Message(
                        "申请验证码超时，请检查代理连接后重新开始登录".into(),
                    ));
                }
            };
            self.set_phase(Phase::Code(token));
            return Ok(());
        };
        let Phase::Code(token) = &self.phase else {
            return Err(Error::Message("请重新获取验证码".into()));
        };
        if code.trim().is_empty() {
            return Err(Error::Message("验证码不能为空".into()));
        }
        match tokio::time::timeout(
            std::time::Duration::from_secs(20),
            self.client.sign_in(token, code.trim()),
        )
        .await
        {
            Err(_) => {
                self.reset_pending_auth();
                return Err(Error::Message(
                    "验证码校验超时，请检查代理连接后再试；若验证码已过期，请重新获取".into(),
                ));
            }
            Ok(result) => match result {
                Ok(user) => self.set_phase(Phase::Authorized {
                    user_id: user.id().bare_id_unchecked(),
                    username: user.username().unwrap_or_default().into(),
                }),
                Err(SignInError::PasswordRequired(token)) => self.set_phase(Phase::Password(token)),
                Err(SignInError::InvalidCode) => {
                    self.reset_pending_auth();
                    return Err(Error::Message(
                        "验证码错误或已过期，请重新获取验证码".into(),
                    ));
                }
                Err(e) => {
                    let message = map_phone_error(&e.to_string());
                    self.reset_pending_auth();
                    return Err(message);
                }
            },
        }
        Ok(())
    }
    pub async fn password(&mut self, password: &str) -> Result<()> {
        if password.is_empty() {
            return Err(Error::Message("请输入两步验证密码".into()));
        }
        if !matches!(self.phase, Phase::Password(_)) {
            return Err(Error::Message("两步验证已失效，请重新登录".into()));
        }
        let Phase::Password(token) = std::mem::replace(&mut self.phase, Phase::Idle) else {
            unreachable!()
        };
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            self.client.check_password(token, password),
        )
        .await;
        match result {
            Err(_) => {
                if let Some((user_id, username)) = authorized_user(&self.client).await {
                    self.set_phase(Phase::Authorized { user_id, username });
                    return Ok(());
                }
                if let Ok(token) = password_token(&self.client).await {
                    self.set_phase(Phase::Password(token));
                    return Err(Error::Message(
                        "两步验证请求超时，登录状态已保留，请重试".into(),
                    ));
                }
                self.reset_pending_auth();
                return Err(Error::Message("两步验证请求超时，请重新获取验证码".into()));
            }
            Ok(Ok(user)) => self.set_phase(Phase::Authorized {
                user_id: user.id().bare_id_unchecked(),
                username: user.username().unwrap_or_default().into(),
            }),
            Ok(Err(SignInError::InvalidPassword(retry))) => {
                self.set_phase(Phase::Password(retry));
                return Err(Error::Message("两步验证密码错误，请重新输入".into()));
            }
            Ok(Err(error)) if is_transient_login_error(&error.to_string()) => {
                if let Some((user_id, username)) = authorized_user(&self.client).await {
                    self.set_phase(Phase::Authorized { user_id, username });
                    return Ok(());
                }
                if let Ok(token) = password_token(&self.client).await {
                    self.set_phase(Phase::Password(token));
                    return Err(Error::Message(format!(
                        "两步验证请求暂时失败，登录状态已保留，请重试: {error}"
                    )));
                }
                self.reset_pending_auth();
                return Err(Error::Message(format!(
                    "两步验证请求失败且无法恢复登录状态，请重新获取验证码: {error}"
                )));
            }
            Ok(Err(e)) => {
                self.reset_pending_auth();
                return Err(Error::Message(format!("两步验证失败，请重新登录: {e}")));
            }
        }
        Ok(())
    }
    pub async fn qr(&mut self, presented: Option<&str>, api_id: i32, hash: &str) -> Result<()> {
        if let Some(token) = presented {
            match &self.phase {
                Phase::Password(_) => return Ok(()),
                Phase::Qr { token: current, .. } if current == token => (),
                _ => return Err(Error::Message("二维码已失效，请重新生成".into())),
            }
        }
        let changed = self.qr_changed();
        if let Phase::Qr { expires, .. } = &self.phase {
            if !changed && remaining_seconds(*expires) > 0 {
                return Ok(());
            }
        }
        use grammers_tl_types::{
            enums::auth::LoginToken,
            functions::auth::{ExportLoginToken, ImportLoginToken},
        };
        let mut result = None;
        for attempt in 0..2 {
            let response = tokio::time::timeout(
                std::time::Duration::from_secs(20),
                self.client.invoke(&ExportLoginToken {
                    api_id,
                    api_hash: hash.into(),
                    except_ids: vec![],
                }),
            )
            .await
            .map_err(|_| {
                self.reset_pending_auth();
                Error::Message("获取登录二维码超时，请检查代理后重试".into())
            })?;
            if !matches!(&response, Err(error) if error.is("AUTH_RESTART")) {
                result = Some(response);
                break;
            }
            // Telegram asks the client to restart the authorization exchange.
            // Drain any stale update and immediately retry once with a fresh
            // export request instead of returning a dead QR to the browser.
            self.reset_pending_auth();
            if attempt == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            }
        }
        let mut result = result.ok_or_else(|| {
            self.reset_pending_auth();
            Error::Message("Telegram 要求重启登录流程，请重新生成二维码".into())
        })?;
        if let Ok(LoginToken::MigrateTo(m)) = &result {
            let dc_id = m.dc_id;
            let token = m.token.clone();
            self.session
                .set_home_dc_id(dc_id)
                .await
                .map_err(|e| Error::Message(format!("切换数据中心失败: {e}")))?;
            result = tokio::time::timeout(
                std::time::Duration::from_secs(20),
                self.client.invoke_in_dc(dc_id, &ImportLoginToken { token }),
            )
            .await
            .map_err(|_| {
                self.reset_pending_auth();
                Error::Message("切换数据中心后获取登录二维码超时，请检查代理后重试".into())
            })?;
        }
        let phase = match result {
            Ok(LoginToken::Token(t)) => Phase::Qr {
                token: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(t.token),
                expires: t.expires,
            },
            Ok(LoginToken::Success(_)) => {
                let me = self
                    .client
                    .get_me()
                    .await
                    .map_err(|e| Error::Message(format!("获取当前用户失败: {e}")))?;
                Phase::Authorized {
                    user_id: me.id().bare_id_unchecked(),
                    username: me.username().unwrap_or_default().into(),
                }
            }
            Ok(LoginToken::MigrateTo(_)) => {
                return Err(Error::Message("数据中心再次变更，请重新扫码".into()))
            }
            Err(e) if e.is("SESSION_PASSWORD_NEEDED") => {
                let password = tokio::time::timeout(
                    std::time::Duration::from_secs(20),
                    self.client
                        .invoke(&grammers_tl_types::functions::account::GetPassword {}),
                )
                .await
                .map_err(|_| Error::Message("获取两步验证信息超时，请重新扫码".into()))?
                .map_err(|e| Error::Message(format!("获取两步验证信息失败: {e}")))?;
                let grammers_tl_types::enums::account::Password::Password(pw) = password;
                Phase::Password(PasswordToken::new(pw))
            }
            Err(e) => {
                let message = map_qr_error(&e.to_string());
                if e.is("AUTH_TOKEN_EXPIRED")
                    || e.is("AUTH_TOKEN_INVALID")
                    || e.is("AUTH_TOKEN_ALREADY_ACCEPTED")
                {
                    self.reset_pending_auth();
                }
                return Err(message);
            }
        };
        self.set_phase(phase);
        Ok(())
    }
}

async fn password_token(client: &Client) -> Result<PasswordToken> {
    let response = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        client.invoke(&grammers_tl_types::functions::account::GetPassword {}),
    )
    .await
    .map_err(|_| Error::Message("恢复两步验证状态超时".into()))?
    .map_err(|error| Error::Message(format!("恢复两步验证状态失败: {error}")))?;
    let grammers_tl_types::enums::account::Password::Password(password) = response;
    Ok(PasswordToken::new(password))
}

async fn authorized_user(client: &Client) -> Option<(i64, String)> {
    if !client.is_authorized().await.ok()? {
        return None;
    }
    let user = client.get_me().await.ok()?;
    Some((
        user.id().bare_id_unchecked(),
        user.username().unwrap_or_default().into(),
    ))
}

fn is_transient_login_error(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    [
        "timeout",
        "timed out",
        "connection",
        "proxy",
        "dns",
        "transport",
        "network",
        "server error",
        "io failed",
        "read 0 bytes",
        "closed",
        "disconnected",
        "eof",
    ]
    .iter()
    .any(|pattern| message.contains(pattern))
}
/// 把 Telegram 的 QR 登录错误码转成中文可读提示
///
/// 官方定义的错误码见 core.telegram.org/api/qr-login：
/// AUTH_TOKEN_INVALID / AUTH_TOKEN_EXPIRED / AUTH_TOKEN_ALREADY_ACCEPTED
fn map_qr_error(msg: &str) -> Error {
    let m = msg.to_uppercase();
    if m.contains("AUTH_TOKEN_EXPIRED") {
        Error::Message("二维码已过期，请重新生成后再扫描".into())
    } else if m.contains("AUTH_TOKEN_INVALID") {
        Error::Message("二维码无效，请重新生成".into())
    } else if m.contains("AUTH_TOKEN_ALREADY_ACCEPTED") {
        Error::Message("该二维码已被使用，请重新生成".into())
    } else if m.contains("SESSION_PASSWORD_NEEDED") {
        Error::Message("该账号已开启两步验证，请输入云密码".into())
    } else if m.contains("FLOOD_WAIT") {
        Error::Message("操作过于频繁，请稍后再试".into())
    } else {
        Error::Message(format!("二维码登录失败: {msg}"))
    }
}

/// 把手机号登录的错误码转成中文提示
///
/// 官方错误码见 core.telegram.org/api/auth：
/// PHONE_NUMBER_INVALID / PHONE_CODE_INVALID / PHONE_CODE_EXPIRED /
/// SESSION_PASSWORD_NEEDED / FLOOD_WAIT 等
fn map_phone_error(msg: &str) -> Error {
    let m = msg.to_uppercase();
    if m.contains("PHONE_NUMBER_INVALID") {
        Error::Message("手机号格式无效，请使用国际格式，如 +8613800138000".into())
    } else if m.contains("PHONE_CODE_INVALID") {
        Error::Message("验证码错误，请检查后重新输入".into())
    } else if m.contains("PHONE_CODE_EXPIRED") {
        Error::Message("验证码已过期，请重新获取".into())
    } else if m.contains("SESSION_PASSWORD_NEEDED") {
        Error::Message("该账号已开启两步验证，请输入密码".into())
    } else if m.contains("FLOOD_WAIT") {
        Error::Message("操作过于频繁，请稍后再试".into())
    } else if m.contains("PHONE_NUMBER_BANNED") {
        Error::Message("该手机号已被 Telegram 封禁".into())
    } else if m.contains("PHONE_NUMBER_UNOCCUPIED") {
        Error::Message("该手机号尚未注册 Telegram 账号".into())
    } else {
        Error::Message(format!("登录失败: {msg}"))
    }
}

/// 把 expires（Unix 秒级时间戳）换算为剩余秒数，最小为 0
///
/// 官方 schema：auth.loginToken#629f1980 expires:int token:bytes
/// 其中 expires 是绝对时间戳，不是剩余时长。
pub fn remaining_seconds(expires: i32) -> i32 {
    let now = chrono::Utc::now().timestamp() as i32;
    expires.saturating_sub(now).max(0)
}
