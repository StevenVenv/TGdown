use crate::common::error::{Error, Result};
use crate::model::tg::args::atg_download::*;
use crate::model::tg::args::atg_download_template::TgTemplateRules;
use crate::model::tg::download_persistence::{DownloadSnapshot, TgDownloadPersistence};
use crate::model::tg::model::mtg_account::TgAccountModel;
use crate::model::tg::model::mtg_download_template::TgDownloadTemplateModel;
use crate::model::tg::model::mtg_keyword_library::TgKeywordLibraryModel;
use crate::service::prelude::*;
use crate::service::tg::account_publish;
use crate::service::tg::login_pool;
use crate::service::tg::media_pipeline;
use grammers_client::media::Media;
use grammers_session::types::{PeerId, PeerKind};
use once_cell::sync::Lazy;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::Mutex;
use validator::Validate;

struct DownloadTaskState {
    task: TgDownloadTask,
    seen_message_ids: HashSet<i32>,
    records: Vec<TgDownloadRecord>,
    next_record_id: u64,
    running: bool,
    pause_requested: bool,
    last_scanned_message_id: Option<i32>,
}

async fn persist_task(task_id: i64) -> Result<()> {
    let snapshot = {
        let tasks = DOWNLOAD_TASKS.lock().await;
        tasks.get(&task_id).map(|state| DownloadSnapshot {
            task: state.task.clone(),
            records: state.records.clone(),
            last_scanned_message_id: state.last_scanned_message_id,
            pause_requested: state.pause_requested,
        })
    };
    if let Some(snapshot) = snapshot {
        TgDownloadPersistence::save_state(&snapshot).await?;
    }
    Ok(())
}

pub async fn restore_tasks() -> Result<()> {
    TgDownloadPersistence::ensure_schema().await?;
    let snapshots = TgDownloadPersistence::load_all().await?;
    let mut tasks = DOWNLOAD_TASKS.lock().await;
    for snapshot in snapshots {
        let mut task = snapshot.task;
        if task.upload_mode.is_empty() {
            task.upload_mode = if task.bot_id.is_some() {
                "bot".into()
            } else {
                task.rules.upload_mode.clone()
            };
        }
        task.rules.upload_mode = task.upload_mode.clone();
        let mut records = snapshot.records;
        reconcile_cover_reply_records(&task.rules.publish_mode, &mut records);
        let interrupted = matches!(task.status.as_str(), "running" | "pausing");
        let publish_pending = task.rules.publish_mode != "none"
            && records.iter().any(|record| {
                record.publish_in_progress
                    || (record.local_path.is_some()
                        && matches!(record.status.as_str(), "downloaded" | "skipped")
                        && record.published_message_ids.is_empty()
                        && !(task.rules.publish_mode == "cover_reply"
                            && record.media_type != "video"
                            && record.cover_published))
            });
        if interrupted {
            task.status = restored_task_status(&task.status, &task.rules.publish_mode).into();
        }
        if (interrupted && task.status == "error") || publish_pending {
            task.status = "error".into();
            task.error =
                Some("发布进度未完成，可能已有部分内容发送，请先核对目标群组，再手动重试".into());
        }
        for record in &mut records {
            if record.status == "downloading" {
                record.status = if record.local_path.is_some() {
                    "downloaded".into()
                } else {
                    "pending".into()
                };
            }
        }
        let next_record_id = records
            .iter()
            .map(|record| record.record_id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        tasks.insert(
            task.task_id,
            DownloadTaskState {
                task,
                seen_message_ids: records
                    .iter()
                    .filter(|record| matches!(record.status.as_str(), "downloaded" | "skipped"))
                    .map(|record| record.message_id)
                    .collect(),
                records,
                next_record_id,
                running: false,
                pause_requested: snapshot.pause_requested,
                last_scanned_message_id: snapshot.last_scanned_message_id,
            },
        );
    }
    drop(tasks);
    if !DOWNLOAD_TASKS.lock().await.is_empty() {
        ensure_task_worker();
        let task_ids = DOWNLOAD_TASKS
            .lock()
            .await
            .values()
            .filter(|state| should_schedule_task(&state.task.status, state.task.monitor))
            .map(|state| state.task.task_id)
            .collect::<Vec<_>>();
        for task_id in task_ids {
            tokio::spawn(run_task_once(task_id));
        }
    }
    Ok(())
}

static DOWNLOAD_TASKS: Lazy<Arc<Mutex<HashMap<i64, DownloadTaskState>>>> =
    Lazy::new(|| Arc::new(Mutex::new(HashMap::new())));
static TASK_WORKER_STARTED: AtomicBool = AtomicBool::new(false);

fn should_schedule_task(status: &str, monitor: bool) -> bool {
    status == "pending" || (monitor && status == "monitoring")
}

fn restored_task_status<'a>(status: &'a str, publish_mode: &str) -> &'a str {
    if !matches!(status, "running" | "pausing") {
        return status;
    }
    if publish_mode == "none" {
        "pending"
    } else {
        "error"
    }
}

fn reconcile_cover_reply_records(publish_mode: &str, records: &mut [TgDownloadRecord]) {
    if publish_mode != "cover_reply" {
        return;
    }
    let completed_groups = records
        .iter()
        .filter(|record| {
            record.grouped_id.is_some()
                && record.media_type == "video"
                && !record.published_message_ids.is_empty()
        })
        .filter_map(|record| record.grouped_id)
        .collect::<HashSet<_>>();
    let image_only_groups = records
        .iter()
        .filter(|record| record.grouped_id.is_some())
        .fold(HashMap::<i64, (bool, bool)>::new(), |mut groups, record| {
            let group = groups.entry(record.grouped_id.unwrap()).or_default();
            group.0 |= record.media_type == "video";
            group.1 |= record.media_type == "image";
            groups
        })
        .into_iter()
        .filter_map(|(group_id, (has_video, has_image))| {
            (!has_video && has_image).then_some(group_id)
        })
        .collect::<HashSet<_>>();
    for record in records {
        let group_id = record.grouped_id;
        if group_id.is_some_and(|id| completed_groups.contains(&id))
            || (record.media_type == "image"
                && group_id.is_some_and(|id| image_only_groups.contains(&id)))
        {
            record.cover_published = true;
        }
    }
}

// `limit` is the number of media items requested by the UI. Telegram history
// also contains text and service messages, so the iterator must be allowed to
// inspect more messages before deciding that the requested media is unavailable.
const MAX_SCAN_MESSAGES: usize = 5000;
const MONITOR_SCAN_MEDIA_LIMIT: u16 = 200;

fn peer_ref(peer_id: i64, chat_type: &str) -> Result<PeerId> {
    let id = PeerId::from_bot_api_dialog_id(peer_id)
        .ok_or_else(|| Error::bad_request("群组编号无效"))?;
    let kind = match chat_type {
        "group" => PeerKind::Chat,
        "supergroup" | "channel" => PeerKind::Channel,
        _ => return Err(Error::bad_request("会话类型无效")),
    };
    if id.kind() != kind {
        return Err(Error::bad_request("群组编号与会话类型不匹配"));
    }
    Ok(id)
}

