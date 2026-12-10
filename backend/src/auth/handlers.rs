use axum::{
    extract::{Query, State},
    http::{
        header::{ORIGIN, SET_COOKIE},
        HeaderMap, HeaderValue, StatusCode,
    },
    response::{IntoResponse, Response},
    Json,
};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::{jwt, otp, password},
    error::{ApiError, ApiJson, ApiResult},
    middleware::auth::{AuthUser, SESSION_COOKIE},
    models::{LoginChallenge, User, UserResponse},
    state::{AppState, EmailLog},
};

// ---------- Request and response models ----------

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub login_challenge_id: Uuid,
    pub expires_in: i64,
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct VerifyRequest {
    pub login_challenge_id: Uuid,
    pub code: String,
}

#[derive(Debug, Serialize)]
pub struct VerifyResponse {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: i64,
    pub user: UserResponse,
}

#[derive(Serialize)]
pub struct BrowserSession {
    user: UserResponse,
    expires_at: i64,
}

pub async fn me(auth: AuthUser) -> Json<BrowserSession> {
    Json(BrowserSession {
        user: auth.user,
        expires_at: auth.expires_at,
    })
}

pub async fn logout(State(state): State<AppState>) -> ApiResult<Response> {
    Ok((
        StatusCode::NO_CONTENT,
        [(SET_COOKIE, session_cookie(&state, "", 0)?)],
    )
        .into_response())
}

fn session_cookie(state: &AppState, value: &str, max_age: i64) -> ApiResult<HeaderValue> {
    let secure = if state.config.is_development {
        ""
    } else {
        "; Secure"
    };
    let mut cookie = HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}"
    ))
    .map_err(|_| ApiError::Internal)?;
    cookie.set_sensitive(true);
    Ok(cookie)
}

#[derive(Debug, Deserialize)]
pub struct EmailLogQuery {
    pub challenge_id: Option<Uuid>,
}

// ---------- First authentication factor ----------

pub async fn login(
    State(state): State<AppState>,
    ApiJson(payload): ApiJson<LoginRequest>,
) -> ApiResult<Json<LoginResponse>> {
    let email = payload.email.trim().to_lowercase();

    if email.is_empty()
        || email.len() > 255
        || email.contains('\0')
        || payload.password.is_empty()
        || payload.password.len() > 1024
    {
        return Err(ApiError::BadRequest(
            "Invalid email or password format".into(),
        ));
    }

    let invalid_credentials = || ApiError::Unauthorized("Invalid email or password".into());

    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE email = $1")
        .bind(&email)
        .fetch_optional(&state.db)
        .await?;

    let valid_password = password::verify_password(
        payload.password,
        user.as_ref().map(|user| user.hashed_password.clone()),
    )
    .await?;

    let user = user
        .filter(|_| valid_password)
        .ok_or_else(invalid_credentials)?;

    // This assignment uses a development email transport.
    // Do not silently create unusable challenges in production.
    if !state.config.is_development {
        tracing::error!("Production email transport not configured");
        return Err(ApiError::Internal);
    }

    let challenge_id = Uuid::new_v4();
    let code = otp::generate_code();

    let expires_at = Utc::now() + Duration::minutes(otp::OTP_EXPIRY_MINUTES);

    let code_hash = otp::hash_code(&state.config.otp_secret, challenge_id, &code)?;

    // Persist only the keyed hash, never the plaintext OTP.
    sqlx::query(
        r#"
        INSERT INTO login_challenges
            (id, user_id, code_hash, expires_at)
        VALUES ($1, $2, $3, $4)
        "#,
    )
    .bind(challenge_id)
    .bind(user.id)
    .bind(code_hash)
    .bind(expires_at)
    .execute(&state.db)
    .await?;

    // Simulate an email delivery event in development.
    {
        let mut logs = state.email_logs.lock().await;

        // Remove expired records.
        logs.retain(|_, log| log.expires_at > Utc::now());

        logs.insert(
            challenge_id,
            EmailLog {
                challenge_id,
                email,
                code,
                expires_at,
            },
        );
    }

    tracing::info!(
        %challenge_id,
        "Development verification email generated"
    );

    // Never return a JWT or the OTP from this endpoint.
    Ok(Json(LoginResponse {
        login_challenge_id: challenge_id,
        expires_in: otp::OTP_EXPIRY_MINUTES * 60,
        message: "Verification code sent".into(),
    }))
}

