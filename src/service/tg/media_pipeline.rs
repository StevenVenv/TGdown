//! Applies the media rules for one Telegram album/message batch and optionally publishes it.
//!
//! The caller owns grouping, durable task updates, and retries. In particular, this module
//! deliberately does not retry publish requests because a timeout can occur after Telegram has
//! accepted a message, and blindly retrying would create duplicates.

use crate::common::error::{Error, Result};
use crate::model::tg::args::atg_download::{TgDownloadRecord, TgDownloadTask};
use crate::model::tg::model::mtg_account::TgAccountModel;
use crate::model::tg::model::mtg_proxy::TgProxyModel;
use crate::service::tg::account_publish::{self as account_publish, AccountUploadItem};
use image::{imageops::FilterType, ImageFormat, ImageReader};
use reqwest::multipart::{Form, Part};
use serde_json::{json, Value};
use sha2::{Digest as ShaDigest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command;
use tokio_util::io::ReaderStream;

const CLOUD_UPLOAD_LIMIT: u64 = 50 * 1024 * 1024;
const LOCAL_UPLOAD_LIMIT: u64 = 2_000 * 1024 * 1024;
const ALBUM_ITEM_LIMIT: usize = 10;
const TELEGRAM_CAPTION_LIMIT: usize = 1024;

#[derive(Debug, Clone)]
pub struct MediaResult {
    pub message_id: i32,
    pub processed_path: String,
    pub checksum: Option<String>,
    pub checksum_algorithm: Option<String>,
    pub published_message_ids: Vec<i32>,
    pub publish_root_message_id: Option<i32>,
    pub cover_published: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PipelineResult {
    pub updates: Vec<MediaResult>,
    pub root_message_id: Option<i32>,
    pub error: Option<String>,
}

struct PublishProgress {
    root_message_id: Option<i32>,
    published_message_ids: Vec<Vec<i32>>,
    error: Option<String>,
    cover_published: bool,
}

#[derive(Debug, Clone)]
struct PreparedMedia {
    message_id: i32,
    original_path: PathBuf,
    processed_path: PathBuf,
    file_name: String,
    media_type: String,
    caption: String,
    checksum: Option<String>,
    checksum_algorithm: Option<String>,
}

fn pipeline_error(message: impl Into<String>) -> Error {
    Error::Message(message.into())
}

fn file_stem_or_default(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("media.bin")
}

fn sanitized_name(name: &str) -> String {
    let name = name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            value if value.is_control() => '_',
            value => value,
        })
        .collect::<String>();
    let name = name.trim().trim_matches('.');
    if name.is_empty() {
        "media.bin".into()
    } else {
        name.to_string()
    }
}

fn render_template(
    template: &str,
    record: &TgDownloadRecord,
    batch: &[TgDownloadRecord],
) -> String {
    let videos = batch
        .iter()
        .filter(|item| item.media_type == "video")
        .count();
    let images = batch
        .iter()
        .filter(|item| item.media_type == "image")
        .count();
    let total_size = batch.iter().filter_map(|item| item.size).sum::<u64>();
    let variables = [
        ("{original_caption}", record.caption.clone()),
        ("{original_filename}", record.original_file_name.clone()),
        ("{video_count}", videos.to_string()),
        ("{image_count}", images.to_string()),
        ("{total_size}", total_size.to_string()),
        ("{date}", record.date.clone()),
        (
            "{index}",
            batch
                .iter()
                .position(|item| item.message_id == record.message_id)
                .map(|index| (index + 1).to_string())
                .unwrap_or_else(|| "1".into()),
        ),
    ];
    variables
        .into_iter()
        .fold(template.to_string(), |text, (key, value)| {
            text.replace(key, &value)
        })
}

fn is_hashtag_token(token: &str) -> bool {
    let mut chars = token.chars();
    if chars.next() != Some('#') {
        return false;
    }
    chars.any(|character| character.is_alphanumeric() || character == '_')
}