fn ensure_message_peer(requested: PeerId, actual: PeerId) -> Result<()> {
    if requested == actual {
        return Ok(());
    }
    Err(Error::Message(format!(
        "Telegram 返回了非目标会话消息：请求会话 {}，消息会话 {}",
        requested.bot_api_dialog_id_unchecked(),
        actual.bot_api_dialog_id_unchecked()
    )))
}

fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    let value = cleaned.trim();
    if value.is_empty() {
        "media.bin".into()
    } else {
        value.into()
    }
}

fn media_output_path(account_id: i64, peer_id: i64, message_id: i32, file_name: &str) -> PathBuf {
    PathBuf::from("data/tg_downloads")
        .join(account_id.to_string())
        .join(peer_id.to_string())
        .join(format!("{}-{}", message_id, safe_name(file_name)))
}

fn media_info(
    message: &grammers_client::message::Message,
) -> Option<(String, String, Option<u64>)> {
    match message.media()? {
        Media::Photo(photo) => Some((
            "photo.jpg".into(),
            "image".into(),
            photo.size().map(|value| value as u64),
        )),
        Media::Document(document) => {
            let name = document.name().unwrap_or("document.bin");
            let mime_type = document
                .mime_type()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let media_type = if mime_type.starts_with("video/") {
                "video"
            } else if mime_type.starts_with("image/") {
                "image"
            } else {
                "file"
            };
            Some((
                safe_name(name),
                media_type.into(),
                document.size().map(|v| v as u64),
            ))
        }
        Media::Sticker(sticker) => Some((
            "sticker.webp".into(),
            "sticker".into(),
            sticker.document.size().map(|v| v as u64),
        )),
        _ => None,
    }
}

fn contains_keyword(text: &str, keywords: &[String]) -> bool {
    keywords.iter().any(|keyword| {
        !keyword.trim().is_empty() && text.to_lowercase().contains(&keyword.trim().to_lowercase())
    })
}

fn media_type_matches(media_types: &[String], item: &TgMediaItem) -> bool {
    media_types.is_empty() || media_types.iter().any(|value| value == &item.media_type)
}

fn size_matches(rules: &TgTemplateRules, item: &TgMediaItem) -> bool {
    let min = u64::from(rules.min_size_mb).saturating_mul(1024 * 1024);
    let max = u64::from(rules.max_size_mb).saturating_mul(1024 * 1024);
    if min == 0 && max == 0 {
        return true;
    }
    let Some(size) = item.size else {
        return false;
    };
    (min == 0 || size >= min) && (max == 0 || size <= max)
}

fn item_excluded(rules: &TgTemplateRules, item: &TgMediaItem) -> bool {
    contains_keyword(&item.caption, &rules.exclude_keywords)
}

fn item_keyword_matches(keywords: &[String], item: &TgMediaItem) -> bool {
    keywords.is_empty() || contains_keyword(&item.caption, keywords)
}

fn task_media_matches(
    task: &TgDownloadTask,
    item: &TgMediaItem,
    _group_caption: &str,
    group_has_keyword: bool,
) -> bool {
    let rules = &task.rules;
    if !media_type_matches(&task.media_types, item) || !size_matches(rules, item) {
        return false;
    }
    if item_excluded(rules, item) {
        return false;
    }
    if task.caption_keywords.is_empty() {
        return true;
    }
    let item_has_keyword = item_keyword_matches(&task.caption_keywords, item);
    let group_matches = match rules.keyword_scope.as_str() {
        "group" => group_has_keyword,
        _ if rules.include_album_siblings => group_has_keyword,
        _ => item_has_keyword,
    };
    group_matches && (rules.include_album_siblings || item_has_keyword)
}

