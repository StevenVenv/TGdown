// src/cache/memory.rs
use crate::common::error::Result;
use crate::model::prelude::ListData;
use crate::model::sys::args::acache::CacheItem;
use dashmap::DashMap;
use ordered_float::OrderedFloat;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{Notify, RwLock};
use tokio::time::interval;

#[derive(Debug, Clone)]
struct MemoryItem {
    value: String,
    expire_time: Option<u64>,
    #[allow(dead_code)]
    created_at: u64,
}

impl MemoryItem {
    fn new(value: String, ttl_seconds: Option<i32>) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let expire_time = ttl_seconds.map(|ttl| now + ttl as u64);

        Self {
            value,
            expire_time,
            created_at: now,
        }
    }

    fn is_expired(&self) -> bool {
        if let Some(expire_time) = self.expire_time {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs();
            now >= expire_time
        } else {
            false
        }
    }

    fn ttl(&self) -> i64 {
        if let Some(expire_time) = self.expire_time {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs();
            if now >= expire_time {
                -2 // 已过期
            } else {
                (expire_time - now) as i64
            }
        } else {
            -1 // 永不过期
        }
    }
}

#[derive(Debug, Default, Clone)]
struct SortedSet {
    by_score: BTreeMap<OrderedFloat<f64>, BTreeSet<String>>,
    by_member: HashMap<String, OrderedFloat<f64>>,
}

impl SortedSet {
    // Job timestamps are shared. Moving a job must not remove its peers.
    fn remove_from_score(&mut self, score: OrderedFloat<f64>, member: &str) {
        if let Some(bucket) = self.by_score.get_mut(&score) {
            bucket.remove(member);
            if bucket.is_empty() {
                self.by_score.remove(&score);
            }
        }
    }

    fn insert(&mut self, member: String, score: OrderedFloat<f64>, count_changes: bool) -> i64 {
        let previous = self.by_member.get(&member).copied();
        if let Some(old) = previous {
            if old == score {
                return 0;
            }
            self.remove_from_score(old, &member);
        }
        self.by_member.insert(member.clone(), score);
        self.by_score.entry(score).or_default().insert(member);
        i64::from(previous.is_none() || count_changes)
    }
}

#[derive(Debug)]
pub struct MemoryCache {
    storage: Arc<DashMap<String, MemoryItem>>,
    namespace: Arc<RwLock<String>>,
    lists: Arc<DashMap<String, VecDeque<String>>>,
    list_changed: Arc<Notify>,
    sets: Arc<DashMap<String, DashMap<String, bool>>>,
    sorted_sets: Arc<DashMap<String, SortedSet>>,
}

impl MemoryCache {
    pub fn new(namespace: String) -> Self {
        let cache = Self {
            storage: Arc::new(DashMap::new()),
            namespace: Arc::new(RwLock::new(namespace)),
            lists: Arc::new(DashMap::new()),
            list_changed: Arc::new(Notify::new()),
            sets: Arc::new(DashMap::new()),
            sorted_sets: Arc::new(DashMap::new()),
        };

        // 启动清理任务
        cache.start_cleanup_task();
        cache
    }

    fn start_cleanup_task(&self) {
        let storage = Arc::clone(&self.storage);
        tokio::spawn(async move {
            let mut interval = interval(Duration::from_secs(60)); // 每分钟清理一次
            loop {
                interval.tick().await;
                storage.retain(|_, item| !item.is_expired());
            }
        });
    }

    async fn get_namespaced_key(&self, key: &str) -> String {
        let namespace = self.namespace.read().await;
        if namespace.is_empty() {
            key.to_string()
        } else {
            format!("{}:{}", namespace, key)
        }
    }

    pub async fn recycling(&self) {
        self.storage.retain(|_, item| !item.is_expired());
    }

    pub async fn set_string(&self, k: &str, v: &str) -> Result<String> {
        let key = self.get_namespaced_key(k).await;
        let item = MemoryItem::new(v.to_string(), None);
        self.storage.insert(key, item);
        Ok("OK".to_string())
    }

    pub async fn get_string(&self, k: &str) -> Result<String> {
        let key = self.get_namespaced_key(k).await;

        let (value, expired) = {
            match self.storage.get(&key) {
                Some(item) => (Some(item.value.clone()), item.is_expired()),
                None => (None, false),
            }
        };
        if expired {
            self.storage.remove(&key);
            return Err("Key not found or expired".into());
        }

        value.ok_or_else(|| "Key not found or expired".into())
    }

