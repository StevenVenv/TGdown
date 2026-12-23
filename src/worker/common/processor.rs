use super::Result;
use super::{periodic::PeriodicJob, Job, Scheduled, UnitOfWork, Worker, WorkerRef};
use crate::cache::{Cache, CacheManager};
use chrono::{DateTime, Duration, Utc};
use futures::FutureExt;
use std::collections::BTreeMap;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use tokio::select;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error};
#[derive(Clone, Eq, PartialEq, Debug)]
pub enum WorkFetcher {
    NoWorkFound,
    Done,
}

#[derive(Clone)]
pub struct Processor {
    queues: Vec<String>,
    periodic_jobs: Vec<PeriodicJob>,
    workers: BTreeMap<String, Arc<WorkerRef>>,
    cancellation_token: CancellationToken,
    num_workers: u16,
}

impl Processor {
    pub fn new(queues: Vec<String>, num_workers: u16) -> Self {
        Self {
            workers: BTreeMap::new(),
            periodic_jobs: vec![],
            queues: queues
                .iter()
                .map(|queue| format!("queue:{queue}"))
                .collect(),
            cancellation_token: CancellationToken::new(),
            num_workers,
        }
    }

    async fn fetch(&self, cache: &Cache) -> Result<Option<UnitOfWork>> {
        let response: Option<(String, String)> = cache.brpop(self.queues.clone(), 2).await?;

        if let Some((queue, job_raw)) = response {
            let job: Job = serde_json::from_str(&job_raw)?;
            debug!(queue, class = %job.class, jid = job.jid, "Got job from queue");
            return Ok(Some(UnitOfWork { queue, job }));
        }

        Ok(None)
    }

    pub async fn process_one(&mut self) -> Result<()> {
        loop {
            if self.cancellation_token.is_cancelled() {
                return Ok(());
            }

            if let WorkFetcher::NoWorkFound = self.process_one_tick_once().await? {
                continue;
            }

            return Ok(());
        }
    }

    pub async fn process_one_tick_once(&mut self) -> Result<WorkFetcher> {
        let cache = CacheManager::instance().await;
        self.process_tick(&cache).await
    }

    async fn process_tick(&self, cache: &Cache) -> Result<WorkFetcher> {
        let Some(mut work) = self.fetch(cache).await? else {
            tokio::task::yield_now().await;
            return Ok(WorkFetcher::NoWorkFound);
        };

        if let Some(worker) = self.workers.get(&work.job.class) {
            let mut job = work.job;
            // A panic must not permanently take down the only consumer. The job may
            // already have caused side effects, so don't automatically replay it.
            match AssertUnwindSafe(worker.call(job.args.clone()))
                .catch_unwind()
                .await
            {
                Ok(Ok(())) => {}
                Err(_) => {
                    error!(class = %job.class, queue = %job.queue, jid = job.jid, "Worker panicked; skipping automatic retry")
                }
                Ok(Err(err)) => {
                    job.error_message = Some(format!("{:?}", err));
                    let retry_count = job.retry_count.unwrap_or(0).saturating_add(1);
                    if job.retry_count.is_some() {
                        job.retried_at = Some(Utc::now().timestamp() as f64);
                    } else {
                        job.failed_at = Some(Utc::now().timestamp() as f64);
                    }
                    job.retry_count = Some(retry_count);

                    let max = worker.max_retries();
                    if !job.retry || retry_count > max {
                        error!({
                        "status" = "fail",
                        "class"  = &job.class,
                        "queue"  = &job.queue,
                        "jid"    = &job.jid,
                        "err"    = &job.error_message
                    }, "Retries disabled or exhausted; will not reschedule job");
                    } else {
                        let at = Self::calc_next_retry_at(retry_count);
                        Self::schedule_retry(cache, &job, at).await?;
                    }
                }
            }
        } else {
            error!({
            "status" = "fail",
            "class"  = &work.job.class,
            "queue"  = &work.job.queue,
            "jid"    = &work.job.jid
        }, "Worker not found, re-enqueue immediately");
            work.reenqueue().await?;
        }

        Ok(WorkFetcher::Done)
    }
    fn calc_next_retry_at(retry_count: usize) -> chrono::DateTime<Utc> {
        let exp = retry_count.min(10) as u32;
        let delay_secs = (1_i64 << exp) * 5;
        let delay_secs = delay_secs.min(3600);
        Utc::now() + Duration::seconds(delay_secs)
    }