/// Apply task rules to one message or one complete Telegram album.
fn filter_task_group(task: &TgDownloadTask, group: Vec<TgMediaItem>) -> Vec<TgMediaItem> {
    let group_caption = group
        .iter()
        .map(|item| item.caption.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if task.rules.keyword_scope == "group"
        && contains_keyword(&group_caption, &task.rules.exclude_keywords)
    {
        return Vec::new();
    }
    let group_has_keyword = task.caption_keywords.is_empty()
        || if task.rules.keyword_scope == "group" {
            contains_keyword(&group_caption, &task.caption_keywords)
        } else {
            group
                .iter()
                .any(|item| item_keyword_matches(&task.caption_keywords, item))
        };
    group
        .into_iter()
        .filter(|item| task_media_matches(task, item, &group_caption, group_has_keyword))
        .collect()
}

/// Resolve the requested scan order while keeping old requests newest-first.
/// The reverse field is retained as a compatibility alias where true means oldest-first.
fn scan_ascending(arg: &TgMediaScan) -> Result<bool> {
    match arg.order.as_deref() {
        Some("asc") => Ok(true),
        Some("desc") => Ok(false),
        Some(_) => Err(Error::bad_request("下载顺序必须为 asc 或 desc")),
        None => Ok(arg.reverse.unwrap_or(false)),
    }
}

fn normalized_order(order: Option<&str>, reverse: Option<bool>) -> Result<String> {
    match order {
        Some("asc") => Ok("asc".into()),
        Some("desc") => Ok("desc".into()),
        Some(_) => Err(Error::bad_request("下载顺序必须为 asc 或 desc")),
        None if reverse.unwrap_or(false) => Ok("asc".into()),
        None => Ok("desc".into()),
    }
}

fn task_order(
    requested_order: Option<&str>,
    requested_reverse: Option<bool>,
    template_order: Option<&str>,
) -> Result<String> {
    if requested_order.is_some() || requested_reverse.is_some() {
        return normalized_order(requested_order, requested_reverse);
    }
    match template_order {
        Some(value @ ("asc" | "desc")) => Ok(value.into()),
        Some(_) => Err(Error::bad_request("下载顺序必须为 asc 或 desc")),
        None => Ok("desc".into()),
    }
}

pub async fn scan(VJson(arg): VJson<TgMediaScan>) -> impl IntoResponse {
    ApiResponse::from_result(scan_impl(arg).await)
}

async fn scan_impl(arg: TgMediaScan) -> Result<Vec<TgMediaItem>> {
    scan_batch(arg, None, None).await.map(|(items, _)| items)
}

async fn scan_batch(
    arg: TgMediaScan,
    after_message_id: Option<i32>,
    task: Option<&TgDownloadTask>,
) -> Result<(Vec<TgMediaItem>, Option<i32>)> {
    arg.validate()
        .map_err(|e| Error::bad_request(format!("参数校验失败: {e}")))?;
    let ascending = scan_ascending(&arg)?;
    let cfg = TgAccountModel::get_login_config(arg.account_id).await?;
    let entry = login_pool::get_or_create(arg.account_id, cfg.api_id, &cfg.session_path).await?;
    let client = {
        let sess = entry.lock().await;
        if !sess
            .client
            .is_authorized()
            .await
            .map_err(|e| Error::Message(format!("检查登录状态失败: {e}")))?
        {
            return Err(Error::bad_request("该账号尚未登录"));
        }
        sess.client.clone()
    };
    let peer_id = peer_ref(arg.peer_id, &arg.chat_type)?;
    let peer = client
        .resolve_peer(peer_id.to_ambient_ref())
        .await
        .map_err(|e| Error::Message(format!("解析群组失败: {e}")))?;
    let peer_ref = peer
        .to_ref()
        .await
        .map_err(|e| Error::Message(format!("读取群组失败: {e}")))?
        .ok_or_else(|| Error::Message("群组引用不可用".into()))?;
    let unlimited_history = task
        .map(|task| matches!(task.rules.backfill_mode.as_str(), "all" | "date"))
        .unwrap_or(false)
        && after_message_id.is_none();
    let requested_media = if unlimited_history {
        usize::MAX
    } else {
        arg.limit.unwrap_or(50) as usize
    };
    let backfill_date = task
        .and_then(|task| task.rules.backfill_date.as_deref())
        .map(str::to_string);
    let mut iter = client.iter_messages(peer_ref);
    if let Some(after_message_id) = after_message_id {
        iter = iter.offset_id(after_message_id).reverse(true);
    }
    let mut iter = if unlimited_history {
        iter
    } else {
        iter.limit(MAX_SCAN_MESSAGES)
    };
    let mut items = Vec::new();
    let requested_peer = peer_id;
    let mut last_scanned_message_id = None;
    let mut highest_scanned_message_id = None;
    let mut selected_items = Vec::new();
    let mut pending_group = Vec::new();
    let mut pending_group_id = None;
    let mut scanned_messages = 0usize;
    while let Some(message) = iter
        .next()
        .await
        .map_err(|e| Error::Message(format!("读取消息失败: {e}")))?
    {
        ensure_message_peer(requested_peer, message.peer_id())?;
        scanned_messages += 1;
        if let Some(start_date) = backfill_date.as_deref() {
            if message.date().to_string() < start_date.to_string() {
                if task.is_some() {
                    break;
                }
                continue;
            }
        }
        let message_group_id = message.grouped_id();
        if let Some(task) = task {
            let grouping = matches!(task.rules.group_mode.as_str(), "album" | "auto");
            let continues_group = grouping
                && !pending_group.is_empty()
                && message_group_id.is_some()
                && message_group_id == pending_group_id;
            if !pending_group.is_empty() && !continues_group {
                selected_items.extend(filter_task_group(task, std::mem::take(&mut pending_group)));
                pending_group_id = None;
                if selected_items.len() >= requested_media {
                    break;
                }
            }
        }
        last_scanned_message_id = Some(message.id());
        highest_scanned_message_id = Some(
            highest_scanned_message_id
                .map_or(message.id(), |current: i32| current.max(message.id())),
        );
        let media = media_info(&message);
        let Some((file_name, media_type, size)) = media.or_else(|| {
            let forwarding = task.is_some_and(|task| task.rules.publish_mode == "forward");
            if forwarding && !message.text().is_empty() {
                Some(("message.txt".into(), "message".into(), None))
            } else {
                None
            }
        }) else {
            continue;
        };
        let item = TgMediaItem {
            message_id: message.id(),
            file_name,
            media_type,
            size,
            grouped_id: message_group_id,
            reply_to_message_id: message.reply_to_message_id(),
            caption: message.text().to_string(),
            date: message.date().to_string(),
            downloaded: false,
        };
        if let Some(task) = task {
            if matches!(task.rules.group_mode.as_str(), "album" | "auto")
                && item.grouped_id.is_some()
            {
                pending_group_id = item.grouped_id;
                pending_group.push(item);
            } else {
                selected_items.extend(filter_task_group(task, vec![item]));
                if selected_items.len() >= requested_media {
                    break;
                }
            }
        } else {
            items.push(item);
            if items.len() >= requested_media {
                break;
            }
        }
    }
    if let Some(task) = task {
        if !unlimited_history && !pending_group.is_empty() && scanned_messages >= MAX_SCAN_MESSAGES
        {
            return Err(Error::bad_request("相册超过单批扫描上限，已跳过未闭合分组"));
        }
        if !pending_group.is_empty() {
            selected_items.extend(filter_task_group(task, std::mem::take(&mut pending_group)));
        }
        items = selected_items;
    }
    // Initial scans arrive newest-first; incremental scans after a message ID
    // arrive oldest-first so the monitor can advance its cursor without gaps.
    let iterator_ascending = after_message_id.is_some();
    if iterator_ascending != ascending {
        items.reverse();
    }
    let cursor = if after_message_id.is_some() {
        last_scanned_message_id
    } else {
        highest_scanned_message_id
    };
    Ok((items, cursor))
}

pub async fn download(VJson(arg): VJson<TgMediaDownload>) -> impl IntoResponse {
    ApiResponse::from_result(download_impl(arg).await)
}

async fn download_impl(arg: TgMediaDownload) -> Result<TgMediaItem> {
    arg.validate()
        .map_err(|e| Error::bad_request(format!("参数校验失败: {e}")))?;
    normalized_order(arg.order.as_deref(), arg.reverse)?;
    let cfg = TgAccountModel::get_login_config(arg.account_id).await?;
    let entry = login_pool::get_or_create(arg.account_id, cfg.api_id, &cfg.session_path).await?;
    let client = {
        let sess = entry.lock().await;
        if !sess
            .client
            .is_authorized()
            .await
            .map_err(|e| Error::Message(format!("检查登录状态失败: {e}")))?
        {
            return Err(Error::bad_request("该账号尚未登录"));
        }
        sess.client.clone()
    };
    let peer_id = peer_ref(arg.peer_id, &arg.chat_type)?;
    let requested_peer = peer_id;
    let peer = client
        .resolve_peer(peer_id.to_ambient_ref())
        .await
        .map_err(|e| Error::Message(format!("解析群组失败: {e}")))?;
    let peer_ref = peer
        .to_ref()
        .await
        .map_err(|e| Error::Message(format!("读取群组失败: {e}")))?
        .ok_or_else(|| Error::Message("群组引用不可用".into()))?;
    let message = client
        .get_messages_by_id(peer_ref, &[arg.message_id])
        .await
        .map_err(|e| Error::Message(format!("读取指定消息失败: {e}")))?
        .into_iter()
        .next()
        .flatten()
        .ok_or_else(|| Error::not_found("未找到指定消息或消息已不可用"))?;
    ensure_message_peer(requested_peer, message.peer_id())?;
    let Some((default_name, media_type, size)) = media_info(&message) else {
        return Err(Error::bad_request("该消息不包含可下载媒体"));
    };
    let name = safe_name(arg.file_name.as_deref().unwrap_or(&default_name));
    let dir = PathBuf::from("data/tg_downloads")
        .join(arg.account_id.to_string())
        .join(arg.peer_id.to_string());
    std::fs::create_dir_all(&dir).map_err(|e| Error::Message(format!("创建下载目录失败: {e}")))?;
    let path = dir.join(format!("{}-{}", arg.message_id, name));
    let media = message
        .media()
        .ok_or_else(|| Error::bad_request("媒体已不可用"))?;
    if !path.exists() {
        let tmp = path.with_extension("part");
        client
            .download_media(&media, &tmp)
            .await
            .map_err(|e| Error::Message(format!("下载媒体失败: {e}")))?;
        std::fs::rename(&tmp, &path).map_err(|e| Error::Message(format!("保存媒体失败: {e}")))?;
    }
    Ok(TgMediaItem {
        message_id: message.id(),
        file_name: path.to_string_lossy().into(),
        media_type,
        size,
        grouped_id: message.grouped_id(),
        reply_to_message_id: message.reply_to_message_id(),
        caption: message.text().to_string(),
        date: message.date().to_string(),
        downloaded: true,
    })
}

pub async fn list_tasks() -> impl IntoResponse {
    let mut tasks = DOWNLOAD_TASKS
        .lock()
        .await
        .values()
        .map(|state| state.task.clone())
        .collect::<Vec<_>>();
    tasks.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    ApiResponse::ok(TgDownloadTaskList { list: tasks })
}

pub async fn create_task(VJson(arg): VJson<TgDownloadTaskCreate>) -> impl IntoResponse {
    ApiResponse::from_result(create_task_impl(arg).await)
}

async fn create_task_impl(arg: TgDownloadTaskCreate) -> Result<TgDownloadTask> {
    arg.validate()
        .map_err(|e| Error::bad_request(format!("参数校验失败: {e}")))?;
    let template = match arg.template_id {
        Some(id) => Some(
            TgDownloadTemplateModel::get(id)
                .await?
                .ok_or_else(|| Error::not_found("任务模板不存在"))?,
        ),
        None => None,
    };
    let media_types = template
        .as_ref()
        .map(|item| item.media_types.clone())
        .unwrap_or_default();
    let caption_keywords = template
        .as_ref()
        .map(|item| item.caption_keywords.clone())
        .unwrap_or_default();
    let mut rules = template
        .as_ref()
        .map(|item| item.rules.clone())
        .unwrap_or_default();
    if let Some(library_id) = template
        .as_ref()
        .and_then(|item| item.rules.keyword_library_id)
    {
        let library_keywords = TgKeywordLibraryModel::get_keywords(library_id).await?;
        for keyword in library_keywords {
            if !rules.exclude_keywords.iter().any(|item| item == &keyword) {
                rules.exclude_keywords.push(keyword);
            }
        }
    }
    let initial_limit = arg
        .limit
        .or_else(|| template.as_ref().map(|item| item.initial_limit))
        .unwrap_or(50);
    let order = task_order(
        arg.order.as_deref(),
        arg.reverse,
        template.as_ref().map(|item| item.order.as_str()),
    )?;
    peer_ref(arg.peer_id, &arg.chat_type)?;
    let upload_mode = template
        .as_ref()
        .map(|item| item.rules.upload_mode.as_str())
        .or(arg.upload_mode.as_deref())
        .unwrap_or("account");
    if !matches!(upload_mode, "account" | "bot") {
        return Err(Error::bad_request(
            "上传方式无效，请选择已登录账号或 Bot API",
        ));
    }
    if rules.publish_mode == "forward" && upload_mode != "account" {
        return Err(Error::bad_request(
            "原样转发必须使用已登录 TG 账号，Bot API 不支持保留原消息转发",
        ));
    }
    if rules.publish_mode != "none" {
        if arg
            .target_chat_id
            .as_deref()
            .unwrap_or("")
            .trim()
            .is_empty()
            || arg
                .target_chat_type
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            return Err(Error::bad_request("启用发布时必须选择发布目标群组或频道"));
        }
        let target_chat_type = arg.target_chat_type.as_deref().unwrap_or_default();
        peer_ref(
            arg.target_chat_id
                .as_deref()
                .unwrap_or_default()
                .parse::<i64>()
                .map_err(|_| Error::bad_request("发布目标群组编号无效"))?,
            target_chat_type,
        )?;
        if upload_mode == "bot" && arg.bot_id.is_none() {
            return Err(Error::bad_request("Bot API 上传模式下必须选择上传机器人"));
        }
    }
    if rules.preview_enabled && upload_mode == "bot" && arg.bot_id.is_none() {
        return Err(Error::bad_request("预览使用 Bot API 时必须选择上传机器人"));
    }
    if rules.preview_enabled {
        if let Some(preview_account_id) = rules.preview_account_id {
            if upload_mode == "account" {
                TgAccountModel::ensure_logged_in_personal(preview_account_id).await?;
            }
        }
        let preview_id = rules
            .preview_target_chat_id
            .as_deref()
            .unwrap_or_default()
            .trim();
        let preview_type = rules
            .preview_target_chat_type
            .as_deref()
            .unwrap_or_default();
        if preview_id.is_empty() || !matches!(preview_type, "group" | "supergroup" | "channel") {
            return Err(Error::bad_request(
                "启用预览发布时必须选择有效的预览目标群组或频道",
            ));
        }
        peer_ref(
            preview_id
                .parse::<i64>()
                .map_err(|_| Error::bad_request("预览目标群组编号无效"))?,
            preview_type,
        )?;
    }
    if upload_mode == "account" && arg.bot_id.is_some() {
        tracing::debug!("忽略账号上传任务传入的 bot_id");
    }
    let upload_account_id =
        if (rules.publish_mode != "none" || rules.preview_enabled) && upload_mode == "account" {
            Some(arg.upload_account_id.unwrap_or(arg.account_id))
        } else {
            None
        };
    if let Some(upload_account_id) = upload_account_id {
        TgAccountModel::ensure_logged_in_personal(upload_account_id).await?;
    }
    rules.upload_mode = upload_mode.to_string();
    let task = TgDownloadTask {
        task_id: crate::db::GID().await,
        account_id: arg.account_id,
        upload_account_id,
        peer_id: arg.peer_id,
        chat_type: arg.chat_type,
        limit: initial_limit,
        order,
        monitor: template
            .as_ref()
            .map(|item| item.rules.download_mode != "history")
            .unwrap_or_else(|| arg.monitor),
        template_id: template.as_ref().map(|item| item.id),
        template_name: template.as_ref().map(|item| item.name.clone()),
        rules,
        bot_id: if upload_mode == "bot" {
            arg.bot_id
        } else {
            None
        },
        target_chat_id: arg.target_chat_id,
        target_chat_type: arg.target_chat_type,
        upload_mode: upload_mode.to_string(),
        media_types,
        caption_keywords,
        target_count: 0,
        downloaded_count: 0,
        deduplicated_count: 0,
        status: "pending".into(),
        error: None,
        current_message_id: None,
        current_file_name: None,
        created_at: chrono::Local::now().to_rfc3339(),
    };
    let task_id = task.task_id;
    DOWNLOAD_TASKS.lock().await.insert(
        task_id,
        DownloadTaskState {
            task: task.clone(),
            seen_message_ids: HashSet::new(),
            records: Vec::new(),
            next_record_id: 1,
            running: false,
            pause_requested: false,
            last_scanned_message_id: None,
        },
    );
    ensure_task_worker();
    persist_task(task_id).await?;
    tokio::spawn(run_task_once(task_id));
    Ok(task)
}