fn process_hashtags(caption: &str, mode: &str) -> String {
    match mode {
        "remove" => caption
            .split_whitespace()
            .filter(|token| !is_hashtag_token(token))
            .collect::<Vec<_>>()
            .join(" "),
        "only" => caption
            .split_whitespace()
            .filter(|token| is_hashtag_token(token))
            .collect::<Vec<_>>()
            .join(" "),
        "normalize" => caption
            .split_whitespace()
            .map(|token| {
                if is_hashtag_token(token) {
                    format!("#{}", token.trim_start_matches('#'))
                } else {
                    token.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => caption.to_string(),
    }
}

fn render_caption(
    task: &TgDownloadTask,
    record: &TgDownloadRecord,
    batch: &[TgDownloadRecord],
) -> String {
    let rules = &task.rules;
    let mut caption = if rules.caption_mode == "template" {
        render_template(&rules.caption_template, record, batch)
    } else {
        record.caption.clone()
    };
    for replacement in &rules.caption_replacements {
        if !replacement.from.is_empty() {
            caption = caption.replace(&replacement.from, &replacement.to);
        }
    }
    if rules.block_links {
        let mut blocked = String::with_capacity(caption.len());
        for token in caption.split_whitespace() {
            if token.starts_with("http://")
                || token.starts_with("https://")
                || token.starts_with("www.")
                || token.contains("t.me/")
            {
                blocked.push_str("[链接已屏蔽]");
            } else {
                blocked.push_str(token);
            }
            blocked.push(' ');
        }
        caption = blocked.trim_end().to_string();
    }
    caption = process_hashtags(&caption, &rules.hashtag_mode);
    caption.chars().take(TELEGRAM_CAPTION_LIMIT).collect()
}

fn rendered_file_name(
    task: &TgDownloadTask,
    record: &TgDownloadRecord,
    batch: &[TgDownloadRecord],
) -> String {
    let name = if task.rules.filename_mode == "template" {
        render_template(&task.rules.filename_template, record, batch)
    } else {
        record.original_file_name.clone()
    };
    sanitized_name(&name)
}

fn processed_file_path(record: &TgDownloadRecord, file_name: &str) -> PathBuf {
    let source = PathBuf::from(record.local_path.as_deref().unwrap_or_default());
    source
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("processed")
        .join(file_name)
}

async fn convert_image(source: &Path, destination: &Path, task: &TgDownloadTask) -> Result<()> {
    let image = ImageReader::open(source)
        .map_err(|error| pipeline_error(format!("读取图片失败 {}: {error}", source.display())))?
        .with_guessed_format()
        .map_err(|error| pipeline_error(format!("识别图片格式失败 {}: {error}", source.display())))?
        .decode()
        .map_err(|error| pipeline_error(format!("解码图片失败 {}: {error}", source.display())))?;
    let image = if task.rules.image_max_width > 0 && image.width() > task.rules.image_max_width {
        let height = ((image.height() as u64 * task.rules.image_max_width as u64)
            / image.width() as u64)
            .max(1) as u32;
        image.resize_exact(task.rules.image_max_width, height, FilterType::Lanczos3)
    } else {
        image
    };
    let format = match task.rules.image_format.as_str() {
        "jpg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        "webp" => ImageFormat::WebP,
        "original" => {
            std::fs::copy(source, destination)?;
            return Ok(());
        }
        _ => return Err(pipeline_error("图片格式不受支持")),
    };
    if format == ImageFormat::Jpeg {
        let rgb = image.to_rgb8();
        let mut output = std::fs::File::create(destination)?;
        image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut output,
            task.rules.image_quality.clamp(1, 100),
        )
        .encode_image(&image::DynamicImage::ImageRgb8(rgb))
        .map_err(|error| pipeline_error(format!("写入 JPEG 失败: {error}")))?;
    } else {
        image
            .save_with_format(destination, format)
            .map_err(|error| pipeline_error(format!("转换图片格式失败: {error}")))?;
    }
    Ok(())
}

fn cover_canvas_size(layout: &str) -> Option<(u32, u32)> {
    match layout {
        "landscape" => Some((1280, 720)),
        "square" => Some((1080, 1080)),
        "portrait" => Some((720, 1280)),
        _ => None,
    }
}

/// Normalize a cover onto a fixed canvas with dark letterboxing. The source is
/// always scaled proportionally and never cropped, so portrait and landscape
/// frames can be sent together without changing their composition.
fn normalize_cover(source: &Path, destination: &Path, layout: &str) -> Result<()> {
    let Some((canvas_width, canvas_height)) = cover_canvas_size(layout) else {
        std::fs::copy(source, destination)?;
        return Ok(());
    };
    let image = ImageReader::open(source)
        .map_err(|error| pipeline_error(format!("读取封面失败 {}: {error}", source.display())))?
        .with_guessed_format()
        .map_err(|error| pipeline_error(format!("识别封面格式失败 {}: {error}", source.display())))?
        .decode()
        .map_err(|error| pipeline_error(format!("解码封面失败 {}: {error}", source.display())))?;
    let scale = (canvas_width as f64 / image.width() as f64)
        .min(canvas_height as f64 / image.height() as f64);
    let width = ((image.width() as f64 * scale).round() as u32).max(1);
    let height = ((image.height() as f64 * scale).round() as u32).max(1);
    let resized = image
        .resize_exact(width, height, FilterType::Lanczos3)
        .to_rgb8();
    let mut canvas =
        image::RgbImage::from_pixel(canvas_width, canvas_height, image::Rgb([24, 24, 24]));
    image::imageops::overlay(
        &mut canvas,
        &resized,
        ((canvas_width - width) / 2) as i64,
        ((canvas_height - height) / 2) as i64,
    );
    canvas
        .save_with_format(destination, ImageFormat::Jpeg)
        .map_err(|error| pipeline_error(format!("写入统一封面失败: {error}")))?;
    Ok(())
}

fn cover_is_portrait(source: &Path) -> Result<bool> {
    let image = ImageReader::open(source)
        .map_err(|error| pipeline_error(format!("读取封面失败 {}: {error}", source.display())))?
        .with_guessed_format()
        .map_err(|error| pipeline_error(format!("识别封面格式失败 {}: {error}", source.display())))?
        .decode()
        .map_err(|error| pipeline_error(format!("解码封面失败 {}: {error}", source.display())))?;
    Ok(image.height() as f64 > image.width() as f64 * 1.08)
}

/// Build one 16:9 cover from up to three portrait frames. Each frame fills its
/// column (small top/bottom crops are intentional) so the result has no black
/// side bars. The frames should come from different timestamps of the same video.
fn normalize_portrait_collage(sources: &[PathBuf], destination: &Path, layout: &str) -> Result<()> {
    let Some((canvas_width, canvas_height)) = cover_canvas_size(layout) else {
        return Err(pipeline_error("竖屏拼图仅支持固定画布比例"));
    };
    if sources.is_empty() {
        return Err(pipeline_error("竖屏拼图没有输入封面"));
    }
    let count = sources.len().min(3) as u32;
    let mut canvas =
        image::RgbImage::from_pixel(canvas_width, canvas_height, image::Rgb([24, 24, 24]));
    let mut offset = 0u32;
    for (index, source) in sources.iter().take(count as usize).enumerate() {
        let image = ImageReader::open(source)
            .map_err(|error| pipeline_error(format!("读取封面失败 {}: {error}", source.display())))?
            .with_guessed_format()
            .map_err(|error| {
                pipeline_error(format!("识别封面格式失败 {}: {error}", source.display()))
            })?
            .decode()
            .map_err(|error| {
                pipeline_error(format!("解码封面失败 {}: {error}", source.display()))
            })?;
        let cell_width = if index + 1 == count as usize {
            canvas_width - offset
        } else {
            canvas_width / count
        };
        let scale = (cell_width as f64 / image.width() as f64)
            .max(canvas_height as f64 / image.height() as f64);
        let width = ((image.width() as f64 * scale).ceil() as u32).max(cell_width);
        let height = ((image.height() as f64 * scale).ceil() as u32).max(canvas_height);
        let resized = image
            .resize_exact(width, height, FilterType::Lanczos3)
            .to_rgb8();
        let x = ((width - cell_width) / 2) as i64;
        let y = ((height - canvas_height) / 2) as i64;
        let cropped =
            image::imageops::crop_imm(&resized, x as u32, y as u32, cell_width, canvas_height)
                .to_image();
        image::imageops::overlay(&mut canvas, &cropped, offset as i64, 0);
        offset += cell_width;
    }
    canvas
        .save_with_format(destination, ImageFormat::Jpeg)
        .map_err(|error| pipeline_error(format!("写入竖屏拼图封面失败: {error}")))?;
    Ok(())
}

async fn process_video(source: &Path, destination: &Path, task: &TgDownloadTask) -> Result<()> {
    let mode = task.rules.video_mode.as_str();
    if mode == "original" {
        std::fs::copy(source, destination)?;
        return Ok(());
    }
    if !matches!(mode, "remux" | "transcode") {
        return Err(pipeline_error("视频处理方式不受支持"));
    }
    let mut command = Command::new("ffmpeg");
    command.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i"]);
    command.arg(source);
    if mode == "remux" {
        command.args(["-map", "0", "-c", "copy"]);
    } else {
        command.args(["-map", "0", "-c:v", "libx264", "-preset", "medium"]);
        command.arg("-crf");
        command.arg(task.rules.video_crf.clamp(0, 51).to_string());
        if task.rules.video_width > 0 {
            let filter = format!("scale='min({},iw)':-2", task.rules.video_width);
            command.args(["-vf", filter.as_str()]);
        }
        command.args(["-c:a", "aac"]);
    }
    let output = command
        .arg(destination)
        .output()
        .await
        .map_err(|error| pipeline_error(format!("无法启动 ffmpeg，视频原件已保留: {error}")))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(destination);
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(pipeline_error(format!(
            "ffmpeg 视频处理失败，视频原件已保留: {}",
            if detail.is_empty() {
                "请查看处理日志"
            } else {
                detail.as_str()
            }
        )));
    }
    Ok(())
}

fn calculate_checksum(path: &Path, algorithm: &str) -> Result<Option<String>> {
    if algorithm == "none" {
        return Ok(None);
    }
    let mut file = std::fs::File::open(path)?;
    let mut buffer = [0u8; 1024 * 1024];
    match algorithm {
        "sha256" => {
            let mut digest = Sha256::new();
            loop {
                let count = std::io::Read::read(&mut file, &mut buffer)?;
                if count == 0 {
                    break;
                }
                digest.update(&buffer[..count]);
            }
            Ok(Some(hex::encode(digest.finalize())))
        }
        "md5" => {
            use md5::Digest;
            use md5::Md5;
            let mut digest = Md5::new();
            loop {
                let count = std::io::Read::read(&mut file, &mut buffer)?;
                if count == 0 {
                    break;
                }
                digest.update(&buffer[..count]);
            }
            Ok(Some(hex::encode(digest.finalize())))
        }
        _ => Err(pipeline_error("文件校验方式不受支持")),
    }
}

/// Change the hash of a processed copy while leaving the original downloaded
/// file untouched. Most Telegram media formats tolerate trailing bytes, and a
/// fixed marker keeps this operation local and deterministic for retries.
fn rewrite_checksum_marker(path: &Path, message_id: i32) -> Result<()> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| pipeline_error(format!("获取校验和修改时间失败: {error}")))?
        .as_nanos();
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .map_err(|error| pipeline_error(format!("打开校验和修改副本失败: {error}")))?;
    file.write_all(format!("\nTGdown-checksum-rewrite:{message_id}:{nanos}\n").as_bytes())
        .map_err(|error| pipeline_error(format!("写入校验和修改标记失败: {error}")))?;
    file.flush()
        .map_err(|error| pipeline_error(format!("刷新校验和修改副本失败: {error}")))?;
    Ok(())
}