    pub async fn set_string_ex(&self, k: &str, v: &str, t: i32) -> Result<bool> {
        let key = self.get_namespaced_key(k).await;
        let item = MemoryItem::new(v.to_string(), Some(t));
        self.storage.insert(key, item);
        Ok(true)
    }

    pub async fn remove(&self, k: &str) -> Result<usize> {
        let key = self.get_namespaced_key(k).await;
        let mut removed = 0;

        if self.storage.remove(&key).is_some() {
            removed += 1;
        }
        if self.lists.remove(&key).is_some() {
            removed += 1;
        }
        if self.sets.remove(&key).is_some() {
            removed += 1;
        }
        if self.sorted_sets.remove(&key).is_some() {
            removed += 1;
        }

        Ok(removed)
    }

    pub async fn contains_key(&self, k: &str) -> bool {
        let key = self.get_namespaced_key(k).await;

        let expired = { self.storage.get(&key).map(|item| item.is_expired()) };

        match expired {
            Some(true) => {
                self.storage.remove(&key);
                false
            }
            Some(false) => true,
            None => {
                self.lists.contains_key(&key)
                    || self.sets.contains_key(&key)
                    || self.sorted_sets.contains_key(&key)
            }
        }
    }

    pub async fn ttl(&self, k: &str) -> Result<i64> {
        let key = self.get_namespaced_key(k).await;
        if let Some(item) = self.storage.get(&key) {
            Ok(item.ttl())
        } else {
            Ok(-2)
        }
    }

    pub async fn get_one_use(&self, k: &str) -> Result<String> {
        let key = self.get_namespaced_key(k).await;
        if let Some((_, item)) = self.storage.remove(&key) {
            if item.is_expired() {
                return Err("Key not found or expired".into());
            }
            Ok(item.value)
        } else {
            Err("Key not found or expired".into())
        }
    }

    pub async fn get_oneuse_value<T>(&self, k: &str) -> Result<T>
    where
        T: Serialize + for<'de> Deserialize<'de> + Clone,
    {
        let key = self.get_namespaced_key(k).await;
        if let Some((_, item)) = self.storage.remove(&key) {
            if item.is_expired() {
                return Err("Key not found or expired".into());
            }
            Ok(serde_json::from_str(&item.value)?)
        } else {
            Err("Key not found or expired".into())
        }
    }

    pub async fn get_all(&self) -> Result<Vec<(String, String)>> {
        let mut result = Vec::new();
        for entry in self.storage.iter() {
            if !entry.value().is_expired() {
                result.push((entry.key().clone(), entry.value().value.clone()));
            }
        }
        Ok(result)
    }

    pub async fn get_all_paginated(
        &self,
        page_num: u64,
        page_size: u64,
        search_key: Option<String>,
    ) -> Result<ListData<CacheItem>> {
        let mut items = Vec::new();

        // 1. 处理字符串类型数据
        for entry in self.storage.iter() {
            if entry.value().is_expired() {
                continue;
            }

            let key = entry.key();
            if let Some(ref search) = search_key {
                if !key.contains(search) {
                    continue;
                }
            }

            // 去除命名空间前缀显示
            let display_key = key.clone();

            items.push(CacheItem {
                key: display_key,
                value: entry.value().value.clone(),
                ttl: Some(entry.value().ttl()),
            });
        }

        // 2. 处理有序集合数据
        for entry in self.sorted_sets.iter() {
            let key = entry.key();
            if let Some(ref search) = search_key {
                if !key.contains(search) {
                    continue;
                }
            }

            let display_key = key.clone();

            let count = entry.value().by_member.len();
            items.push(CacheItem {
                key: display_key,
                value: format!("ZSET ({} members)", count),
                ttl: Some(-1), // 集合类型没有TTL
            });
        }

        // 3. 处理普通集合数据
        for entry in self.sets.iter() {
            let key = entry.key();
            if let Some(ref search) = search_key {
                if !key.contains(search) {
                    continue;
                }
            }

            let display_key = key.clone();

            let count = entry.value().len();
            items.push(CacheItem {
                key: display_key,
                value: format!("SET ({} members)", count),
                ttl: Some(-1),
            });
        }

        // 4. 处理列表数据
        for entry in self.lists.iter() {
            let key = entry.key();
            if let Some(ref search) = search_key {
                if !key.contains(search) {
                    continue;
                }
            }

            let display_key = key.clone();

            let count = entry.value().len();
            items.push(CacheItem {
                key: display_key,
                value: format!("LIST ({} items)", count),
                ttl: Some(-1),
            });
        }

        // 5. 排序和分页
        items.sort_by(|a, b| a.key.cmp(&b.key)); // 按键名排序

        let total = items.len() as u64;
        let start = ((page_num - 1) * page_size) as usize;
        let end = (start + page_size as usize).min(items.len());

        if start < items.len() {
            items = items[start..end].to_vec();
        } else {
            items.clear();
        }

        // 6. 修复分页信息
        let total_pages = total.div_ceil(page_size);

        Ok(ListData {
            list: items,
            total,
            total_pages,
            page_num,
        })
    }

