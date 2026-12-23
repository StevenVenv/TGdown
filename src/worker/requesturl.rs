use crate::common::error::Result;
use crate::model::sys::model::{
    msys_job::SysJobModel,
    msys_job_log::{JobLogAdd, SysJobLogModel},
};
use crate::worker::common::{Worker, WorkerOpts};
use crate::worker::AppWorker;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tracing::info;

fn log_message(mut text: String, truncated: bool) -> String {
    if truncated || text.len() > 2048 {
        let mut end = text.len().min(2000);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str(" ...数据太长，不记录完整内容。");
    }
    text
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct RequestUrlMsg {
    pub url: String,
    pub job_id: i64,
    pub task_type: String,
    pub job_name: String,
    pub job_group: String,
}

#[derive(Clone)]
pub struct RequestUrlWorker {}

impl AppWorker<RequestUrlMsg> for RequestUrlWorker {
    fn new() -> Self {
        Self {}
    }
}
#[async_trait]
impl Worker<RequestUrlMsg> for RequestUrlWorker {
    fn opts() -> WorkerOpts<RequestUrlMsg, Self> {
        WorkerOpts::new().queue("default")
    }

    async fn perform(&self, arg: RequestUrlMsg) -> Result<()> {
        info!("request url: {}", arg.url);
        let url = arg.url;
        let resp = async {
            let response = reqwest::get(url.as_str()).await?;
            crate::common::response_text::read_prefix(response, 8192).await
        };
        let resp = tokio::time::timeout(std::time::Duration::from_secs(30), resp).await;
        let runcount = SysJobModel::updata_run_count(arg.job_id).await.unwrap_or(0);
        let mut jog_add = JobLogAdd {
            job_id: arg.job_id,
            run_count: runcount,
            ..Default::default()
        };
        let (status, message) = match resp {
            Ok(Ok((text, truncated))) => ("Sucess", log_message(text, truncated)),
            Ok(Err(err)) => ("Failed", log_message(format!("{err}"), false)),
            Err(_) => ("Failed", "请求超时".into()),
        };
        jog_add.job_message = Some(message);
        jog_add.status = status.into();
        let _ = SysJobLogModel::add(jog_add).await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::log_message;

    #[test]
    fn long_job_output_keeps_complete_utf8_characters() {
        let text = log_message("测".repeat(1000), false);
        assert_eq!(text.matches('测').count(), 666);
        assert!(text.len() <= 2048);
        assert!(text.ends_with("不记录完整内容。"));
    }
}