pub async fn delete_task(VQuery(arg): VQuery<TgDownloadTaskId>) -> impl IntoResponse {
    let deleted = DOWNLOAD_TASKS.lock().await.remove(&arg.task_id).is_some();
    if deleted {
        if let Err(error) = TgDownloadPersistence::delete_state(arg.task_id).await {
            tracing::warn!("删除 TG 下载任务快照失败: {}", error);
        }
        ApiResponse::ok(())
    } else {
        let result: Result<()> = Err(Error::not_found("下载任务不存在"));
        ApiResponse::from_result(result)
    }
}

pub async fn pause_task(VJson(arg): VJson<TgDownloadTaskId>) -> impl IntoResponse {
    let result = {
        let mut tasks = DOWNLOAD_TASKS.lock().await;
        tasks.get_mut(&arg.task_id).map(|state| {
            state.pause_requested = true;
            state.task.status = if state.running {
                "pausing".into()
            } else {
                "paused".into()
            };
            state.task.error = None;
            state.task.clone()
        })
    }
    .ok_or_else(|| Error::not_found("下载任务不存在"));
    if result.is_ok() {
        if let Err(error) = persist_task(arg.task_id).await {
            return ApiResponse::<TgDownloadTask>::from_result(Err(error));
        }
    }
    ApiResponse::from_result(result)
}

