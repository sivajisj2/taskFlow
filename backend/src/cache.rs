use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use uuid::Uuid;

use crate::models::TaskResponse;

pub(crate) const TASK_CACHE_TTL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct TaskCache {
    entries: HashMap<Uuid, (Instant, Vec<TaskResponse>)>,
}

impl TaskCache {
    pub fn get(&mut self, user: Uuid, now: Instant) -> Option<Vec<TaskResponse>> {
        self.entries.retain(|_, (expires_at, _)| *expires_at > now);
        self.entries.get(&user).map(|(_, tasks)| tasks.clone())
    }

    pub fn insert(&mut self, user: Uuid, tasks: Vec<TaskResponse>, now: Instant) {
        self.entries.insert(user, (now + TASK_CACHE_TTL, tasks));
    }

    pub fn invalidate(&mut self, user: Uuid) {
        self.entries.remove(&user);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires_at_ttl_and_keys_by_user() {
        let mut cache = TaskCache::default();
        let user = Uuid::new_v4();
        let now = Instant::now();
        cache.insert(user, vec![], now);
        assert!(cache.get(Uuid::new_v4(), now).is_none());
        assert!(cache
            .get(user, now + TASK_CACHE_TTL - Duration::from_millis(1))
            .is_some());
        assert!(cache.get(user, now + TASK_CACHE_TTL).is_none());
    }
}
