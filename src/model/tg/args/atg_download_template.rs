use crate::model::prelude::*;
use serde::{Deserialize, Serialize};
use validator::Validate;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TgCaptionReplacement {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TgTemplateRules {
    pub version: u8,
    pub download_mode: String,
    pub group_mode: String,
    pub keyword_scope: String,
    pub include_album_siblings: bool,
    pub exclude_keywords: Vec<String>,
    pub min_size_mb: u32,
    pub max_size_mb: u32,
    pub filename_mode: String,
    pub filename_template: String,
    pub video_mode: String,
    pub video_width: u32,
    pub video_crf: u8,
    pub image_format: String,
    pub image_quality: u8,
    pub image_max_width: u32,
    pub checksum: String,
    pub caption_mode: String,
    pub caption_template: String,
    pub caption_replacements: Vec<TgCaptionReplacement>,
    /// How hashtags in rendered captions are handled. `preserve` keeps source text unchanged.
    pub hashtag_mode: String,
    pub cover_source: String,
    /// Cover canvas layout. Non-original layouts letterbox media without cropping.
    pub cover_layout: String,
    pub cover_count: u8,
    pub publish_mode: String,
    pub video_send_mode: String,
    pub image_send_mode: String,
    pub bot_api_url: String,
    pub send_interval_secs: u16,
    pub retry_limit: u8,
    pub backfill_mode: String,
    pub backfill_date: Option<String>,
    pub checksum_mode: String,
    /// Append a harmless marker to the processed copy so its content hash changes.
    /// The original downloaded file is never modified.
    pub checksum_rewrite: bool,
    pub cleanup_local_files: bool,
    #[serde(default, with = "option_string_or_i64")]
    pub keyword_library_id: Option<i64>,
    pub block_links: bool,
}

impl Default for TgTemplateRules {
    fn default() -> Self {
        Self {
            version: 1,
            download_mode: "both".into(),
            group_mode: "auto".into(),
            keyword_scope: "group".into(),
            include_album_siblings: true,
            exclude_keywords: Vec::new(),
            min_size_mb: 0,
            max_size_mb: 0,
            filename_mode: "original".into(),
            filename_template: "{date}_{index}_{original_filename}".into(),
            video_mode: "original".into(),
            video_width: 0,
            video_crf: 23,
            image_format: "original".into(),
            image_quality: 90,
            image_max_width: 0,
            checksum: "sha256".into(),
            caption_mode: "original".into(),
            caption_template: "{original_caption}".into(),
            caption_replacements: Vec::new(),
            hashtag_mode: "preserve".into(),
            cover_source: "auto".into(),
            cover_layout: "landscape".into(),
            cover_count: 4,
            publish_mode: "none".into(),
            video_send_mode: "video".into(),
            image_send_mode: "photo".into(),
            bot_api_url: "https://api.telegram.org".into(),
            send_interval_secs: 1,
            retry_limit: 3,
            backfill_mode: "count".into(),
            backfill_date: None,
            checksum_mode: "none".into(),
            checksum_rewrite: false,
            cleanup_local_files: false,
            keyword_library_id: None,
            block_links: false,
        }
    }
}

impl TgTemplateRules {
    pub fn validate_rules(&self) -> std::result::Result<(), String> {
        let choices: [(&str, &str, &[&str]); 14] = [
            (
                "download_mode",
                &self.download_mode,
                &["history", "monitor", "both"],
            ),
            (
                "group_mode",
                &self.group_mode,
                &["auto", "album", "message"],
            ),
            ("keyword_scope", &self.keyword_scope, &["group", "message"]),
            (
                "filename_mode",
                &self.filename_mode,
                &["original", "template"],
            ),
            (
                "video_mode",
                &self.video_mode,
                &["original", "remux", "transcode"],
            ),
            (
                "image_format",
                &self.image_format,
                &["original", "jpg", "png", "webp"],
            ),
            ("checksum", &self.checksum, &["none", "md5", "sha256"]),
            (
                "caption_mode",
                &self.caption_mode,
                &["original", "template"],
            ),
            (
                "hashtag_mode",
                &self.hashtag_mode,
                &["preserve", "remove", "only", "normalize"],
            ),
            (
                "cover_source",
                &self.cover_source,
                &["original", "video", "auto", "none"],
            ),
            (
                "cover_layout",
                &self.cover_layout,
                &["landscape", "square", "portrait", "original"],
            ),
            (
                "publish_mode",
                &self.publish_mode,
                &["none", "album", "individual", "cover_reply", "text_reply"],
            ),
            (
                "video_send_mode",
                &self.video_send_mode,
                &["video", "document"],
            ),
            (
                "image_send_mode",
                &self.image_send_mode,
                &["photo", "document"],
            ),
        ];
        for (field, value, allowed) in choices {
            if !allowed.contains(&value) {
                return Err(format!("模板设置 {field} 的值无效"));
            }
        }
        if self.version != 1 {
            return Err("暂不支持该模板规则版本".into());
        }
        if !["count", "all", "date"].contains(&self.backfill_mode.as_str()) {
            return Err("模板回溯模式无效".into());
        }
        if !["record", "none", "md5", "sha256"].contains(&self.checksum_mode.as_str()) {
            return Err("模板校验和模式无效".into());
        }
        if self.backfill_mode == "date"
            && self
                .backfill_date
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            return Err("按日期回溯时必须填写开始日期".into());
        }
        if self.min_size_mb > 102400 || self.max_size_mb > 102400 {
            return Err("文件大小范围最多为 102400 MB".into());
        }
        if self.max_size_mb > 0 && self.max_size_mb < self.min_size_mb {
            return Err("最大文件大小必须大于等于最小文件大小".into());
        }
        if self.video_width > 7680 || self.image_max_width > 7680 {
            return Err("媒体宽度最多为 7680 像素".into());
        }
        if self.video_crf > 51 || !(1..=100).contains(&self.image_quality) {
            return Err("视频质量或图片质量参数超出范围".into());
        }
        if !(1..=12).contains(&self.cover_count)
            || self.send_interval_secs > 3600
            || self.retry_limit > 20
        {
            return Err("封面数量、发送间隔或重试次数超出范围".into());
        }
        if self.filename_mode == "template" && self.filename_template.trim().is_empty() {
            return Err("文件名模板不能为空".into());
        }
        if self.caption_mode == "template" && self.caption_template.trim().is_empty() {
            return Err("标题模板不能为空".into());
        }
        if !self.bot_api_url.starts_with("http://") && !self.bot_api_url.starts_with("https://") {
            return Err("Bot API 地址必须以 http:// 或 https:// 开头".into());
        }
        if self.exclude_keywords.len() > 100 || self.caption_replacements.len() > 100 {
            return Err("模板关键词或替换规则过多".into());
        }
        if self
            .exclude_keywords
            .iter()
            .any(|value| value.chars().count() > 100)
        {
            return Err("单个排除关键词最多 100 个字符".into());
        }
        if self
            .caption_replacements
            .iter()
            .any(|item| item.from.chars().count() > 256 || item.to.chars().count() > 256)
        {
            return Err("标题替换内容最多 256 个字符".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TgDownloadTemplate {
    #[serde(with = "i64_to_string")]
    pub id: i64,
    pub name: String,
    pub remark: Option<String>,
    pub initial_limit: u16,
    pub order: String,
    pub media_types: Vec<String>,
    pub caption_keywords: Vec<String>,
    pub rules: TgTemplateRules,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Validate)]
pub struct TgDownloadTemplateSave {
    #[serde(default, with = "option_string_or_i64")]
    pub id: Option<i64>,
    #[validate(length(min = 1, max = 80))]
    pub name: String,
    #[validate(length(max = 255))]
    pub remark: Option<String>,
    #[validate(range(min = 1, max = 5000))]
    pub initial_limit: u16,
    #[validate(length(min = 3, max = 4))]
    pub order: String,
    pub media_types: Vec<String>,
    pub caption_keywords: Vec<String>,
    #[serde(default)]
    pub rules: TgTemplateRules,
}

#[derive(Debug, Clone, Deserialize, Validate)]
pub struct TgDownloadTemplateId {
    #[serde(with = "i64_to_string")]
    pub id: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TgDownloadTemplateList {
    pub list: Vec<TgDownloadTemplate>,
}