pub async fn resume_task(VJson(arg): VJson<TgDownloadTaskId>) -> impl IntoResponse {
    let result = {
        let mut tasks = DOWNLOAD_TASKS.lock().await;
        tasks.get_mut(&arg.task_id).and_then(|state| {
            if state.running
                || !matches!(state.task.status.as_str(), "paused" | "pausing" | "error")
            {
                return None;
            }
            state.pause_requested = false;
            state.task.status = "pending".into();
            state.task.error = None;
            Some(state.task.clone())
        })
    };
    match result {
        Some(task) => match persist_task(task.task_id).await {
            Ok(()) => {
                tokio::spawn(run_task_once(task.task_id));
                ApiResponse::ok(task)
            }
            Err(error) => ApiResponse::<TgDownloadTask>::from_result(Err(error)),
        },
        None => {
            ApiResponse::<TgDownloadTask>::from_result(Err(Error::bad_request("任务当前不能继续")))
        }
    }
}

pub async fn task_detail(VQuery(arg): VQuery<TgDownloadTaskId>) -> impl IntoResponse {
    let result = DOWNLOAD_TASKS
        .lock()
        .await
        .get(&arg.task_id)
        .map(|state| TgDownloadTaskDetail {
            task: state.task.clone(),
            records: state.records.clone(),
        })
        .ok_or_else(|| Error::not_found("下载任务不存在"));
    ApiResponse::from_result(result)
}

fn ensure_task_worker() {
    if TASK_WORKER_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(15));
        loop {
            interval.tick().await;
            let task_ids = DOWNLOAD_TASKS
                .lock()
                .await
                .values()
                .filter(|state| should_schedule_task(&state.task.status, state.task.monitor))
                .map(|state| state.task.task_id)
                .collect::<Vec<_>>();
            for task_id in task_ids {
                tokio::spawn(run_task_once(task_id));
            }
        }
    });
}