async fn prepare_media(
    task: &TgDownloadTask,
    records: &[TgDownloadRecord],
) -> Result<Vec<PreparedMedia>> {
    let mut prepared = Vec::with_capacity(records.len());
    for record in records {
        let source = record
            .local_path
            .as_deref()
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| pipeline_error(format!("消息 {} 尚未下载", record.message_id)))?;
        if !source.is_file() {
            return Err(pipeline_error(format!(
                "本地媒体文件不存在: {}",
                source.display()
            )));
        }
        let file_name = rendered_file_name(task, record, records);
        let destination = processed_file_path(record, &file_name);
        if source != destination {
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if !destination.exists() {
                std::fs::copy(&source, &destination)?;
            }
        }
        let checksum_algorithm = match task.rules.checksum_mode.as_str() {
            "md5" | "sha256" => task.rules.checksum_mode.as_str(),
            "record" => task.rules.checksum.as_str(),
            _ => "none",
        };
        if task.rules.checksum_rewrite && checksum_algorithm != "none" && source != destination {
            // Only touch the processed copy. The source file remains byte-for-byte intact.
            rewrite_checksum_marker(&destination, record.message_id)?;
        }
        let checksum = calculate_checksum(&destination, checksum_algorithm)?;
        prepared.push(PreparedMedia {
            message_id: record.message_id,
            original_path: source,
            processed_path: destination,
            file_name,
            media_type: record.media_type.clone(),
            caption: render_caption(task, record, records),
            checksum,
            checksum_algorithm: (checksum_algorithm != "none")
                .then(|| checksum_algorithm.to_string()),
        });
    }
    Ok(prepared)
}

fn telegram_endpoint(api_url: &str, token: &str, method: &str) -> String {
    format!(
        "{}/bot{}/{method}",
        api_url.trim_end_matches('/'),
        token.trim_matches('/')
    )
}

async fn telegram_client() -> Result<reqwest::Client> {
    let proxy_url = TgProxyModel::active_proxy_url().await?;
    let mut builder = reqwest::Client::builder().no_proxy();
    if let Some(proxy_url) = proxy_url {
        let proxy_url = proxy_url
            .replace("socks5h://", "socks5://")
            .replace("socks://", "socks5://");
        let proxy = reqwest::Proxy::all(proxy_url)
            .map_err(|error| pipeline_error(format!("代理地址无效: {error}")))?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|error| pipeline_error(format!("创建 Bot API 客户端失败: {error}")))
}

fn upload_limit(api_url: &str) -> u64 {
    if api_url.starts_with("http://") || api_url.starts_with("https://") {
        if api_url.contains("api.telegram.org") {
            CLOUD_UPLOAD_LIMIT
        } else {
            LOCAL_UPLOAD_LIMIT
        }
    } else {
        CLOUD_UPLOAD_LIMIT
    }
}

fn ensure_upload_size(path: &Path, api_url: &str) -> Result<u64> {
    let size = std::fs::metadata(path)?.len();
    let limit = upload_limit(api_url);
    if size > limit {
        return Err(pipeline_error(format!(
            "文件 {} 大小 {} 字节超过当前 Bot API 上限 {} 字节。大型视频请配置支持大文件的本地 Bot API 服务",
            path.display(), size, limit
        )));
    }
    Ok(size)
}

async fn file_part(path: &Path, name: &str) -> Result<Part> {
    let file = tokio::fs::File::open(path).await?;
    let file_length = tokio::fs::metadata(path).await?.len();
    Ok(Part::stream_with_length(
        reqwest::Body::wrap_stream(ReaderStream::new(file)),
        file_length,
    )
    .file_name(name.to_string()))
}