    async fn schedule_retry(cache: &Cache, job: &Job, at: DateTime<Utc>) -> Result<()> {
        let payload = serde_json::to_string(job)?;
        // Scheduled::enqueue_jobs polls all sorted sets in Unix seconds.
        let score = at.timestamp() as f64;

        cache.zadd("retry", payload, score).await?;
        Ok(())
    }
    pub fn register<
        Args: Sync + Send + for<'de> serde::Deserialize<'de> + 'static,
        W: Worker<Args> + 'static,
    >(
        &mut self,
        worker: W,
    ) {
        self.workers
            .insert(W::class_name(), Arc::new(WorkerRef::wrap(Arc::new(worker))));
    }

    pub fn get_cancellation_token(&self) -> CancellationToken {
        self.cancellation_token.clone()
    }

    pub(crate) async fn register_periodic(&mut self, periodic_job: PeriodicJob) -> Result<()> {
        self.periodic_jobs.push(periodic_job.clone());

        periodic_job.insert().await?;

        Ok(())
    }

    pub async fn run(self) {
        let mut join_set: JoinSet<()> = JoinSet::new();
        for i in 0..self.num_workers {
            join_set.spawn({
                let mut processor = self.clone();
                let cancellation_token = self.cancellation_token.clone();

                async move {
                    loop {
                        if let Err(err) = processor.process_one().await {
                            error!("Error leaked out the bottom: {:?}", err);
                            // A disconnected cache can fail immediately. Avoid a busy loop.
                            select! {
                                _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {}
                                _ = cancellation_token.cancelled() => break,
                            }
                        }

                        if cancellation_token.is_cancelled() {
                            break;
                        }
                    }

                    debug!("Broke out of loop for worker {}", i);
                }
            });
        }

        join_set.spawn({
            let cancellation_token = self.cancellation_token.clone();
            async move {
                let sched = Scheduled::default();
                let sorted_sets = vec!["retry".to_string(), "schedule".to_string()];

                loop {
                    select! {
                        _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {}
                        _ = cancellation_token.cancelled() => {
                            break;
                        }
                    }

                    if let Err(err) = sched.enqueue_jobs(chrono::Utc::now(), &sorted_sets).await {
                        error!("Error in scheduled poller routine: {:?}", err);
                    }
                }

                debug!("Broke out of loop for retry and scheduled");
            }
        });

        join_set.spawn({
            let cancellation_token = self.cancellation_token.clone();
            async move {
                let sched = Scheduled::default();

                loop {
                    select! {
                        _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
                        _ = cancellation_token.cancelled() => {
                            break;
                        }
                    }

                    if let Err(err) = sched.enqueue_periodic_jobs(chrono::Utc::now()).await {
                        error!("Error in periodic job poller routine: {}", err);
                    }
                }

                debug!("Broke out of loop for periodic");
            }
        });

        while let Some(result) = join_set.join_next().await {
            if let Err(err) = result {
                error!("Processor had a spawned task return an error: {}", err);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::memory::MemoryCache;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestWorker(Arc<AtomicUsize>);

    #[async_trait::async_trait]
    impl Worker<String> for TestWorker {
        async fn perform(&self, arg: String) -> Result<()> {
            match arg.as_str() {
                "panic" => panic!("test worker stopped mid-job"),
                "fail" => return Err("test failure".into()),
                _ => self.0.fetch_add(1, Ordering::Relaxed),
            };
            Ok(())
        }
    }

    #[tokio::test]
    async fn single_consumer_survives_panic_and_only_retries_eligible_jobs_in_seconds() {
        let cache = Cache::Memory(MemoryCache::new(String::new()));
        let mut processor = Processor::new(vec!["default".into()], 1);
        let completed = Arc::new(AtomicUsize::new(0));
        processor.register(TestWorker(completed.clone()));
        let start = Utc::now().timestamp();
        for (jid, arg, retry) in [
            (1, "panic", true),
            (2, "fail", false),
            (3, "fail", true),
            (4, "ok", true),
        ] {
            let job = serde_json::json!({
                "queue":"default", "args":[arg], "retry":retry, "class":TestWorker::class_name(),
                "jid":jid, "created_at":start,
            });
            cache
                .lpush("queue:default", serde_json::to_string(&job).unwrap())
                .await
                .unwrap();
            assert_eq!(
                processor.process_tick(&cache).await.unwrap(),
                WorkFetcher::Done
            );
        }
        assert_eq!(completed.load(Ordering::Relaxed), 1);
        let all = cache.zrange("retry", 0, -1).await.unwrap();
        assert_eq!(all.len(), 1);
        let job: Job = serde_json::from_str(&all[0]).unwrap();
        assert_eq!((job.jid, job.retry_count), (3, Some(1)));
        let due = cache
            .zrangebyscore_limit(
                "retry",
                (start + 10) as f64,
                (Utc::now().timestamp() + 10) as f64,
                0,
                100,
            )
            .await
            .unwrap();
        assert_eq!(due, all);
    }
}