async fn run_task_once(task_id: i64) {
    let (task, monitoring_cycle, after_message_id, seed_monitor_cursor) = {
        let mut tasks = DOWNLOAD_TASKS.lock().await;
        let Some(state) = tasks.get_mut(&task_id) else {
            return;
        };
        if state.running
            || state.pause_requested
            || state.task.status == "paused"
            || (state.task.status == "completed" && !state.task.monitor)
        {
            return;
        }
        let seed_monitor_cursor = state.task.monitor
            && state.task.rules.download_mode == "monitor"
            && state.last_scanned_message_id.is_none();
        let monitoring_cycle = state.task.monitor && state.last_scanned_message_id.is_some();
        let after_message_id = if monitoring_cycle {
            state.last_scanned_message_id
        } else {
            None
        };
        state.running = true;
        state.task.status = "running".into();
        state.task.error = None;
        (
            state.task.clone(),
            monitoring_cycle,
            after_message_id,
            seed_monitor_cursor,
        )
    };

    if seed_monitor_cursor {
        let seed_scan = TgMediaScan {
            account_id: task.account_id,
            peer_id: task.peer_id,
            chat_type: task.chat_type.clone(),
            limit: Some(1),
            order: Some("desc".into()),
            reverse: None,
        };
        let seed_result = scan_batch(seed_scan, None, None).await;
        let mut tasks = DOWNLOAD_TASKS.lock().await;
        if let Some(state) = tasks.get_mut(&task_id) {
            state.running = false;
            match seed_result {
                Ok((_, cursor)) => {
                    state.last_scanned_message_id = cursor;
                    state.task.status = "monitoring".into();
                }
                Err(error) => {
                    state.task.status = "error".into();
                    state.task.error = Some(error.to_string());
                }
            }
        }
        return;
    }

    let scan = TgMediaScan {
        account_id: task.account_id,
        peer_id: task.peer_id,
        chat_type: task.chat_type.clone(),
        limit: Some(if monitoring_cycle {
            MONITOR_SCAN_MEDIA_LIMIT
        } else {
            task.limit
        }),
        order: Some(task.order.clone()),
        reverse: None,
    };
    let result = async {
        let (items, scanned_through_message_id) =
            scan_batch(scan, after_message_id, Some(&task)).await?;
        for item in items {
            let (record_id, should_attempt, output_path) = {
                let mut tasks = DOWNLOAD_TASKS.lock().await;
                let Some(state) = tasks.get_mut(&task_id) else {
                    return Err(Error::not_found("下载任务不存在"));
                };
                if state.pause_requested {
                    break;
                }
                if let Some(record) = state
                    .records
                    .iter()
                    .find(|record| record.message_id == item.message_id)
                {
                    if matches!(record.status.as_str(), "downloaded" | "skipped") {
                        continue;
                    }
                    (
                        record.record_id,
                        true,
                        media_output_path(
                            task.account_id,
                            task.peer_id,
                            item.message_id,
                            &item.file_name,
                        ),
                    )
                } else {
                    let record_id = state.next_record_id;
                    state.next_record_id += 1;
                    state.task.target_count += 1;
                    state.records.push(TgDownloadRecord {
                        record_id,
                        message_id: item.message_id,
                        file_name: item.file_name.clone(),
                        original_file_name: item.file_name.clone(),
                        local_path: None,
                        processed_path: None,
                        checksum: None,
                        checksum_algorithm: None,
                        published_message_ids: Vec::new(),
                        publish_root_message_id: None,
                        cover_published: false,
                        publish_in_progress: false,
                        media_type: item.media_type.clone(),
                        caption: item.caption.clone(),
                        size: item.size,
                        grouped_id: item.grouped_id,
                        reply_to_message_id: item.reply_to_message_id,
                        date: item.date.clone(),
                        status: "pending".into(),
                        error: None,
                        deduplicated: false,
                        created_at: chrono::Local::now().to_rfc3339(),
                    });
                    (
                        record_id,
                        true,
                        media_output_path(
                            task.account_id,
                            task.peer_id,
                            item.message_id,
                            &item.file_name,
                        ),
                    )
                }
            };
            if !should_attempt {
                continue;
            }
            if task.rules.publish_mode == "forward" {
                let mut tasks = DOWNLOAD_TASKS.lock().await;
                if let Some(state) = tasks.get_mut(&task_id) {
                    if let Some(record) =
                        state.records.iter_mut().find(|r| r.record_id == record_id)
                    {
                        record.status = "downloaded".into();
                        record.local_path = None;
                    }
                    state.seen_message_ids.insert(item.message_id);
                    state.task.downloaded_count += 1;
                }
                drop(tasks);
                persist_task(task_id).await?;
                continue;
            }
            {
                let mut tasks = DOWNLOAD_TASKS.lock().await;
                if let Some(state) = tasks.get_mut(&task_id) {
                    if let Some(record) =
                        state.records.iter_mut().find(|r| r.record_id == record_id)
                    {
                        record.status = "downloading".into();
                    }
                    state.task.current_message_id = Some(item.message_id);
                    state.task.current_file_name = Some(item.file_name.clone());
                }
            }
            if let Err(error) = persist_task(task_id).await {
                tracing::warn!("保存 TG 下载记录快照失败: {}", error);
            }
            if output_path.exists() {
                {
                    let mut tasks = DOWNLOAD_TASKS.lock().await;
                    if let Some(state) = tasks.get_mut(&task_id) {
                        if let Some(record) =
                            state.records.iter_mut().find(|r| r.record_id == record_id)
                        {
                            record.status = "skipped".into();
                            record.deduplicated = true;
                            record.size =
                                output_path.metadata().ok().map(|metadata| metadata.len());
                            record.local_path = Some(output_path.to_string_lossy().into_owned());
                        }
                        state.seen_message_ids.insert(item.message_id);
                        state.task.deduplicated_count += 1;
                    }
                }
                if let Err(error) = persist_task(task_id).await {
                    tracing::warn!("保存 TG 去重记录快照失败: {}", error);
                }
                continue;
            }
            let download_result = download_impl(TgMediaDownload {
                account_id: task.account_id,
                peer_id: task.peer_id,
                chat_type: task.chat_type.clone(),
                message_id: item.message_id,
                file_name: Some(item.file_name),
                order: Some(task.order.clone()),
                reverse: None,
            })
            .await;
            {
                let mut tasks = DOWNLOAD_TASKS.lock().await;
                if let Some(state) = tasks.get_mut(&task_id) {
                    if let Some(record) =
                        state.records.iter_mut().find(|r| r.record_id == record_id)
                    {
                        match &download_result {
                            Ok(result) => {
                                record.status = "downloaded".into();
                                record.local_path = Some(result.file_name.clone());
                                record.file_name = PathBuf::from(&result.file_name)
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| result.file_name.clone());
                                record.size = std::fs::metadata(&result.file_name)
                                    .ok()
                                    .map(|metadata| metadata.len())
                                    .or(result.size);
                            }
                            Err(error) => {
                                record.status = "failed".into();
                                record.error = Some(error.to_string());
                            }
                        }
                    }
                    if download_result.is_ok() {
                        state.seen_message_ids.insert(item.message_id);
                        state.task.downloaded_count += 1;
                    }
                }
            }
            if let Err(error) = persist_task(task_id).await {
                tracing::warn!("保存 TG 媒体记录快照失败: {}", error);
            }
            download_result?;
            // Persist after each media item so an abrupt process stop only loses the
            // current in-flight operation, not completed records from this cycle.
            if let Err(error) = persist_task(task_id).await {
                tracing::warn!(task_id, "保存 TG 下载进度失败: {error}");
            }
        }
        if task.rules.publish_mode != "none" || task.rules.cleanup_local_files {
            let batches = {
                let tasks = DOWNLOAD_TASKS.lock().await;
                let Some(state) = tasks.get(&task_id) else {
                    return Err(Error::not_found("下载任务不存在"));
                };
                let mut batches: Vec<Vec<TgDownloadRecord>> = Vec::new();
                for record in state.records.iter().filter(|record| {
                    matches!(record.status.as_str(), "downloaded" | "skipped")
                        && (record.local_path.is_some() || task.rules.publish_mode == "forward")
                        && record.published_message_ids.is_empty()
                        && !(task.rules.publish_mode == "cover_reply"
                            && record.media_type != "video"
                            && record.cover_published)
                }) {
                    if let Some(group_id) = record.grouped_id {
                        if let Some(batch) = batches.iter_mut().find(|batch| {
                            batch.first().and_then(|item| item.grouped_id) == Some(group_id)
                        }) {
                            batch.push(record.clone());
                            continue;
                        }
                    }
                    batches.push(vec![record.clone()]);
                }
                batches
            };
            for batch in batches {
                let publish_root = batch
                    .iter()
                    .find_map(|record| record.publish_root_message_id);
                {
                    let mut tasks = DOWNLOAD_TASKS.lock().await;
                    if let Some(state) = tasks.get_mut(&task_id) {
                        for record in &batch {
                            if let Some(current) = state
                                .records
                                .iter_mut()
                                .find(|item| item.message_id == record.message_id)
                            {
                                current.publish_in_progress = true;
                            }
                        }
                    }
                }
                persist_task(task_id).await.map_err(|error| {
                    Error::Message(format!("无法保存发布状态，已阻止发送以避免重复: {error}"))
                })?;
                if task.rules.publish_mode == "forward" {
                    let source_chat_id = task.peer_id.to_string();
                    let destination_chat_id = task
                        .target_chat_id
                        .as_deref()
                        .ok_or_else(|| Error::bad_request("转发模式必须设置发布目标"))?;
                    let ids = batch
                        .iter()
                        .map(|record| record.message_id)
                        .collect::<Vec<_>>();
                    let forwarded = match account_publish::forward_account_messages(
                        task.upload_account_id.unwrap_or(task.account_id),
                        &source_chat_id,
                        &task.chat_type,
                        destination_chat_id,
                        task.target_chat_type.as_deref().unwrap_or_default(),
                        &ids,
                    )
                    .await
                    {
                        Ok(forwarded) => forwarded,
                        Err(error) => {
                            let mut tasks = DOWNLOAD_TASKS.lock().await;
                            if let Some(state) = tasks.get_mut(&task_id) {
                                for record in &batch {
                                    if let Some(current) = state
                                        .records
                                        .iter_mut()
                                        .find(|item| item.message_id == record.message_id)
                                    {
                                        current.publish_in_progress = false;
                                        current.error = Some(error.to_string());
                                    }
                                }
                            }
                            drop(tasks);
                            if let Err(persist_error) = persist_task(task_id).await {
                                tracing::warn!(
                                    task_id,
                                    "保存原样转发失败状态失败: {persist_error}"
                                );
                            }
                            return Err(error);
                        }
                    };
                    let mut tasks = DOWNLOAD_TASKS.lock().await;
                    let Some(state) = tasks.get_mut(&task_id) else {
                        return Err(Error::not_found("下载任务不存在"));
                    };
                    for (record, forwarded_id) in batch.iter().zip(forwarded) {
                        if let Some(current) = state
                            .records
                            .iter_mut()
                            .find(|item| item.message_id == record.message_id)
                        {
                            current.published_message_ids = forwarded_id.into_iter().collect();
                            current.publish_in_progress = false;
                            if current.published_message_ids.is_empty() {
                                current.error = Some("Telegram 未返回转发消息".into());
                            } else if task.rules.cleanup_local_files {
                                for path in
                                    [current.local_path.clone(), current.processed_path.clone()]
                                        .into_iter()
                                        .flatten()
                                        .filter(|path| !path.is_empty())
                                {
                                    if let Err(error) = std::fs::remove_file(&path) {
                                        if error.kind() != std::io::ErrorKind::NotFound {
                                            current.error = Some(format!(
                                                "原样转发完成后删除本地文件失败: {error}"
                                            ));
                                        }
                                    }
                                }
                                current.local_path = None;
                                current.processed_path = None;
                            }
                        }
                    }
                    drop(tasks);
                    persist_task(task_id).await?;
                    continue;
                }
                let pipeline_result =
                    media_pipeline::process_and_publish(&task, &batch, publish_root).await;
                let mut tasks = DOWNLOAD_TASKS.lock().await;
                let Some(state) = tasks.get_mut(&task_id) else {
                    return Err(Error::not_found("下载任务不存在"));
                };
                match pipeline_result {
                    Ok(result) => {
                        for update in result.updates {
                            if let Some(record) = state
                                .records
                                .iter_mut()
                                .find(|item| item.message_id == update.message_id)
                            {
                                record.processed_path = Some(update.processed_path);
                                record.checksum = update.checksum;
                                record.checksum_algorithm = update.checksum_algorithm;
                                record.published_message_ids = update.published_message_ids;
                                record.publish_root_message_id = update.publish_root_message_id;
                                record.cover_published = update.cover_published;
                                record.publish_in_progress = false;
                                let publish_succeeded = task.rules.publish_mode == "none"
                                    || !record.published_message_ids.is_empty();
                                if task.rules.cleanup_local_files && publish_succeeded {
                                    for path in
                                        [record.local_path.clone(), record.processed_path.clone()]
                                            .into_iter()
                                            .flatten()
                                            .filter(|path| !path.is_empty())
                                    {
                                        if let Err(error) = std::fs::remove_file(&path) {
                                            if error.kind() != std::io::ErrorKind::NotFound {
                                                record.error = Some(format!(
                                                    "整组完成后删除本地文件失败: {error}"
                                                ));
                                            }
                                        }
                                    }
                                    record.local_path = None;
                                    record.processed_path = None;
                                }
                            }
                        }
                        if let Some(error) = result.error {
                            for record in &batch {
                                if let Some(current) = state
                                    .records
                                    .iter_mut()
                                    .find(|item| item.message_id == record.message_id)
                                {
                                    current.error = Some(error.clone());
                                    current.publish_in_progress = false;
                                }
                            }
                            drop(tasks);
                            if let Err(persist_error) = persist_task(task_id).await {
                                tracing::warn!(
                                    task_id,
                                    "保存 TG 部分发布进度失败: {persist_error}"
                                );
                            }
                            return Err(Error::Message(format!(
                                "发布未完成，已保存部分发送结果，请核对目标群组后重试: {error}"
                            )));
                        }
                    }
                    Err(error) => {
                        for record in batch {
                            if let Some(current) = state
                                .records
                                .iter_mut()
                                .find(|item| item.message_id == record.message_id)
                            {
                                current.error = Some(error.to_string());
                                current.publish_in_progress = false;
                            }
                        }
                        return Err(error);
                    }
                }
            }
        }
        let mut tasks = DOWNLOAD_TASKS.lock().await;
        if let Some(state) = tasks.get_mut(&task_id) {
            if !state.pause_requested {
                if let Some(scanned_through_message_id) = scanned_through_message_id {
                    state.last_scanned_message_id = Some(scanned_through_message_id);
                }
            }
        }
        Ok::<(), Error>(())
    }
    .await;

    if let Some(state) = DOWNLOAD_TASKS.lock().await.get_mut(&task_id) {
        state.running = false;
        if state.pause_requested {
            state.task.status = "paused".into();
            state.task.current_message_id = None;
            state.task.current_file_name = None;
        } else {
            match result {
                Ok(()) if state.task.monitor => state.task.status = "monitoring".into(),
                Ok(()) => state.task.status = "completed".into(),
                Err(error) => {
                    // Monitoring tasks remain eligible for the next polling cycle after
                    // a transient Telegram or network error.
                    state.task.status = "error".into();
                    state.task.error = Some(error.to_string());
                }
            }
        }
    }
    if let Err(error) = persist_task(task_id).await {
        tracing::warn!("保存 TG 下载任务快照失败: {}", error);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ensure_message_peer, filter_task_group, normalized_order, reconcile_cover_reply_records,
        restored_task_status, scan_ascending, should_schedule_task, task_media_matches,
    };
    use crate::model::tg::args::atg_download::{
        TgDownloadRecord, TgDownloadTask, TgMediaItem, TgMediaScan,
    };
    use grammers_session::types::PeerId;

    fn scan(order: Option<&str>, reverse: Option<bool>) -> TgMediaScan {
        TgMediaScan {
            account_id: 1,
            peer_id: -1000000000001,
            chat_type: "channel".into(),
            limit: Some(10),
            order: order.map(str::to_owned),
            reverse,
        }
    }

    #[test]
    fn defaults_to_desc_and_accepts_reverse_alias() {
        assert_eq!(scan_ascending(&scan(None, None)).unwrap(), false);
        assert_eq!(scan_ascending(&scan(None, Some(true))).unwrap(), true);
        assert_eq!(normalized_order(None, None).unwrap(), "desc");
        assert_eq!(normalized_order(None, Some(true)).unwrap(), "asc");
    }

    #[test]
    fn failed_monitor_tasks_are_not_retried_without_confirmation() {
        assert!(should_schedule_task("pending", true));
        assert!(should_schedule_task("monitoring", true));
        assert!(!should_schedule_task("error", true));
        assert!(!should_schedule_task("paused", true));
    }

    #[test]
    fn publish_tasks_require_confirmation_after_restart() {
        assert_eq!(restored_task_status("running", "cover_reply"), "error");
        assert_eq!(restored_task_status("pausing", "album"), "error");
        assert_eq!(restored_task_status("running", "none"), "pending");
        assert_eq!(
            restored_task_status("completed", "cover_reply"),
            "completed"
        );
    }

    #[test]
    fn cover_reply_restore_marks_legacy_album_photos_when_video_was_sent() {
        let mut records = vec![
            download_record(1, Some(42), "image", vec![]),
            download_record(2, Some(42), "image", vec![]),
            download_record(3, Some(42), "video", vec![900]),
            download_record(4, Some(43), "image", vec![]),
        ];

        reconcile_cover_reply_records("cover_reply", &mut records);

        assert!(records[0].cover_published);
        assert!(records[1].cover_published);
        assert!(records[2].cover_published);
        assert_eq!(records[1].publish_root_message_id, None);
        assert!(records[3].published_message_ids.is_empty());
    }

    #[test]
    fn cover_reply_restore_marks_legacy_photo_only_albums_complete() {
        let mut records = vec![
            download_record(20, Some(61), "image", vec![]),
            download_record(21, Some(61), "image", vec![]),
        ];

        reconcile_cover_reply_records("cover_reply", &mut records);

        assert!(records.iter().all(|record| record.cover_published));
        assert!(records
            .iter()
            .all(|record| record.published_message_ids.is_empty()));
    }

    #[test]
    fn unknown_legacy_cover_is_not_assumed_complete_and_restore_requires_confirmation() {
        let mut records = vec![
            download_record(30, Some(71), "image", vec![]),
            download_record(31, Some(71), "video", vec![]),
        ];
        reconcile_cover_reply_records("cover_reply", &mut records);

        assert!(!records[0].cover_published);
        assert!(!records[1].cover_published);
        assert_eq!(restored_task_status("running", "cover_reply"), "error");
        assert!(!should_schedule_task("error", true));
    }

    #[test]
    fn cover_reply_restore_skips_legacy_image_only_albums() {
        let mut records = vec![
            download_record(10, Some(51), "image", vec![]),
            download_record(11, Some(51), "image", vec![]),
            download_record(12, Some(52), "video", vec![]),
            download_record(13, Some(52), "image", vec![]),
        ];

        reconcile_cover_reply_records("cover_reply", &mut records);

        assert!(records[0].cover_published);
        assert!(records[1].cover_published);
        assert!(!records[2].cover_published);
        assert!(!records[3].cover_published);
    }

    fn download_record(
        message_id: i32,
        grouped_id: Option<i64>,
        media_type: &str,
        published_message_ids: Vec<i32>,
    ) -> TgDownloadRecord {
        TgDownloadRecord {
            record_id: message_id as u64,
            message_id,
            file_name: format!("{message_id}.bin"),
            original_file_name: format!("{message_id}.bin"),
            local_path: Some(format!("/tmp/{message_id}.bin")),
            processed_path: None,
            checksum: None,
            checksum_algorithm: None,
            published_message_ids,
            publish_root_message_id: None,
            cover_published: false,
            publish_in_progress: false,
            media_type: media_type.into(),
            caption: String::new(),
            size: None,
            grouped_id,
            reply_to_message_id: None,
            date: String::new(),
            status: "downloaded".into(),
            error: None,
            deduplicated: false,
            created_at: String::new(),
        }
    }

    #[test]
    fn explicit_order_takes_precedence_and_rejects_unknown_values() {
        assert_eq!(
            scan_ascending(&scan(Some("asc"), Some(false))).unwrap(),
            true
        );
        assert_eq!(normalized_order(Some("desc"), Some(true)).unwrap(), "desc");
        assert!(normalized_order(Some("newest"), None).is_err());
    }

    #[test]
    fn rejects_messages_from_a_different_peer() {
        let requested = PeerId::from_bot_api_dialog_id(-1001234567890).unwrap();
        let same = PeerId::from_bot_api_dialog_id(-1001234567890).unwrap();
        let other = PeerId::from_bot_api_dialog_id(-1001234567891).unwrap();
        assert!(ensure_message_peer(requested, same).is_ok());
        assert!(ensure_message_peer(requested, other).is_err());
    }

    fn filter_task() -> TgDownloadTask {
        TgDownloadTask {
            task_id: 1,
            account_id: 2,
            peer_id: -1000000000001,
            chat_type: "channel".into(),
            limit: 50,
            order: "desc".into(),
            monitor: true,
            template_id: Some(3),
            template_name: Some("filter-test".into()),
            rules: Default::default(),
            bot_id: None,
            target_chat_id: None,
            target_chat_type: None,
            upload_mode: "account".into(),
            upload_account_id: None,
            media_types: Vec::new(),
            caption_keywords: Vec::new(),
            target_count: 0,
            downloaded_count: 0,
            deduplicated_count: 0,
            status: "pending".into(),
            error: None,
            current_message_id: None,
            current_file_name: None,
            created_at: "now".into(),
        }
    }

    fn media_item(message_id: i32, caption: &str) -> TgMediaItem {
        TgMediaItem {
            message_id,
            file_name: format!("{message_id}.mp4"),
            media_type: "video".into(),
            size: None,
            grouped_id: None,
            reply_to_message_id: None,
            caption: caption.into(),
            date: String::new(),
            downloaded: false,
        }
    }

    #[test]
    fn empty_caption_keywords_downloads_all_media() {
        let task = filter_task();
        let group = vec![media_item(1, "first"), media_item(2, "second")];

        let matched = filter_task_group(&task, group);

        assert_eq!(matched.len(), 2);
    }

    #[test]
    fn exclude_keywords_filter_media_when_caption_keywords_are_empty() {
        let mut task = filter_task();
        task.rules.keyword_scope = "message".into();
        task.rules.exclude_keywords = vec!["spoiler".into()];
        let group = vec![media_item(1, "public release"), media_item(2, "spoiler")];

        let matched = filter_task_group(&task, group);

        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].message_id, 1);
    }

    #[test]
    fn template_filters_media_types_and_caption_keywords() {
        let task = TgDownloadTask {
            task_id: 1,
            account_id: 2,
            peer_id: -1000000000001,
            chat_type: "channel".into(),
            limit: 50,
            order: "desc".into(),
            monitor: true,
            template_id: Some(3),
            template_name: Some("videos".into()),
            rules: Default::default(),
            bot_id: None,
            target_chat_id: None,
            target_chat_type: None,
            upload_mode: "account".into(),
            upload_account_id: None,
            media_types: vec!["video".into()],
            caption_keywords: vec!["release".into()],
            target_count: 0,
            downloaded_count: 0,
            deduplicated_count: 0,
            status: "pending".into(),
            error: None,
            current_message_id: None,
            current_file_name: None,
            created_at: "now".into(),
        };
        let make_item = |media_type: &str, caption: &str| TgMediaItem {
            message_id: 1,
            file_name: "clip.mp4".into(),
            media_type: media_type.into(),
            size: None,
            grouped_id: None,
            reply_to_message_id: None,
            caption: caption.into(),
            date: String::new(),
            downloaded: false,
        };
        assert!(task_media_matches(
            &task,
            &make_item("video", "New release"),
            "New release",
            true
        ));
        assert!(!task_media_matches(
            &task,
            &make_item("image", "New release"),
            "New release",
            true
        ));
        assert!(!task_media_matches(
            &task,
            &make_item("video", "teaser"),
            "teaser",
            false
        ));
    }
}