async fn send_form(
    client: &reqwest::Client,
    api_url: &str,
    token: &str,
    method: &str,
    form: Form,
) -> Result<Value> {
    let response = client
        .post(telegram_endpoint(api_url, token, method))
        .multipart(form)
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() || error.is_connect() {
                pipeline_error(format!(
                    "Bot API {method} 请求结果未知，可能已发送，请核对目标群组后再手动重试"
                ))
            } else {
                pipeline_error(format!(
                    "Bot API {method} 请求失败: {}",
                    error.without_url()
                ))
            }
        })?;
    let status = response.status();
    let value: Value = response
        .json()
        .await
        .map_err(|error| pipeline_error(format!("Bot API {method} 响应解析失败: {error}")))?;
    if !status.is_success() || value.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(pipeline_error(format!(
            "Bot API {method} 失败 (HTTP {status}): {}",
            value
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("未知错误")
        )));
    }
    Ok(value)
}

fn message_id(value: &Value) -> Result<i32> {
    value["result"]["message_id"]
        .as_i64()
        .and_then(|id| i32::try_from(id).ok())
        .ok_or_else(|| pipeline_error("Bot API 响应缺少 message_id"))
}

fn reply_fields(reply_to: Option<i32>) -> Value {
    reply_to
        .map(|id| json!({ "reply_parameters": { "message_id": id } }))
        .unwrap_or_else(|| json!({}))
}

async fn send_text(
    client: &reqwest::Client,
    api_url: &str,
    token: &str,
    chat_id: &str,
    text: &str,
    reply_to: Option<i32>,
) -> Result<i32> {
    let mut body = json!({ "chat_id": chat_id, "text": text });
    if let Some(fields) = reply_fields(reply_to).as_object() {
        for (key, value) in fields {
            body[key] = value.clone();
        }
    }
    let response = client
        .post(telegram_endpoint(api_url, token, "sendMessage"))
        .json(&body)
        .send()
        .await
        .map_err(|error| {
            pipeline_error(format!(
                "Bot API sendMessage 请求失败，结果可能未知，请先检查目标群组: {}",
                error.without_url()
            ))
        })?;
    let status = response.status();
    let value: Value = response.json().await?;
    if !status.is_success() || value["ok"].as_bool() != Some(true) {
        return Err(pipeline_error(format!(
            "Bot API sendMessage 失败 (HTTP {status}): {}",
            value["description"].as_str().unwrap_or("未知错误")
        )));
    }
    message_id(&value)
}

async fn send_one(
    client: &reqwest::Client,
    api_url: &str,
    token: &str,
    chat_id: &str,
    item: &PreparedMedia,
    caption: &str,
    reply_to: Option<i32>,
    rules: &crate::model::tg::args::atg_download_template::TgTemplateRules,
) -> Result<i32> {
    let use_photo = item.media_type == "image" && rules.image_send_mode == "photo";
    let use_video = item.media_type == "video" && rules.video_send_mode == "video";
    let method = if use_photo {
        "sendPhoto"
    } else if use_video {
        "sendVideo"
    } else {
        "sendDocument"
    };
    let field = if use_photo {
        "photo"
    } else if use_video {
        "video"
    } else {
        "document"
    };
    ensure_upload_size(&item.processed_path, api_url)?;
    let mut form = Form::new().text("chat_id", chat_id.to_string());
    if !caption.is_empty() {
        form = form.text("caption", caption.to_string());
    }
    if let Some(reply_to) = reply_to {
        form = form.text("reply_to_message_id", reply_to.to_string());
    }
    form = form.part(
        field,
        file_part(&item.processed_path, &item.file_name).await?,
    );
    let response = send_form(client, api_url, token, method, form).await?;
    message_id(&response)
}

async fn send_album(
    client: &reqwest::Client,
    api_url: &str,
    token: &str,
    chat_id: &str,
    items: &[PreparedMedia],
    caption: &str,
    reply_to: Option<i32>,
    rules: &crate::model::tg::args::atg_download_template::TgTemplateRules,
) -> Result<Vec<i32>> {
    let mut form = Form::new().text("chat_id", chat_id.to_string());
    if let Some(reply_to) = reply_to {
        form = form.text("reply_to_message_id", reply_to.to_string());
    }
    let mut media = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        ensure_upload_size(&item.processed_path, api_url)?;
        let attachment = format!("attach://file{index}");
        let use_photo = item.media_type == "image" && rules.image_send_mode == "photo";
        let use_video = item.media_type == "video" && rules.video_send_mode == "video";
        let media_type = if use_photo {
            "photo"
        } else if use_video {
            "video"
        } else {
            "document"
        };
        let mut entry = json!({ "type": media_type, "media": attachment });
        if index == 0 && !caption.is_empty() {
            entry["caption"] = json!(caption);
        }
        media.push(entry);
        form = form.part(
            format!("file{index}"),
            file_part(&item.processed_path, &item.file_name).await?,
        );
    }
    form = form.text("media", serde_json::to_string(&media)?);
    let value = send_form(client, api_url, token, "sendMediaGroup", form).await?;
    value["result"]
        .as_array()
        .ok_or_else(|| pipeline_error("Bot API sendMediaGroup 响应缺少消息列表"))?
        .iter()
        .map(|message| {
            message["message_id"]
                .as_i64()
                .and_then(|id| i32::try_from(id).ok())
                .ok_or_else(|| pipeline_error("Bot API 相册响应缺少 message_id"))
        })
        .collect()
}

enum Publisher {
    Account,
    BotApi {
        client: reqwest::Client,
        api_url: String,
        token: String,
    },
}

fn account_upload_item(
    item: &PreparedMedia,
    rules: &crate::model::tg::args::atg_download_template::TgTemplateRules,
) -> AccountUploadItem {
    let send_mode = match item.media_type.as_str() {
        "video" => rules.video_send_mode.as_str(),
        "image" => rules.image_send_mode.as_str(),
        _ => "document",
    };
    AccountUploadItem {
        path: item.processed_path.to_string_lossy().into_owned(),
        file_name: item.file_name.clone(),
        media_type: item.media_type.clone(),
        caption: item.caption.clone(),
        send_mode: send_mode.to_string(),
    }
}

async fn publish_text(
    publisher: &Publisher,
    account_id: i64,
    chat_id: &str,
    chat_type: &str,
    text: &str,
    reply_to: Option<i32>,
) -> Result<i32> {
    match publisher {
        Publisher::Account => {
            account_publish::send_account_text(account_id, chat_id, chat_type, text, reply_to).await
        }
        Publisher::BotApi {
            client,
            api_url,
            token,
        } => send_text(client, api_url, token, chat_id, text, reply_to).await,
    }
}

