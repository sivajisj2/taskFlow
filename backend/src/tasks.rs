use std::{collections::HashSet, time::Instant};

use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    cache::TASK_CACHE_TTL,
    error::{ApiError, ApiJson, ApiResult},
    middleware::auth::{AdminUser, AuthUser},
    models::{TaskResponse, UserResponse},
    state::AppState,
};

const SELECT_TASKS: &str = "SELECT t.*, u.full_name AS assigned_to
    FROM tasks t LEFT JOIN users u ON t.assigned_to_id = u.id";
const TASK_ORDER: &str = "ORDER BY t.created_at, t.id";
const MAX_ASSIGNMENT_SIZE: usize = 100;

#[derive(Deserialize)]
pub struct CreateTask {
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    priority: Priority,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Priority {
    Low,
    #[default]
    Medium,
    High,
}

impl Priority {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

#[derive(Deserialize)]
pub struct AssignTasks {
    task_ids: Vec<Uuid>,
    assigned_to_id: Uuid,
}

#[derive(Serialize)]
pub struct TaskList {
    tasks: Vec<TaskResponse>,
}

#[derive(Serialize)]
pub struct MyTasks {
    tasks: Vec<TaskResponse>,
    cache: CacheStatus,
}

#[derive(Serialize)]
struct CacheStatus {
    hit: bool,
    ttl_seconds: u64,
}

pub async fn create(
    State(state): State<AppState>,
    AdminUser(admin_id): AdminUser,
    ApiJson(payload): ApiJson<CreateTask>,
) -> ApiResult<(StatusCode, Json<TaskResponse>)> {
    let title = payload.title.trim();
    if title.is_empty() || title.chars().count() > 200 || title.contains('\0') {
        return Err(ApiError::BadRequest(
            "Title must contain 1 to 200 characters without null bytes".into(),
        ));
    }
    let description = payload.description.trim();
    if description.chars().count() > 2_000 || description.contains('\0') {
        return Err(ApiError::BadRequest(
            "Description may contain up to 2000 characters without null bytes".into(),
        ));
    }

    let task = sqlx::query_as(
        "INSERT INTO tasks (id, title, description, priority, created_by_id)
         VALUES ($1, $2, $3, $4, $5) RETURNING *, NULL::text AS assigned_to",
    )
    .bind(Uuid::new_v4())
    .bind(title)
    .bind(description)
    .bind(payload.priority.as_str())
    .bind(admin_id)
    .fetch_one(&state.db)
    .await?;

    Ok((StatusCode::CREATED, Json(task)))
}

pub async fn list(State(state): State<AppState>, _: AdminUser) -> ApiResult<Json<TaskList>> {
    let tasks = sqlx::query_as(&format!("{SELECT_TASKS} {TASK_ORDER}"))
        .fetch_all(&state.db)
        .await?;
    Ok(Json(TaskList { tasks }))
}

pub async fn assignees(
    State(state): State<AppState>,
    _: AdminUser,
) -> ApiResult<Json<Vec<UserResponse>>> {
    let users = sqlx::query_as(
        "SELECT id, full_name, email, role FROM users WHERE role = 'staff' ORDER BY full_name, id",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(users))
}

pub async fn mine(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<MyTasks>> {
    // Assignment uses the same lock so a concurrent miss cannot insert stale rows.
    let mut cache = state.task_cache.lock().await;
    let (tasks, hit) = if let Some(tasks) = cache.get(user.id, Instant::now()) {
        (tasks, true)
    } else {
        let tasks: Vec<TaskResponse> = sqlx::query_as(&format!(
            "{SELECT_TASKS} WHERE t.assigned_to_id = $1 {TASK_ORDER}"
        ))
        .bind(user.id)
        .fetch_all(&state.db)
        .await?;
        cache.insert(user.id, tasks.clone(), Instant::now());
        (tasks, false)
    };

    Ok(Json(MyTasks {
        tasks,
        cache: CacheStatus {
            hit,
            ttl_seconds: TASK_CACHE_TTL.as_secs(),
        },
    }))
}

pub async fn assign(
    State(state): State<AppState>,
    _: AdminUser,
    ApiJson(payload): ApiJson<AssignTasks>,
) -> ApiResult<Json<TaskList>> {
    let task_ids = payload.task_ids;
    if task_ids.is_empty() || task_ids.len() > MAX_ASSIGNMENT_SIZE {
        return Err(ApiError::BadRequest(format!(
            "Supply 1 to {MAX_ASSIGNMENT_SIZE} task IDs"
        )));
    }
    if task_ids.iter().collect::<HashSet<_>>().len() != task_ids.len() {
        return Err(ApiError::BadRequest("Task IDs must be unique".into()));
    }

    let assignee = payload.assigned_to_id;
    let mut cache = state.task_cache.clone().lock_owned().await;
    let mut tx = state.db.begin().await?;
    let role: Option<String> = sqlx::query_scalar("SELECT role FROM users WHERE id = $1 FOR SHARE")
        .bind(assignee)
        .fetch_optional(&mut *tx)
        .await?;
    match role.as_deref() {
        None => return Err(ApiError::NotFound("Assignee was not found".into())),
        Some("staff") => {}
        _ => {
            return Err(ApiError::BadRequest(
                "Tasks can only be assigned to staff".into(),
            ))
        }
    }

    let previous_assignees: Vec<Option<Uuid>> = sqlx::query_scalar(
        "SELECT assigned_to_id FROM tasks WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(&task_ids)
    .fetch_all(&mut *tx)
    .await?;
    if previous_assignees.len() != task_ids.len() {
        return Err(ApiError::NotFound(
            "One or more tasks were not found".into(),
        ));
    }

    sqlx::query(
        "UPDATE tasks SET assigned_to_id = $1, updated_at = clock_timestamp()
         WHERE id = ANY($2) AND assigned_to_id IS DISTINCT FROM $1",
    )
    .bind(assignee)
    .bind(&task_ids)
    .execute(&mut *tx)
    .await?;

    let tasks = sqlx::query_as(&format!("{SELECT_TASKS} WHERE t.id = ANY($1) {TASK_ORDER}"))
        .bind(&task_ids)
        .fetch_all(&mut *tx)
        .await?;
    // Keep readers blocked until commit. Evict first so an ambiguous commit also clears entries.
    for user in previous_assignees.into_iter().flatten().chain([assignee]) {
        cache.invalidate(user);
    }
    // Finish the commit with the cache locked even if the request is cancelled.
    tokio::spawn(async move {
        let result = tx.commit().await;
        drop(cache);
        result
    })
    .await
    .map_err(|_| ApiError::Internal)??;
    Ok(Json(TaskList { tasks }))
}
