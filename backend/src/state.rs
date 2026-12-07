use std::{collections::HashMap, sync::Arc};

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::{cache::TaskCache, config::Config};

#[derive(Debug, Clone, Serialize)]
pub struct EmailLog {
    pub challenge_id: Uuid,
    pub email: String,
    pub code: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<Config>,

    pub email_logs: Arc<Mutex<HashMap<Uuid, EmailLog>>>,
    pub(crate) task_cache: Arc<Mutex<TaskCache>>,
}

impl AppState {
    pub fn new(db: PgPool, config: Config) -> Self {
        Self {
            db,
            config: Arc::new(config),
            email_logs: Arc::new(Mutex::new(HashMap::new())),
            task_cache: Arc::new(Mutex::new(TaskCache::default())),
        }
    }
}
