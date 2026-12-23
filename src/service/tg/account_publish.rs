//! Upload media through an already-authorized Telegram user account.
//!
//! These primitives intentionally operate through the account's MTProto session;
//! the task orchestrator remains responsible for batching, retries and persistence.

use crate::common::error::{Error, Result};
use crate::model::tg::model::mtg_account::TgAccountModel;
use crate::service::tg::login_pool;
use crate::service::tg::transfer::{
    acquire, current_scope, ProgressReader, TransferDirection, TransferScope,
};
use grammers_client::media::{InputMedia, InputVideo, Uploaded};
use grammers_client::message::InputMessage;
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use serde_json::Value;
use std::ops::Range;
use std::path::Path;
use std::time::Duration;
use tokio::fs::File;
use tokio::process::Command;

const ALBUM_LIMIT: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AlbumClass {
    Visual,
    Document,
}

pub(super) fn album_class(media_type: &str, send_mode: &str) -> AlbumClass {
    if matches!(
        (media_type, send_mode),
        ("image", "photo") | ("video", "video")
    ) {
        AlbumClass::Visual
    } else {
        AlbumClass::Document
    }
}

/// Preserve source order while separating incompatible Telegram album types.
pub(super) fn compatible_album_ranges<T>(
    items: &[T],
    class: impl Fn(&T) -> AlbumClass,
) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < items.len() {
        let current_class = class(&items[start]);
        let mut end = start + 1;
        while end < items.len() && end - start < ALBUM_LIMIT && class(&items[end]) == current_class
        {
            end += 1;
        }
        ranges.push(start..end);
        start = end;
    }
    ranges
}

#[derive(Debug, Clone)]
pub struct AccountUploadItem {
    pub path: String,
    pub file_name: String,
    /// image, video, or file
    pub media_type: String,
    pub caption: String,
    /// photo, video, or document
    pub send_mode: String,
}

fn effective_send_mode<'a>(item: &'a AccountUploadItem, default_mode: &'a str) -> &'a str {
    if item.send_mode.trim().is_empty() {
        default_mode
    } else {
        item.send_mode.as_str()
    }
}

fn account_error(error: impl std::fmt::Display) -> Error {
    Error::Message(format!("Telegram 账号上传失败: {error}"))
}

fn target_peer_id(chat_id: &str, chat_type: &str) -> Result<PeerId> {
    let id = chat_id
        .trim()
        .parse::<i64>()
        .map_err(|_| Error::bad_request("发布目标群组编号无效"))?;
    let peer_id = PeerId::from_bot_api_dialog_id(id)
        .ok_or_else(|| Error::bad_request("发布目标群组编号无效"))?;
    let expected_kind = match chat_type {
        "group" => PeerKind::Chat,
        "supergroup" | "channel" => PeerKind::Channel,
        _ => return Err(Error::bad_request("发布目标会话类型无效")),
    };
    if peer_id.kind() != expected_kind {
        return Err(Error::bad_request("发布目标群组编号与会话类型不匹配"));
    }
    Ok(peer_id)
}

async fn authorized_client(account_id: i64) -> Result<grammers_client::Client> {
    let cfg = TgAccountModel::get_login_config(account_id).await?;
    let entry = login_pool::get_or_create(account_id, cfg.api_id, &cfg.session_path).await?;
    let mut session = entry.lock().await;
    session.expire_pending();
    if !session
        .client
        .is_authorized()
        .await
        .map_err(account_error)?
    {
        return Err(Error::Message(
            "上传账号尚未登录，请先完成 TG 账号登录".into(),
        ));
    }
    let client = session.client.clone();
    session.touch();
    Ok(client)
}

async fn resolve_target(
    client: &grammers_client::Client,
    chat_id: &str,
    chat_type: &str,
) -> Result<PeerRef> {
    let peer_id = target_peer_id(chat_id, chat_type)?;
    let peer = client
        .resolve_peer(peer_id.to_ambient_ref())
        .await
        .map_err(|error| {
            Error::Message(format!(
                "无法解析发布目标群组；请确认上传账号已加入并有发言权限: {error}"
            ))
        })?;
    if peer.id() != peer_id {
        return Err(Error::Message("解析到的发布目标群组不匹配".into()));
    }
    peer.to_ref()
        .await
        .map_err(account_error)?
        .ok_or_else(|| Error::Message("无法取得发布目标群组 access hash".into()))
}

fn input_media(media: InputMedia, caption: &str, reply_to: Option<i32>) -> InputMedia {
    media.caption(caption.to_string()).reply_to(reply_to)
}

async fn upload_item_file(
    client: &grammers_client::Client,
    item: &AccountUploadItem,
) -> Result<(Uploaded, Option<TransferScope>)> {
    let path = Path::new(&item.path);
    let file = File::open(path).await.map_err(account_error)?;
    let size = file.metadata().await.map_err(account_error)?.len() as usize;
    let scope = current_scope(TransferDirection::Upload, Some(size as u64));
    if let Some(scope) = &scope {
        scope.start();
    }
    let mut file = ProgressReader::new(file, scope.as_ref().map(TransferScope::handle));
    // `upload_file` uses the processed path's basename. The template's rendered
    // name is the user-facing Telegram filename, so pass it explicitly.
    let uploaded = client
        .upload_stream(&mut file, size, item.file_name.clone())
        .await
        .map_err(account_error)?;
    // The caller owns the scope until Telegram confirms the message or album.
    Ok((uploaded, scope))
}

