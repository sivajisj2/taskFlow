use axum::{extract::State, Json};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    auth::password,
    error::{ApiError, ApiResult},
    models::{User, UserResponse},
    state::AppState,
};

pub const ADMIN_EMAIL: &str = "admin@example.com";
pub const ADMIN_PASSWORD: &str = "Admin@123";

pub const STAFF_EMAIL: &str = "jamesbond@example.com";
pub const STAFF_PASSWORD: &str = "James@123";

pub async fn seed_users(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    if !state.config.is_development {
        return Err(ApiError::NotFound("Endpoint not available".into()));
    }

    let (admin_hash, staff_hash) = tokio::try_join!(
        password::hash_password(ADMIN_PASSWORD.into()),
        password::hash_password(STAFF_PASSWORD.into()),
    )?;

    let mut tx = state.db.begin().await?;

    let users = [
        ("Admin", ADMIN_EMAIL, admin_hash, "admin"),
        ("James Bond", STAFF_EMAIL, staff_hash, "staff"),
    ];

    for (name, email, hash, role) in users {
        sqlx::query(
            r#"
            INSERT INTO users (
                id,
                full_name,
                email,
                hashed_password,
                role
            )
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (email) DO NOTHING
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(name)
        .bind(email)
        .bind(hash)
        .bind(role)
        .execute(&mut *tx)
        .await?;
    }

    let seeded_users = sqlx::query_as::<_, User>(
        r#"
        SELECT *
        FROM users
        WHERE email IN ($1, $2)
        ORDER BY email
        "#,
    )
    .bind(ADMIN_EMAIL)
    .bind(STAFF_EMAIL)
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let response: Vec<UserResponse> = seeded_users.iter().map(UserResponse::from).collect();

    Ok(Json(json!({
        "message": "Seed users are ready",
        "users": response
    })))
}