async fn publish_one(
    publisher: &Publisher,
    account_id: i64,
    chat_id: &str,
    chat_type: &str,
    item: &PreparedMedia,
    caption: &str,
    reply_to: Option<i32>,
    rules: &crate::model::tg::args::atg_download_template::TgTemplateRules,
) -> Result<i32> {
    match publisher {
        Publisher::Account => {
            let upload_item = account_upload_item(item, rules);
            account_publish::send_account_one(
                account_id,
                chat_id,
                chat_type,
                &upload_item,
                caption,
                reply_to,
                "document",
            )
            .await
        }
        Publisher::BotApi {
            client,
            api_url,
            token,
        } => {
            send_one(
                client, api_url, token, chat_id, item, caption, reply_to, rules,
            )
            .await
        }
    }
}

async fn publish_album(
    publisher: &Publisher,
    account_id: i64,
    chat_id: &str,
    chat_type: &str,
    items: &[PreparedMedia],
    caption: &str,
    reply_to: Option<i32>,
    rules: &crate::model::tg::args::atg_download_template::TgTemplateRules,
) -> Result<Vec<i32>> {
    match publisher {
        Publisher::Account => {
            let upload_items = items
                .iter()
                .map(|item| account_upload_item(item, rules))
                .collect::<Vec<_>>();
            account_publish::send_account_album(
                account_id,
                chat_id,
                chat_type,
                &upload_items,
                caption,
                reply_to,
                "document",
            )
            .await
        }
        Publisher::BotApi {
            client,
            api_url,
            token,
        } => {
            send_album(
                client, api_url, token, chat_id, items, caption, reply_to, rules,
            )
            .await
        }
    }
}

fn sample_video_timestamps(duration: f64, count: usize) -> Vec<f64> {
    if count == 0 || !duration.is_finite() || duration <= 0.0 {
        return Vec::new();
    }
    let count = count as f64;
    (0..count as usize)
        .map(|index| {
            // Use the midpoint of each segment. This keeps screenshots separated and
            // avoids the unstable first/last frames of a video.
            (index as f64 + 0.5) * duration / count
        })
        .collect()
}

async fn probe_video_duration(video: &Path) -> Result<f64> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(video)
        .output()
        .await
        .map_err(|error| pipeline_error(format!("无法启动 ffprobe 获取视频时长: {error}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(pipeline_error(format!(
            "读取视频时长失败: {}",
            if detail.is_empty() {
                "ffprobe 返回失败"
            } else {
                detail.as_str()
            }
        )));
    }
    let duration = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<f64>()
        .map_err(|error| pipeline_error(format!("解析视频时长失败: {error}")))?;
    if !duration.is_finite() || duration <= 0.0 {
        return Err(pipeline_error("视频时长无效，无法生成封面"));
    }
    Ok(duration)
}

async fn extract_cover_at(
    video: &Path,
    destination: &Path,
    timestamp: f64,
    index: usize,
) -> Result<()> {
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(video)
        .args([
            "-ss",
            &format!("{timestamp:.3}"),
            "-frames:v",
            "1",
            "-q:v",
            "3",
        ])
        .arg(destination)
        .output()
        .await
        .map_err(|error| {
            pipeline_error(format!("无法启动 ffmpeg 截取封面，原视频已保留: {error}"))
        })?;
    if !output.status.success() {
        let _ = std::fs::remove_file(destination);
        return Err(pipeline_error(format!(
            "视频封面截取失败（视频 {}），原视频已保留",
            index + 1
        )));
    }
    Ok(())
}

async fn extract_video_covers(video: &Path, message_id: i32, count: usize) -> Result<Vec<PathBuf>> {
    let duration = probe_video_duration(video).await?;
    let parent = video.parent().unwrap_or_else(|| Path::new("."));
    let mut paths = Vec::with_capacity(count);
    for (index, timestamp) in sample_video_timestamps(duration, count)
        .into_iter()
        .enumerate()
    {
        let cover = parent.join(format!("cover-{message_id}-frame-{}.jpg", index + 1));
        if !cover.exists() {
            extract_cover_at(video, &cover, timestamp, index).await?;
        }
        paths.push(cover);
    }
    Ok(paths)
}

async fn create_preview_video(
    source: &Path,
    message_id: i32,
    duration_secs: u16,
) -> Result<PathBuf> {
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    let destination = parent.join(format!(".tgdown-preview-{message_id}.mp4"));
    if destination.exists() {
        return Ok(destination);
    }
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(source)
        .args([
            "-t",
            &duration_secs.to_string(),
            "-map",
            "0:v:0?",
            "-map",
            "0:a:0?",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "28",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
        ])
        .arg(&destination)
        .output()
        .await
        .map_err(|error| pipeline_error(format!("无法启动 ffmpeg 生成预览视频: {error}")))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&destination);
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(pipeline_error(format!(
            "生成预览视频失败: {}",
            if detail.is_empty() {
                "ffmpeg 返回失败"
            } else {
                detail.as_str()
            }
        )));
    }
    Ok(destination)
}

fn preview_timestamps(
    duration: f64,
    rules: &crate::model::tg::args::atg_download_template::TgTemplateRules,
) -> Vec<f64> {
    if rules.frame_mode == "interval" {
        let interval = rules.frame_interval_secs.max(1) as f64;
        let mut values = Vec::new();
        let mut timestamp = interval / 2.0;
        while timestamp < duration && values.len() < rules.preview_frame_count as usize {
            values.push(timestamp);
            timestamp += interval;
        }
        if values.is_empty() && duration > 0.0 {
            values.push(duration / 2.0);
        }
        values
    } else {
        sample_video_timestamps(duration, rules.preview_frame_count as usize)
    }
}

async fn extract_preview_frames(
    video: &Path,
    message_id: i32,
    rules: &crate::model::tg::args::atg_download_template::TgTemplateRules,
) -> Result<Vec<PathBuf>> {
    let duration = probe_video_duration(video).await?;
    let parent = video.parent().unwrap_or_else(|| Path::new("."));
    let mut paths = Vec::new();
    for (index, timestamp) in preview_timestamps(duration, rules).into_iter().enumerate() {
        let path = parent.join(format!(
            ".tgdown-preview-{message_id}-frame-{}.jpg",
            index + 1
        ));
        if !path.exists() {
            extract_cover_at(video, &path, timestamp, index).await?;
        }
        paths.push(path);
    }
    Ok(paths)
}