fn video_mime_type(file_name: &str) -> &'static str {
    match Path::new(file_name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "webm" => "video/webm",
        "mov" | "qt" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "m4v" => "video/x-m4v",
        _ => "video/mp4",
    }
}

async fn probe_video_metadata(path: &Path) -> Result<(Duration, i32, i32)> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .await
        .map_err(|error| account_error(format!("无法读取视频元数据: {error}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(account_error(format!(
            "读取视频元数据失败: {}",
            if detail.is_empty() {
                "ffprobe 返回失败"
            } else {
                detail.as_str()
            }
        )));
    }
    let value: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| account_error(format!("解析视频元数据失败: {error}")))?;
    let stream = value
        .get("streams")
        .and_then(Value::as_array)
        .and_then(|streams| streams.first())
        .ok_or_else(|| account_error("视频缺少视频流元数据"))?;
    let width = stream
        .get("width")
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| account_error("视频宽度无效"))?;
    let height = stream
        .get("height")
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| account_error("视频高度无效"))?;
    let duration_seconds = value
        .get("format")
        .and_then(|format| format.get("duration"))
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .ok_or_else(|| account_error("视频时长无效"))?;
    Ok((Duration::from_secs_f64(duration_seconds), width, height))
}

async fn upload_input_media(
    client: &grammers_client::Client,
    item: &AccountUploadItem,
    caption: &str,
    reply_to: Option<i32>,
    send_mode: &str,
) -> Result<(InputMedia, Option<TransferScope>)> {
    let send_mode = effective_send_mode(item, send_mode);
    let (uploaded, scope) = upload_item_file(client, item).await?;
    let media = if item.media_type == "image" && send_mode == "photo" {
        InputMedia::new().photo(uploaded)
    } else if item.media_type == "video" && send_mode == "video" {
        let (duration, width, height) = probe_video_metadata(Path::new(&item.path)).await?;
        let thumb = upload_video_thumbnail(client, item).await?;
        InputMedia::new().media(
            InputVideo::new(uploaded)
                .mime_type(video_mime_type(&item.file_name))
                .thumb(thumb)
                .duration(duration)
                .size(width, height)
                .supports_streaming(true),
        )
    } else {
        InputMedia::new()
            .caption(caption.to_string())
            .document(uploaded)
    };
    Ok((input_media(media, caption, reply_to), scope))
}

async fn upload_video_thumbnail(
    client: &grammers_client::Client,
    item: &AccountUploadItem,
) -> Result<Option<Uploaded>> {
    let source = Path::new(&item.path);
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    let stem = source
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("video");
    let thumbnail = parent.join(format!(".tgdown-thumb-{stem}.jpg"));
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(source)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale='min(320,iw)':-2",
            "-q:v",
            "3",
        ])
        .arg(&thumbnail)
        .output()
        .await
        .map_err(|error| account_error(format!("无法生成视频封面: {error}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(account_error(format!(
            "生成视频封面失败: {}",
            if detail.is_empty() {
                "ffmpeg 返回失败"
            } else {
                detail.as_str()
            }
        )));
    }
    let result = client
        .upload_file(&thumbnail)
        .await
        .map_err(account_error)?;
    let _ = std::fs::remove_file(thumbnail);
    Ok(Some(result))
}

pub async fn send_account_text(
    account_id: i64,
    chat_id: &str,
    chat_type: &str,
    text: &str,
    reply_to: Option<i32>,
) -> Result<i32> {
    let client = authorized_client(account_id).await?;
    let peer = resolve_target(&client, chat_id, chat_type).await?;
    let message = client
        .send_message(
            peer,
            InputMessage::new()
                .text(text.to_string())
                .reply_to(reply_to),
        )
        .await
        .map_err(account_error)?;
    Ok(message.id())
}

pub async fn send_account_one(
    account_id: i64,
    chat_id: &str,
    chat_type: &str,
    item: &AccountUploadItem,
    caption: &str,
    reply_to: Option<i32>,
    send_mode: &str,
) -> Result<i32> {
    let _permit = acquire(account_id).await?;
    let client = authorized_client(account_id).await?;
    let peer = resolve_target(&client, chat_id, chat_type).await?;
    let send_mode = effective_send_mode(item, send_mode);
    let (uploaded, _scope) = upload_item_file(&client, item).await?;
    let message = if item.media_type == "image" && send_mode == "photo" {
        client
            .send_message(
                peer,
                InputMessage::new()
                    .text(caption.to_string())
                    .reply_to(reply_to)
                    .photo(uploaded),
            )
            .await
    } else if item.media_type == "video" && send_mode == "video" {
        let (duration, width, height) = probe_video_metadata(Path::new(&item.path)).await?;
        let thumb = upload_video_thumbnail(&client, item).await?;
        client
            .send_message(
                peer,
                InputMessage::new()
                    .text(caption.to_string())
                    .reply_to(reply_to)
                    .media(
                        InputVideo::new(uploaded)
                            .mime_type(video_mime_type(&item.file_name))
                            .thumb(thumb)
                            .duration(duration)
                            .size(width, height)
                            .supports_streaming(true),
                    ),
            )
            .await
    } else {
        client
            .send_message(
                peer,
                InputMessage::new()
                    .text(caption.to_string())
                    .reply_to(reply_to)
                    .document(uploaded),
            )
            .await
    }
    .map_err(account_error)?;
    Ok(message.id())
}