    pub async fn get_value<T>(&self, k: &str) -> Result<T>
    where
        T: Serialize + for<'de> Deserialize<'de> + Clone,
    {
        let value_str = self.get_string(k).await?;
        Ok(serde_json::from_str(&value_str)?)
    }

    pub async fn set_value<T>(&self, k: &str, value: &T) -> Result<String>
    where
        T: Serialize + Sync,
    {
        let value_str = serde_json::to_string(value)?;
        self.set_string(k, &value_str).await
    }

    pub async fn set_value_ex<T>(&self, k: &str, value: &T, t: i32) -> Result<bool>
    where
        T: Serialize + Sync,
    {
        let value_str = serde_json::to_string(value)?;
        self.set_string_ex(k, &value_str, t).await
    }

    pub async fn with_namespace(&self, namespace: String) -> Self {
        Self {
            storage: Arc::clone(&self.storage),
            namespace: Arc::new(RwLock::new(namespace)),
            lists: Arc::clone(&self.lists),
            list_changed: Arc::clone(&self.list_changed),
            sets: Arc::clone(&self.sets),
            sorted_sets: Arc::clone(&self.sorted_sets),
        }
    }

    pub async fn set_namespace(&self, namespace: String) {
        *self.namespace.write().await = namespace;
    }

    pub async fn namespaced_key(&self, key: &str) -> String {
        self.get_namespaced_key(key).await
    }

    pub async fn namespaced_keys(&self, keys: Vec<String>) -> Vec<String> {
        let namespace = self.namespace.read().await;
        if namespace.is_empty() {
            keys
        } else {
            keys.into_iter()
                .map(|key| format!("{}:{}", namespace, key))
                .collect()
        }
    }

    pub async fn brpop(
        &self,
        keys: Vec<String>,
        timeout: usize,
    ) -> Result<Option<(String, String)>> {
        if keys.is_empty() {
            return Ok(None);
        }
        let namespaced = self.namespaced_keys(keys.clone()).await;
        let wait = async {
            loop {
                // Subscribe before checking: a push between the scan and await must wake us.
                let changed = self.list_changed.notified();
                for (key, name) in keys.iter().zip(&namespaced) {
                    if let Some(mut list) = self.lists.get_mut(name) {
                        if let Some(value) = list.pop_back() {
                            return (key.clone(), value);
                        }
                    }
                }
                changed.await;
            }
        };
        if timeout == 0 {
            return Ok(Some(wait.await));
        }
        Ok(
            tokio::time::timeout(Duration::from_secs(timeout as u64), wait)
                .await
                .ok(),
        )
    }

    pub async fn sadd(&self, key: &str, members: &[&str]) -> Result<i64> {
        let namespaced_key = self.get_namespaced_key(key).await;
        let set = self.sets.entry(namespaced_key).or_default();
        let mut added = 0;
        for member in members {
            if set.insert(member.to_string(), true).is_none() {
                added += 1;
            }
        }
        Ok(added)
    }