async fn publish(
    task: &TgDownloadTask,
    batch: &[TgDownloadRecord],
    media: &[PreparedMedia],
    mut publish_root: Option<i32>,
) -> Result<PublishProgress> {
    let rules = &task.rules;
    let upload_account_id = task.upload_account_id.unwrap_or(task.account_id);
    if rules.publish_mode == "none" && !rules.preview_enabled {
        return Ok(PublishProgress {
            root_message_id: publish_root,
            published_message_ids: vec![Vec::new(); media.len()],
            error: None,
            cover_published: false,
        });
    }
    let chat_id = task
        .target_chat_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("");
    let chat_type = task.target_chat_type.as_deref().unwrap_or_default();
    if rules.publish_mode != "none" && !matches!(chat_type, "group" | "supergroup" | "channel") {
        return Err(pipeline_error("目标会话类型无效"));
    }
    let publisher = if rules.upload_mode == "account" {
        Publisher::Account
    } else {
        let bot_id = task
            .bot_id
            .ok_or_else(|| pipeline_error("Bot API 上传模式下请为任务选择上传机器人"))?;
        let api_url = if rules.bot_api_url.trim().is_empty() {
            "https://api.telegram.org"
        } else {
            rules.bot_api_url.trim()
        };
        let token = TgAccountModel::get_bot_token(bot_id).await?;
        Publisher::BotApi {
            client: telegram_client().await?,
            api_url: api_url.to_string(),
            token,
        }
    };
    let mut published = vec![Vec::new(); media.len()];
    let covered_media = cover_reply_media_indices(media, &rules.publish_mode);
    let mut cover_published = publish_root.is_some();
    if let Some(root_message_id) = publish_root {
        link_unpublished_media_to_root(&mut published, &covered_media, root_message_id);
    }
    macro_rules! send_or_return_partial {
        ($future:expr) => {{
            match $future.await {
                Ok(value) => value,
                Err(error) => {
                    return Ok(PublishProgress {
                        root_message_id: publish_root,
                        published_message_ids: with_covered_media(
                            published,
                            &covered_media,
                            publish_root,
                        ),
                        error: Some(error.to_string()),
                        cover_published,
                    })
                }
            }
        }};
    }
    // Generated video covers are temporary publish artifacts. Keep them until the
    // complete cover/reply sequence succeeds so a failed publish can be retried.
    let mut generated_cover_paths: Vec<PathBuf> = Vec::new();
    let interval = Duration::from_secs(rules.send_interval_secs as u64);

    if rules.publish_mode == "none" {
        // Preview-only templates do not need a primary publish target.
    } else if rules.publish_mode == "cover_reply" || rules.publish_mode == "text_reply" {
        let title = batch
            .first()
            .map(|record| render_caption(task, record, batch))
            .unwrap_or_default();
        if publish_root.is_none() && !batch.iter().any(|record| record.cover_published) {
            let mut cover_paths: Vec<PathBuf> = Vec::new();
            if matches!(rules.cover_source.as_str(), "original" | "auto") {
                for (_, item) in media
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.media_type == "image")
                    .take(rules.cover_count as usize)
                {
                    cover_paths.push(item.processed_path.clone());
                }
            }
            if cover_paths.is_empty() && matches!(rules.cover_source.as_str(), "video" | "auto") {
                let video_indices = media
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.media_type == "video")
                    .map(|(index, _)| index)
                    .collect::<Vec<_>>();
                if !video_indices.is_empty() {
                    let total = rules.cover_count as usize;
                    let per_video = total / video_indices.len();
                    let remainder = total % video_indices.len();
                    for (video_index, index) in video_indices.into_iter().enumerate() {
                        let sample_count = per_video + usize::from(video_index < remainder);
                        if sample_count == 0 {
                            continue;
                        }
                        let source = &media[index].processed_path;
                        let mut generated =
                            extract_video_covers(source, media[index].message_id, sample_count)
                                .await?;
                        let portrait = rules.cover_layout == "landscape"
                            && generated
                                .first()
                                .map(|path| cover_is_portrait(path))
                                .transpose()?
                                == Some(true);
                        if portrait {
                            // Reserve three time-separated frames for each final cover.
                            // Three portrait frames fill one 16:9 canvas side-by-side.
                            generated = extract_video_covers(
                                source,
                                media[index].message_id,
                                sample_count.saturating_mul(3),
                            )
                            .await?;
                        }
                        generated_cover_paths.extend(generated.iter().cloned());
                        if portrait {
                            // A portrait video gets several time-separated frames composed
                            // side-by-side into one 16:9 cover instead of black side bars.
                            for (collage_index, group) in generated.chunks(3).enumerate() {
                                let collage = source
                                    .parent()
                                    .unwrap_or_else(|| Path::new("."))
                                    .join(format!(
                                        "cover-{}-collage-{}.jpg",
                                        media[index].message_id,
                                        collage_index + 1
                                    ));
                                if !collage.exists() {
                                    normalize_portrait_collage(
                                        group,
                                        &collage,
                                        &rules.cover_layout,
                                    )?;
                                }
                                generated_cover_paths.push(collage.clone());
                                cover_paths.push(collage);
                            }
                        } else {
                            cover_paths.extend(generated);
                        }
                    }
                }
            }
            if rules.cover_layout != "original" {
                let mut normalized_paths = Vec::with_capacity(cover_paths.len());
                for (index, source) in cover_paths.into_iter().enumerate() {
                    let parent = source.parent().unwrap_or_else(|| Path::new("."));
                    let normalized_dir = parent.join("normalized-covers");
                    std::fs::create_dir_all(&normalized_dir)?;
                    let destination = normalized_dir.join(format!(
                        "cover-{}-{}-{}.jpg",
                        rules.cover_layout,
                        index + 1,
                        file_stem_or_default(&source)
                    ));
                    if !destination.exists() {
                        normalize_cover(&source, &destination, &rules.cover_layout)?;
                    }
                    generated_cover_paths.push(destination.clone());
                    normalized_paths.push(destination);
                }
                cover_paths = normalized_paths;
            }
            if !cover_paths.is_empty() {
                let cover_items = cover_paths
                    .iter()
                    .enumerate()
                    .map(|(index, path)| PreparedMedia {
                        message_id: i32::MIN + index as i32,
                        original_path: path.clone(),
                        processed_path: path.clone(),
                        file_name: file_stem_or_default(path).to_string(),
                        media_type: "image".into(),
                        caption: String::new(),
                        checksum: None,
                        checksum_algorithm: None,
                    })
                    .collect::<Vec<_>>();
                let chunks = cover_items.chunks(ALBUM_ITEM_LIMIT);
                for (chunk_index, chunk) in chunks.enumerate() {
                    tokio::time::sleep(interval).await;
                    let ids = if chunk.len() == 1 {
                        vec![send_or_return_partial!(publish_one(
                            &publisher,
                            upload_account_id,
                            chat_id,
                            chat_type,
                            &chunk[0],
                            &title,
                            publish_root,
                            rules,
                        ))]
                    } else {
                        send_or_return_partial!(publish_album(
                            &publisher,
                            upload_account_id,
                            chat_id,
                            chat_type,
                            chunk,
                            if chunk_index == 0 { &title } else { "" },
                            publish_root,
                            rules,
                        ))
                    };
                    if publish_root.is_none() {
                        publish_root = ids.first().copied();
                    }
                    if rules.publish_mode == "cover_reply" {
                        cover_published = true;
                        link_unpublished_media_to_root(
                            &mut published,
                            &covered_media,
                            ids.first().copied().unwrap_or_default(),
                        );
                    }
                }
            } else if !title.is_empty() {
                tokio::time::sleep(interval).await;
                publish_root = Some(send_or_return_partial!(publish_text(
                    &publisher,
                    upload_account_id,
                    chat_id,
                    chat_type,
                    &title,
                    publish_root,
                )));
                if rules.publish_mode == "cover_reply" {
                    cover_published = true;
                    link_unpublished_media_to_root(
                        &mut published,
                        &covered_media,
                        publish_root.unwrap_or_default(),
                    );
                }
            }
        }
        if rules.publish_mode == "cover_reply"
            && batch.iter().any(|record| record.cover_published)
            && publish_root.is_none()
        {
            return Err(pipeline_error(
                "历史封面已发但回复目标未知，请先在目标群组手动核对",
            ));
        }
        if rules.publish_mode == "cover_reply" {
            if let Some(root_message_id) = publish_root {
                link_unpublished_media_to_root(&mut published, &covered_media, root_message_id);
            }
        }
        if rules.publish_mode == "text_reply" {
            for (index, item) in media.iter().enumerate() {
                tokio::time::sleep(interval).await;
                published[index].push(send_or_return_partial!(publish_one(
                    &publisher,
                    upload_account_id,
                    chat_id,
                    chat_type,
                    item,
                    &item.caption,
                    publish_root,
                    rules,
                )));
            }
        } else {
            for (index, item) in media
                .iter()
                .enumerate()
                .filter(|(_, item)| item.media_type == "video")
            {
                tokio::time::sleep(interval).await;
                published[index].push(send_or_return_partial!(publish_one(
                    &publisher,
                    upload_account_id,
                    chat_id,
                    chat_type,
                    item,
                    &item.caption,
                    publish_root,
                    rules,
                )));
            }
        }
    } else if rules.publish_mode == "individual" {
        for (index, item) in media.iter().enumerate() {
            tokio::time::sleep(interval).await;
            let id = send_or_return_partial!(publish_one(
                &publisher,
                upload_account_id,
                chat_id,
                chat_type,
                item,
                &item.caption,
                publish_root,
                rules,
            ));
            if publish_root.is_none() {
                publish_root = Some(id);
            }
            published[index].push(id);
        }
    } else if rules.publish_mode == "album" {
        for (chunk_index, chunk) in media.chunks(ALBUM_ITEM_LIMIT).enumerate() {
            tokio::time::sleep(interval).await;
            let ids = if chunk.len() == 1 {
                vec![send_or_return_partial!(publish_one(
                    &publisher,
                    upload_account_id,
                    chat_id,
                    chat_type,
                    &chunk[0],
                    &chunk[0].caption,
                    publish_root,
                    rules,
                ))]
            } else {
                let caption = chunk
                    .first()
                    .map(|item| item.caption.as_str())
                    .unwrap_or_default();
                send_or_return_partial!(publish_album(
                    &publisher,
                    upload_account_id,
                    chat_id,
                    chat_type,
                    chunk,
                    caption,
                    publish_root,
                    rules,
                ))
            };
            if publish_root.is_none() {
                publish_root = ids.first().copied();
            }
            for (item, id) in chunk.iter().zip(ids) {
                if let Some(index) = media
                    .iter()
                    .position(|candidate| candidate.message_id == item.message_id)
                {
                    published[index].push(id);
                }
            }
        }
    } else {
        return Err(pipeline_error("发布方式不受支持"));
    }
    // Optional preview workflow: upload a short clip first, then reply with a
    // sampled image album. Each source video gets its own preview thread and
    // target/rate settings, so a multi-video album never mixes frames.
    if rules.preview_enabled {
        let preview_chat_id = rules
            .preview_target_chat_id
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| pipeline_error("预览发布必须设置目标群组"))?;
        let preview_chat_type = rules
            .preview_target_chat_type
            .as_deref()
            .unwrap_or_default();
        if !matches!(preview_chat_type, "group" | "supergroup" | "channel") {
            return Err(pipeline_error("预览目标会话类型无效"));
        }
        let preview_interval = Duration::from_secs(rules.preview_send_interval_secs as u64);
        let preview_account_id = rules.preview_account_id.unwrap_or(upload_account_id);
        let mut preview_temp_paths = Vec::new();
        let mut preview_rules = rules.clone();
        preview_rules.video_send_mode = "video".into();
        preview_rules.image_send_mode = "photo".into();
        for item in media.iter().filter(|item| item.media_type == "video") {
            let preview_path = create_preview_video(
                &item.processed_path,
                item.message_id,
                rules.preview_duration_secs,
            )
            .await?;
            let frame_paths =
                extract_preview_frames(&item.processed_path, item.message_id, rules).await?;
            preview_temp_paths.push(preview_path.clone());
            preview_temp_paths.extend(frame_paths.iter().cloned());
            let preview_caption = if rules.preview_caption_mode == "original" {
                item.caption.clone()
            } else {
                String::new()
            };
            let preview_item = PreparedMedia {
                message_id: item.message_id,
                original_path: preview_path.clone(),
                processed_path: preview_path.clone(),
                file_name: format!("preview-{}.mp4", item.message_id),
                media_type: "video".into(),
                caption: preview_caption.clone(),
                checksum: None,
                checksum_algorithm: None,
            };
            tokio::time::sleep(preview_interval).await;
            let preview_root = send_or_return_partial!(publish_one(
                &publisher,
                preview_account_id,
                preview_chat_id,
                preview_chat_type,
                &preview_item,
                &preview_caption,
                None,
                &preview_rules,
            ));
            let frame_items = frame_paths
                .iter()
                .enumerate()
                .map(|(index, path)| PreparedMedia {
                    message_id: i32::MIN + index as i32,
                    original_path: path.clone(),
                    processed_path: path.clone(),
                    file_name: format!("preview-{}-frame-{}.jpg", item.message_id, index + 1),
                    media_type: "image".into(),
                    caption: String::new(),
                    checksum: None,
                    checksum_algorithm: None,
                })
                .collect::<Vec<_>>();
            for chunk in frame_items.chunks(ALBUM_ITEM_LIMIT) {
                tokio::time::sleep(preview_interval).await;
                let _ = if chunk.len() == 1 {
                    send_or_return_partial!(publish_one(
                        &publisher,
                        preview_account_id,
                        preview_chat_id,
                        preview_chat_type,
                        &chunk[0],
                        "",
                        Some(preview_root),
                        &preview_rules,
                    ))
                } else {
                    let ids = send_or_return_partial!(publish_album(
                        &publisher,
                        preview_account_id,
                        preview_chat_id,
                        preview_chat_type,
                        chunk,
                        "",
                        Some(preview_root),
                        &preview_rules,
                    ));
                    ids.first().copied().unwrap_or_default()
                };
            }
        }
        // Preview artifacts are derived files and can always be removed after a
        // successful upload; the original downloaded media remains governed by
        // cleanup_local_files below.
        for path in preview_temp_paths {
            if let Err(error) = std::fs::remove_file(&path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(path = %path.display(), "清理预览临时文件失败: {error}");
                }
            }
        }
    }
    if rules.cleanup_local_files {
        for path in generated_cover_paths {
            if let Err(error) = std::fs::remove_file(&path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(path = %path.display(), "清理临时视频封面失败: {error}");
                }
            }
        }
    }
    Ok(PublishProgress {
        root_message_id: publish_root,
        published_message_ids: published,
        error: None,
        cover_published,
    })
}