pub(super) async fn send_account_album(
    account_id: i64,
    chat_id: &str,
    chat_type: &str,
    items: &[AccountUploadItem],
    caption: &str,
    reply_to: Option<i32>,
    send_mode: &str,
) -> Result<Vec<i32>> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    if items.len() > ALBUM_LIMIT {
        return Err(Error::bad_request("单次 Telegram 相册最多发送 10 个媒体"));
    }
    if compatible_album_ranges(items, |item| {
        album_class(&item.media_type, effective_send_mode(item, send_mode))
    })
    .len()
        != 1
    {
        return Err(Error::bad_request("相册包含不兼容的媒体发送类型"));
    }
    let _permit = acquire(account_id).await?;
    let client = authorized_client(account_id).await?;
    let peer = resolve_target(&client, chat_id, chat_type).await?;
    let mut medias = Vec::with_capacity(items.len());
    let mut scopes = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let item_caption = if index == 0 { caption } else { "" };
        let (media, scope) =
            upload_input_media(&client, item, item_caption, reply_to, send_mode).await?;
        medias.push(media);
        scopes.push(scope);
    }
    let sent = client
        .send_album(peer, medias)
        .await
        .map_err(account_error)?;
    drop(scopes);
    checked_receipts(
        items.len(),
        sent.into_iter().map(|message| message.map(|m| m.id())),
    )
}

/// A missing position must never shift later Telegram IDs to a different source.
pub(super) fn checked_receipts(
    expected: usize,
    ids: impl IntoIterator<Item = Option<i32>>,
) -> Result<Vec<i32>> {
    let ids: Vec<_> = ids.into_iter().collect();
    let mut seen = std::collections::HashSet::new();
    if expected == 0
        || ids.len() != expected
        || ids
            .iter()
            .any(|id| !id.is_some_and(|id| id > 0 && seen.insert(id)))
    {
        return Err(Error::Message(
            "Telegram 发送回执缺失或不匹配，请核对目标群组后再继续".into(),
        ));
    }
    Ok(ids.into_iter().flatten().collect())
}

/// Forward source messages without downloading or re-uploading their media.
pub async fn forward_account_messages(
    account_id: i64,
    source_chat_id: &str,
    source_chat_type: &str,
    destination_chat_id: &str,
    destination_chat_type: &str,
    message_ids: &[i32],
) -> Result<Vec<i32>> {
    if message_ids.is_empty() {
        return Ok(Vec::new());
    }
    let client = authorized_client(account_id).await?;
    let source = resolve_target(&client, source_chat_id, source_chat_type).await?;
    let destination = resolve_target(&client, destination_chat_id, destination_chat_type).await?;
    let forwarded = client
        .forward_messages(destination, message_ids, source)
        .await
        .map_err(account_error)?;
    checked_receipts(
        message_ids.len(),
        forwarded
            .into_iter()
            .map(|message| message.map(|item| item.id())),
    )
}

#[cfg(test)]
mod tests {
    use super::{album_class, compatible_album_ranges};

    #[test]
    fn albums_separate_documents_from_photos_and_videos_without_reordering() {
        let items = [
            ("image", "photo"),
            ("video", "video"),
            ("image", "document"),
            ("file", "document"),
            ("image", "photo"),
        ];
        let ranges = compatible_album_ranges(&items, |(kind, mode)| album_class(kind, mode));
        assert_eq!(ranges, vec![0..2, 2..4, 4..5]);
    }

    #[test]
    fn albums_limit_ten_members_and_allow_empty_input() {
        let items = vec![("image", "photo"); 21];
        assert_eq!(
            compatible_album_ranges(&items, |(kind, mode)| album_class(kind, mode)),
            vec![0..10, 10..20, 20..21]
        );
        assert!(
            compatible_album_ranges::<(&str, &str)>(&[], |(kind, mode)| album_class(kind, mode))
                .is_empty()
        );
    }

    #[test]
    fn receipts_require_exact_positive_distinct_ids_in_every_position() {
        use super::checked_receipts;
        assert_eq!(checked_receipts(2, [Some(10), Some(11)]).unwrap(), [10, 11]);
        for ids in [
            vec![Some(10)],
            vec![None, Some(10)],
            vec![Some(0), Some(11)],
            vec![Some(10), Some(10)],
            vec![Some(1), Some(2), Some(3)],
        ] {
            assert!(checked_receipts(2, ids).is_err());
        }
    }
}
