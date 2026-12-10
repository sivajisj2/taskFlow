use std::{collections::HashSet, time::Instant};

use axum::{
    body::Bytes,
    extract::{rejection::BytesRejection, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;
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

#[derive(Deserialize)]
pub struct DeleteTasks {
    task_ids: Vec<Uuid>,
}

#[derive(Serialize)]
pub struct DeleteResult {
    deleted: usize,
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
    validate_task(&payload).map_err(|message| ApiError::BadRequest(message.into()))?;
    let task = insert_task(&state.db, admin_id, &payload).await?;
    Ok((StatusCode::CREATED, Json(task)))
}

fn validate_task(payload: &CreateTask) -> Result<(), &'static str> {
    let title = payload.title.trim();
    if title.is_empty() || title.chars().count() > 200 || title.contains('\0') {
        return Err("Title must contain 1 to 200 characters without null bytes");
    }
    let description = payload.description.trim();
    if description.chars().count() > 2_000 || description.contains('\0') {
        return Err("Description may contain up to 2000 characters without null bytes");
    }
    Ok(())
}

async fn insert_task<'e>(
    executor: impl PgExecutor<'e>,
    admin_id: Uuid,
    payload: &CreateTask,
) -> ApiResult<TaskResponse> {
    Ok(sqlx::query_as(
        "INSERT INTO tasks (id, title, description, priority, created_by_id)
         VALUES ($1, $2, $3, $4, $5) RETURNING *, NULL::text AS assigned_to",
    )
    .bind(Uuid::new_v4())
    .bind(payload.title.trim())
    .bind(payload.description.trim())
    .bind(payload.priority.as_str())
    .bind(admin_id)
    .fetch_one(executor)
    .await?)
}

pub const CSV_MAX_BYTES: usize = 1_048_576;
const CSV_MAX_ROWS: usize = 200;

#[derive(Serialize)]
pub struct ImportResult {
    imported: usize,
}

pub async fn import(
    State(state): State<AppState>,
    AdminUser(admin_id): AdminUser,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<(StatusCode, Json<ImportResult>)> {
    let csv = body.map_err(|error| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::PayloadTooLarge("CSV must be 1 MB or smaller".into())
        } else {
            ApiError::BadRequest("Could not read the CSV upload".into())
        }
    })?;
    let tasks = parse_tasks_csv(&csv)?;
    let mut tx = state.db.begin().await?;
    for task in &tasks {
        insert_task(&mut *tx, admin_id, task).await?;
    }
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(ImportResult {
            imported: tasks.len(),
        }),
    ))
}

fn parse_tasks_csv(bytes: &[u8]) -> ApiResult<Vec<CreateTask>> {
    validate_csv_quotes(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?;
    let mut reader = csv::Reader::from_reader(bytes);
    let headers = reader.headers().map_err(|error| csv_error(1, error))?;
    if !headers.iter().eq(["title", "description", "priority"]) {
        return Err(csv_error(
            1,
            "Expected the header title,description,priority",
        ));
    }

    let mut tasks = Vec::new();
    let mut errors = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let row = index + 2;
        if index >= CSV_MAX_ROWS {
            return Err(csv_error(row, "CSV must have at most 200 data rows"));
        }
        let task: Result<CreateTask, String> =
            record
                .map_err(|error| error.to_string())
                .and_then(|record| {
                    record
                        .deserialize(None)
                        .map_err(|_| "Priority must be low, medium, or high".into())
                });
        match task {
            Ok(task) => match validate_task(&task) {
                Ok(()) => tasks.push(task),
                Err(error) => errors.push(format!("Row {row}: {error}")),
            },
            Err(error) => errors.push(format!("Row {row}: {error}")),
        }
    }
    if !errors.is_empty() {
        return Err(ApiError::BadRequest(errors.join("\n")));
    }
    if tasks.is_empty() {
        return Err(csv_error(2, "At least one data row is required"));
    }
    Ok(tasks)
}

// The CSV reader accepts stray quotes. Reject those before deserializing records.
fn validate_csv_quotes(mut bytes: &[u8]) -> ApiResult<()> {
    enum Field {
        Start,
        Plain,
        Quoted,
        Closed,
    }

    let mut field = Field::Start;
    let mut row = 1;
    let mut has_data = false;
    while let Some((&byte, rest)) = bytes.split_first() {
        bytes = rest;
        field = match (field, byte) {
            (Field::Quoted, b'"') => Field::Closed,
            (Field::Quoted, _) => Field::Quoted,
            (Field::Closed, b'"') => Field::Quoted,
            (_, b',') => {
                has_data = true;
                Field::Start
            }
            (_, b'\r' | b'\n') => {
                if byte == b'\r' && bytes.starts_with(b"\n") {
                    bytes = &bytes[1..];
                }
                if has_data {
                    row += 1;
                    has_data = false;
                }
                Field::Start
            }
            (Field::Start, b'"') => {
                has_data = true;
                Field::Quoted
            }
            (Field::Plain, b'"') | (Field::Closed, _) => {
                return Err(csv_error(row, "Invalid quoting in CSV field"));
            }
            (_, _) => {
                has_data = true;
                Field::Plain
            }
        };
    }
    if matches!(field, Field::Quoted) {
        return Err(csv_error(row, "Unclosed quoted CSV field"));
    }
    Ok(())
}

fn csv_error(row: usize, error: impl std::fmt::Display) -> ApiError {
    ApiError::BadRequest(format!("Row {row}: {error}"))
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
    let (tasks, hit) = if let Some(tasks) = cache.get(user.user.id, Instant::now()) {
        (tasks, true)
    } else {
        let tasks: Vec<TaskResponse> = sqlx::query_as(&format!(
            "{SELECT_TASKS} WHERE t.assigned_to_id = $1 {TASK_ORDER}"
        ))
        .bind(user.user.id)
        .fetch_all(&state.db)
        .await?;
        cache.insert(user.user.id, tasks.clone(), Instant::now());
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

pub async fn delete(
    State(state): State<AppState>,
    _: AdminUser,
    ApiJson(payload): ApiJson<DeleteTasks>,
) -> ApiResult<Json<DeleteResult>> {
    let task_ids = payload.task_ids;
    if task_ids.is_empty() || task_ids.len() > MAX_ASSIGNMENT_SIZE {
        return Err(ApiError::BadRequest(format!(
            "Supply 1 to {MAX_ASSIGNMENT_SIZE} task IDs"
        )));
    }
    if task_ids.iter().collect::<HashSet<_>>().len() != task_ids.len() {
        return Err(ApiError::BadRequest("Task IDs must be unique".into()));
    }

    // Use the assignment lock so a concurrent My Tasks read cannot cache deleted rows.
    let mut cache = state.task_cache.clone().lock_owned().await;
    let mut tx = state.db.begin().await?;
    let assignees: Vec<Option<Uuid>> = sqlx::query_scalar(
        "SELECT assigned_to_id FROM tasks WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(&task_ids)
    .fetch_all(&mut *tx)
    .await?;
    if assignees.len() != task_ids.len() {
        return Err(ApiError::NotFound(
            "One or more tasks were not found".into(),
        ));
    }

    sqlx::query("DELETE FROM tasks WHERE id = ANY($1)")
        .bind(&task_ids)
        .execute(&mut *tx)
        .await?;
    for user in assignees.into_iter().flatten() {
        cache.invalidate(user);
    }
    tokio::spawn(async move {
        let result = tx.commit().await;
        drop(cache);
        result
    })
    .await
    .map_err(|_| ApiError::Internal)??;

    Ok(Json(DeleteResult {
        deleted: task_ids.len(),
    }))
}