    pub async fn set_nx_ex<V>(&self, key: &str, value: V, ttl_in_seconds: usize) -> Result<bool>
    where
        V: ToString + Send + Sync,
    {
        let namespaced_key = self.get_namespaced_key(key).await;

        if self.lists.contains_key(&namespaced_key)
            || self.sets.contains_key(&namespaced_key)
            || self.sorted_sets.contains_key(&namespaced_key)
        {
            return Ok(false);
        }

        let item = MemoryItem::new(value.to_string(), Some(ttl_in_seconds as i32));
        use dashmap::mapref::entry::Entry;
        match self.storage.entry(namespaced_key) {
            Entry::Occupied(mut existing) if existing.get().is_expired() => {
                existing.insert(item);
            }
            Entry::Occupied(_) => return Ok(false),
            Entry::Vacant(empty) => {
                empty.insert(item);
            }
        }
        Ok(true)
    }

    pub async fn zrange(&self, key: &str, start: i64, stop: i64) -> Result<Vec<String>> {
        let namespaced_key = self.get_namespaced_key(key).await;
        if let Some(sorted_set) = self.sorted_sets.get(&namespaced_key) {
            let len = sorted_set.by_member.len() as i64;
            let start = if start < 0 {
                (len + start).max(0)
            } else {
                start
            };
            let stop = if stop < 0 {
                len + stop
            } else {
                stop.min(len - 1)
            };
            if start > stop {
                return Ok(Vec::new());
            }
            let result = sorted_set
                .by_score
                .values()
                .flatten()
                .skip(start as usize)
                .take((stop - start + 1) as usize)
                .cloned()
                .collect();
            Ok(result)
        } else {
            Ok(Vec::new())
        }
    }

    pub async fn zrangebyscore_limit(
        &self,
        key: &str,
        min_score: f64,
        max_score: f64,
        offset: isize,
        count: isize,
    ) -> Result<Vec<String>> {
        let namespaced_key = self.get_namespaced_key(key).await;
        if let Some(sorted_set) = self.sorted_sets.get(&namespaced_key) {
            if min_score > max_score || offset < 0 {
                return Ok(Vec::new());
            }
            let result = sorted_set
                .by_score
                .range(OrderedFloat(min_score)..=OrderedFloat(max_score))
                .flat_map(|(_, bucket)| bucket)
                .skip(offset as usize)
                .take(count as usize)
                .cloned()
                .collect();
            Ok(result)
        } else {
            Ok(Vec::new())
        }
    }

    pub async fn zadd<V, S>(&self, key: &str, value: V, score: S) -> Result<i64>
    where
        V: ToString + Send + Sync,
        S: Into<f64> + Send + Sync,
    {
        let namespaced_key = self.get_namespaced_key(key).await;
        let mut entry = self.sorted_sets.entry(namespaced_key).or_default();
        Ok(entry.insert(value.to_string(), OrderedFloat(score.into()), false))
    }

    pub async fn zrem<V>(&self, key: &str, value: V) -> Result<bool>
    where
        V: ToString + Send + Sync,
    {
        let namespaced_key = self.get_namespaced_key(key).await;
        if let Some(mut sorted_set) = self.sorted_sets.get_mut(&namespaced_key) {
            let value_str = value.to_string();
            if let Some(score) = sorted_set.by_member.remove(&value_str) {
                sorted_set.remove_from_score(score, &value_str);
                Ok(true)
            } else {
                Ok(false)
            }
        } else {
            Ok(false)
        }
    }

    pub async fn lpush<V>(&self, key: &str, value: V) -> Result<i64>
    where
        V: ToString + Send + Sync,
    {
        let namespaced_key = self.get_namespaced_key(key).await;
        let mut list = self.lists.entry(namespaced_key).or_default();
        list.push_front(value.to_string());
        let len = list.len() as i64;
        drop(list);
        // Listeners can be waiting on disjoint queues or namespaces.
        self.list_changed.notify_waiters();
        Ok(len)
    }

    pub async fn zadd_ch<V, S>(&self, key: &str, value: V, score: S) -> Result<i64>
    where
        V: ToString + Send + Sync,
        S: Into<f64> + Send + Sync,
    {
        let namespaced_key = self.get_namespaced_key(key).await;
        let mut entry = self.sorted_sets.entry(namespaced_key).or_default();
        Ok(entry.insert(value.to_string(), OrderedFloat(score.into()), true))
    }
}