fn link_unpublished_media_to_root(
    published: &mut [Vec<i32>],
    covered_media: &[usize],
    root_message_id: i32,
) {
    for index in covered_media {
        if let Some(message_ids) = published.get_mut(*index) {
            if message_ids.is_empty() {
                message_ids.push(root_message_id);
            }
        }
    }
}

fn cover_reply_media_indices(media: &[PreparedMedia], publish_mode: &str) -> Vec<usize> {
    if publish_mode != "cover_reply" {
        return Vec::new();
    }
    media
        .iter()
        .enumerate()
        .filter(|(_, item)| item.media_type != "video")
        .map(|(index, _)| index)
        .collect()
}

fn with_covered_media(
    mut published: Vec<Vec<i32>>,
    covered_media: &[usize],
    root_message_id: Option<i32>,
) -> Vec<Vec<i32>> {
    if let Some(root_message_id) = root_message_id {
        link_unpublished_media_to_root(&mut published, covered_media, root_message_id);
    }
    published
}

/// Processes and publishes one complete message or Telegram album.
pub async fn process_and_publish(
    task: &TgDownloadTask,
    batch: &[TgDownloadRecord],
    publish_root: Option<i32>,
) -> Result<PipelineResult> {
    if batch.is_empty() {
        return Ok(PipelineResult::default());
    }
    let media = prepare_media(task, batch).await?;
    let progress = publish(task, batch, &media, publish_root).await?;
    let updates = media
        .into_iter()
        .enumerate()
        .map(|(index, item)| MediaResult {
            message_id: item.message_id,
            processed_path: item.processed_path.to_string_lossy().into_owned(),
            checksum: item.checksum,
            checksum_algorithm: item.checksum_algorithm,
            published_message_ids: progress
                .published_message_ids
                .get(index)
                .cloned()
                .unwrap_or_default(),
            publish_root_message_id: progress.root_message_id,
            cover_published: progress.cover_published,
        })
        .collect();
    Ok(PipelineResult {
        updates,
        root_message_id: progress.root_message_id,
        error: progress.error,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        cover_canvas_size, cover_reply_media_indices, link_unpublished_media_to_root,
        process_hashtags, sample_video_timestamps, sanitized_name, PreparedMedia,
    };
    use std::path::PathBuf;

    #[test]
    fn cover_reply_root_marks_unpublished_album_media_as_published() {
        let mut published = vec![Vec::new(), vec![202], Vec::new()];

        link_unpublished_media_to_root(&mut published, &[0, 2], 101);

        assert_eq!(published, vec![vec![101], vec![202], vec![101]]);
    }

    #[test]
    fn cover_reply_associates_every_non_video_item_in_the_batch() {
        let media = ["image", "video", "image", "image"]
            .into_iter()
            .enumerate()
            .map(|(index, media_type)| PreparedMedia {
                message_id: index as i32,
                original_path: PathBuf::new(),
                processed_path: PathBuf::new(),
                file_name: String::new(),
                media_type: media_type.into(),
                caption: String::new(),
                checksum: None,
                checksum_algorithm: None,
            })
            .collect::<Vec<_>>();

        assert_eq!(
            cover_reply_media_indices(&media, "cover_reply"),
            vec![0, 2, 3]
        );
        assert!(cover_reply_media_indices(&media, "album").is_empty());
    }

    #[test]
    fn file_names_cannot_escape_the_media_directory() {
        assert_eq!(sanitized_name("../folder/video.mp4"), "_folder_video.mp4");
        assert_eq!(sanitized_name("  "), "media.bin");
    }

    #[test]
    fn video_cover_samples_are_segment_midpoints() {
        let samples = sample_video_timestamps(600.0, 6);
        assert_eq!(samples, vec![50.0, 150.0, 250.0, 350.0, 450.0, 550.0]);
        assert!(samples.windows(2).all(|pair| pair[1] > pair[0]));
    }

    #[test]
    fn video_cover_samples_handle_empty_and_short_videos() {
        assert!(sample_video_timestamps(0.0, 4).is_empty());
        assert!(sample_video_timestamps(60.0, 0).is_empty());
        let samples = sample_video_timestamps(1.0, 4);
        assert_eq!(samples.len(), 4);
        assert!(samples.iter().all(|value| *value >= 0.0 && *value < 1.0));
    }

    #[test]
    fn hashtags_are_preserved_by_default() {
        assert_eq!(
            process_hashtags("标题 #xxx #1ddd", "preserve"),
            "标题 #xxx #1ddd"
        );
    }

    #[test]
    fn hashtags_can_be_removed_or_selected() {
        assert_eq!(process_hashtags("标题 #xxx #1ddd", "remove"), "标题");
        assert_eq!(process_hashtags("标题 #xxx #1ddd", "only"), "#xxx #1ddd");
    }

    #[test]
    fn hashtag_normalize_keeps_valid_tag_tokens() {
        assert_eq!(
            process_hashtags("标题 ##xxx #1ddd", "normalize"),
            "标题 #xxx #1ddd"
        );
    }

    #[test]
    fn cover_layouts_have_stable_canvas_sizes() {
        assert_eq!(cover_canvas_size("landscape"), Some((1280, 720)));
        assert_eq!(cover_canvas_size("square"), Some((1080, 1080)));
        assert_eq!(cover_canvas_size("portrait"), Some((720, 1280)));
        assert_eq!(cover_canvas_size("original"), None);
    }
}
