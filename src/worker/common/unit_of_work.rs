use super::Job;
use crate::cache::{Cache, CacheManager};
use crate::common::error::Result;
use rand::RngExt;
use sha2::{Digest, Sha256};

#[derive(Debug)]
pub struct UnitOfWork {
    pub queue: String,
    pub job: Job,
}

impl UnitOfWork {
    #[must_use]
    pub fn from_job(job: Job) -> Self {
        Self {
            queue: format!("queue:{}", &job.queue),
            job,
        }
    }

    pub fn from_job_string(job_str: String) -> Result<Self> {
        let job: Job = serde_json::from_str(&job_str)?;
        Ok(Self::from_job(job))
    }

    pub async fn enqueue(&self) -> Result<()> {
        self.enqueue_direct().await
    }

    pub async fn enqueue_direct(&self) -> Result<()> {
        let cache = CacheManager::instance().await;
        self.enqueue_using(&cache).await
    }

    async fn enqueue_using(&self, cache: &Cache) -> Result<()> {
        let mut job = self.job.clone();
        job.enqueued_at = Some(chrono::Utc::now().timestamp() as f64);
        if let Some(ref duration) = job.unique_for {
            let args_as_json_string: String = serde_json::to_string(&job.args)?;
            let digest = Sha256::digest(&args_as_json_string);
            let args_hash = digest
                .iter()
                .map(|b| format!("{:02x}", b))
                .collect::<String>();
            let redis_key = format!(
                "enqueue:unique:{}:{}:{}",
                &job.queue, &job.class, &args_hash
            );
            if !cache
                .set_nx_ex(&redis_key, "", duration.as_secs().max(1) as usize)
                .await?
            {
                tracing::warn!("Job unique_for dedup skipped: class={}", &job.class);
                return Ok(());
            }
        }

        cache.sadd("queues", &[job.queue.as_str()]).await?;

        let queue_key = &self.queue;
        let job_json = serde_json::to_string(&job)?;
        tracing::info!(
            "Enqueuing job: class={}, queue={}, jid={}",
            &job.class,
            queue_key,
            &job.jid
        );
        cache.lpush(queue_key, &job_json).await?;
        tracing::info!(
            "Job enqueued successfully: class={}, queue={}",
            &job.class,
            queue_key
        );
        Ok(())
    }

    pub async fn reenqueue(&mut self) -> Result<()> {
        if let Some(retry_count) = self.job.retry_count {
            let cache = CacheManager::instance().await;
            cache
                .zadd(
                    "retry",
                    serde_json::to_string(&self.job)?,
                    Self::retry_job_at(retry_count).timestamp() as f64,
                )
                .await?;
        }

        Ok(())
    }

    fn retry_job_at(count: usize) -> chrono::DateTime<chrono::Utc> {
        let seconds_to_delay = count.pow(4) + 15 + (rand::rng().random_range(0..30) * (count + 1));

        chrono::Utc::now() + chrono::Duration::seconds(seconds_to_delay as i64)
    }

    pub async fn schedule(&mut self, duration: std::time::Duration) -> Result<()> {
        let enqueue_at = chrono::Utc::now() + chrono::Duration::from_std(duration).unwrap();
        let cache = CacheManager::instance().await;
        cache
            .zadd(
                "schedule",
                serde_json::to_string(&self.job)?,
                enqueue_at.timestamp() as f64,
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::memory::MemoryCache;

    #[tokio::test]
    async fn unique_for_enqueues_first_job_only_and_allows_other_arguments() {
        let cache = Cache::Memory(MemoryCache::new(String::new()));
        let mut work = UnitOfWork::from_job_string(
            r#"{"queue":"default","args":[1],"retry":false,"class":"test","jid":1,"created_at":0}"#
                .into(),
        )
        .unwrap();
        work.job.unique_for = Some(std::time::Duration::from_secs(60));
        work.enqueue_using(&cache).await.unwrap();
        work.job.jid = 2;
        work.enqueue_using(&cache).await.unwrap();
        work.job.jid = 3;
        work.job.args = serde_json::json!([2]);
        work.enqueue_using(&cache).await.unwrap();
        for jid in [1, 3] {
            let (_, json) = cache
                .brpop(vec![work.queue.clone()], 1)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(UnitOfWork::from_job_string(json).unwrap().job.jid, jid);
        }
    }
}