impl Clone for MemoryCache {
    fn clone(&self) -> Self {
        Self {
            storage: Arc::clone(&self.storage),
            namespace: Arc::clone(&self.namespace),
            lists: Arc::clone(&self.lists),
            list_changed: Arc::clone(&self.list_changed),
            sets: Arc::clone(&self.sets),
            sorted_sets: Arc::clone(&self.sorted_sets),
        }
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    use tokio::time::{timeout, Instant};

    #[tokio::test]
    async fn expired_unique_key_can_be_claimed_before_background_cleanup() {
        let cache = MemoryCache::new(String::new());
        cache.set_string_ex("unique", "old", 0).await.unwrap();
        assert!(cache.set_nx_ex("unique", "new", 60).await.unwrap());
        assert!(!cache.set_nx_ex("unique", "duplicate", 60).await.unwrap());
        assert_eq!(cache.get_string("unique").await.unwrap(), "new");
    }

    #[tokio::test]
    async fn empty_pop_waits_for_its_timeout() {
        let cache = MemoryCache::new(String::new());
        let start = Instant::now();
        assert_eq!(cache.brpop(vec!["jobs".into()], 1).await.unwrap(), None);
        assert!(start.elapsed() >= Duration::from_millis(950));
    }

    #[tokio::test]
    async fn blocked_consumers_share_wakeups_but_not_namespaces_or_messages() {
        let cache = MemoryCache::new("main".into());
        let other = cache.with_namespace("other".into()).await;
        let listen = |client: MemoryCache, key: &'static str| {
            tokio::spawn(async move { client.brpop(vec![key.into()], 0).await.unwrap().unwrap().1 })
        };
        let first = listen(cache.clone(), "jobs");
        let second = listen(cache.clone(), "jobs");
        let different = listen(cache.clone(), "other-jobs");
        let isolated = listen(other.clone(), "jobs");
        tokio::task::yield_now().await;
        assert!(!first.is_finished() && !second.is_finished());
        cache.lpush("jobs", "a").await.unwrap();
        cache.lpush("jobs", "b").await.unwrap();
        timeout(Duration::from_secs(2), async {
            let mut values = [first.await.unwrap(), second.await.unwrap()];
            values.sort();
            assert_eq!(values, ["a", "b"]);
            assert!(!isolated.is_finished() && !different.is_finished());
            other.lpush("jobs", "c").await.unwrap();
            cache.lpush("other-jobs", "d").await.unwrap();
            assert_eq!(isolated.await.unwrap(), "c");
            assert_eq!(different.await.unwrap(), "d");
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn pop_respects_queue_priority_and_fifo() {
        let cache = MemoryCache::new("main".into());
        cache.lpush("normal", 1).await.unwrap();
        cache.lpush("urgent", 2).await.unwrap();
        cache.lpush("urgent", 3).await.unwrap();
        for (key, value) in [("urgent", "2"), ("urgent", "3"), ("normal", "1")] {
            let job = cache
                .brpop(vec!["urgent".into(), "normal".into()], 1)
                .await
                .unwrap();
            assert_eq!(job, Some((key.into(), value.into())));
        }
    }

    #[tokio::test]
    async fn periodic_jobs_can_share_a_second_and_reschedule_independently() {
        let cache = MemoryCache::new(String::new());
        for job in ["c", "a", "b"] {
            assert_eq!(cache.zadd("schedule", job, 10).await.unwrap(), 1);
        }
        assert_eq!(
            cache.zrange("schedule", 0, -1).await.unwrap(),
            ["a", "b", "c"]
        );
        assert_eq!(
            cache
                .zrangebyscore_limit("schedule", 10., 10., 1, 1)
                .await
                .unwrap(),
            ["b"]
        );
        assert_eq!(cache.zadd_ch("schedule", "a", 20).await.unwrap(), 1);
        assert_eq!(cache.zadd_ch("schedule", "a", 20).await.unwrap(), 0);
        assert_eq!(cache.zadd("schedule", "b", 20).await.unwrap(), 0);
        assert!(cache.zrem("schedule", "a").await.unwrap());
        assert_eq!(cache.zrange("schedule", -2, -1).await.unwrap(), ["c", "b"]);
        assert!(cache.zrange("schedule", 2, 0).await.unwrap().is_empty());
        assert!(cache.zrem("schedule", "b").await.unwrap());
        assert!(cache.zrem("schedule", "c").await.unwrap());
        assert!(cache.zrange("schedule", 0, -1).await.unwrap().is_empty());
    }
}
