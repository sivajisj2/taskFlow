use axum::{
    extract::FromRequestParts,
    http::{
        header::{AUTHORIZATION, COOKIE},
        request::Parts,
        HeaderMap,
    },
};
use uuid::Uuid;

use crate::{
    auth::jwt,
    error::{ApiError, ApiResult},
    models::UserResponse,
    state::AppState,
};

pub const SESSION_COOKIE: &str = "taskflow_session";

pub(crate) fn session_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|cookie| cookie.trim().split_once('='))
        .find_map(|(name, value)| (name == SESSION_COOKIE).then_some(value))
}

pub struct AuthUser {
    pub user: UserResponse,
    pub expires_at: i64,
}

pub struct AdminUser(pub Uuid);

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if user.user.role != "admin" {
            return Err(ApiError::Forbidden(
                "Only Admin can perform this operation".into(),
            ));
        }

        Ok(Self(user.user.id))
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = match parts.headers.get(AUTHORIZATION) {
            Some(header) => header
                .to_str()
                .ok()
                .and_then(|value| value.split_once(' '))
                .filter(|(scheme, token)| {
                    scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()
                })
                .map(|(_, token)| token)
                .ok_or_else(|| ApiError::Unauthorized("Bearer token is required".into()))?,
            None => session_token(&parts.headers)
                .ok_or_else(|| ApiError::Unauthorized("Sign-in is required".into()))?,
        };
        let claims = jwt::verify_token(token, &state.config.jwt_secret)?;
        let user = sqlx::query_as("SELECT id, full_name, email, role FROM users WHERE id = $1")
            .bind(claims.sub)
            .fetch_optional(&state.db)
            .await?
            .ok_or_else(|| ApiError::Unauthorized("User no longer exists".into()))?;

        Ok(Self {
            user,
            expires_at: claims.exp,
        })
    }
}