// ---------- Development email endpoint ----------

pub async fn latest_email(
    State(state): State<AppState>,
    query: Result<Query<EmailLogQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Json<EmailLog>> {
    if !state.config.is_development {
        return Err(ApiError::NotFound("Endpoint not available".into()));
    }
    let Query(query) = query.map_err(|error| ApiError::BadRequest(error.body_text()))?;

    let mut logs = state.email_logs.lock().await;

    logs.retain(|_, log| log.expires_at > Utc::now());

    let log = match query.challenge_id {
        Some(id) => logs.get(&id).cloned(),

        None => logs.values().max_by_key(|log| log.expires_at).cloned(),
    };

    log.map(Json)
        .ok_or_else(|| ApiError::NotFound("No active verification email found".into()))
}

// ---------- Second authentication factor ----------

pub async fn verify_2fa(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(payload): ApiJson<VerifyRequest>,
) -> ApiResult<Response> {
    if !otp::valid_format(&payload.code) {
        return Err(ApiError::BadRequest(
            "Verification code must contain six digits".into(),
        ));
    }

    let mut tx = state.db.begin().await?;

    // Serialize verification requests for this challenge.
    let challenge = sqlx::query_as::<_, LoginChallenge>(
        r#"
        SELECT
            id,
            user_id,
            code_hash,
            expires_at,
            consumed_at,
            failed_attempts
        FROM login_challenges
        WHERE id = $1
        FOR UPDATE
        "#,
    )
    .bind(payload.login_challenge_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::Unauthorized("Invalid verification challenge".into()))?;

    if challenge.consumed_at.is_some() {
        return Err(ApiError::Unauthorized(
            "Verification code has already been used".into(),
        ));
    }

    if challenge.expires_at <= Utc::now() {
        return Err(ApiError::Unauthorized(
            "Verification code has expired".into(),
        ));
    }

    if challenge.failed_attempts >= otp::MAX_OTP_ATTEMPTS {
        return Err(ApiError::TooManyRequests(
            "Too many attempts. Please log in again".into(),
        ));
    }

    let valid_code = otp::verify_code(
        &state.config.otp_secret,
        challenge.id,
        &payload.code,
        &challenge.code_hash,
    )?;

    if !valid_code {
        sqlx::query(
            r#"
            UPDATE login_challenges
            SET failed_attempts = failed_attempts + 1
            WHERE id = $1
            "#,
        )
        .bind(challenge.id)
        .execute(&mut *tx)
        .await?;

        // Commit the failed attempt before returning an error.
        tx.commit().await?;

        if challenge.failed_attempts + 1 >= otp::MAX_OTP_ATTEMPTS {
            state.email_logs.lock().await.remove(&challenge.id);

            return Err(ApiError::TooManyRequests(
                "Too many attempts. Please log in again".into(),
            ));
        }

        return Err(ApiError::Unauthorized("Incorrect verification code".into()));
    }

    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1")
        .bind(challenge.user_id)
        .fetch_one(&mut *tx)
        .await?;

    let (access_token, expires_at) = jwt::create_token(&user, &state.config.jwt_secret)?;

    // Consume the challenge only if it is still valid.
    let result = sqlx::query(
        r#"
        UPDATE login_challenges
        SET consumed_at = clock_timestamp()
        WHERE id = $1
          AND consumed_at IS NULL
          AND expires_at > clock_timestamp()
        "#,
    )
    .bind(challenge.id)
    .execute(&mut *tx)
    .await?;

    if result.rows_affected() != 1 {
        return Err(ApiError::Unauthorized(
            "Verification code is no longer valid".into(),
        ));
    }

    tx.commit().await?;

    // Remove plaintext OTP from the development email log.
    state.email_logs.lock().await.remove(&challenge.id);

    if headers.contains_key(ORIGIN) {
        let cookie = session_cookie(
            &state,
            &access_token,
            (expires_at - Utc::now().timestamp()).max(0),
        )?;
        let session = BrowserSession {
            user: UserResponse::from(&user),
            expires_at,
        };
        return Ok(([(SET_COOKIE, cookie)], Json(session)).into_response());
    }

    Ok(Json(VerifyResponse {
        access_token,
        token_type: "Bearer".into(),
        expires_in: jwt::TOKEN_LIFETIME_SECONDS,
        user: UserResponse::from(&user),
    })
    .into_response())
}
