use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    models::User,
};

const ISSUER: &str = "taskflow";
const AUDIENCE: &str = "taskflow-api";
pub const TOKEN_LIFETIME_SECONDS: i64 = 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: Uuid,
    pub email: String,
    pub role: String,
    pub iat: i64,
    pub exp: i64,
    pub iss: String,
    pub aud: String,
}

pub fn create_token(user: &User, secret: &str) -> ApiResult<(String, i64)> {
    let now = Utc::now().timestamp();

    let claims = Claims {
        sub: user.id,
        email: user.email.clone(),
        role: user.role.clone(),
        iat: now,
        exp: now + TOKEN_LIFETIME_SECONDS,
        iss: ISSUER.into(),
        aud: AUDIENCE.into(),
    };

    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map(|token| (token, claims.exp))
    .map_err(|_| ApiError::Internal)
}

pub fn verify_token(token: &str, secret: &str) -> ApiResult<Claims> {
    let mut validation = Validation::new(Algorithm::HS256);

    validation.set_issuer(&[ISSUER]);
    validation.set_audience(&[AUDIENCE]);
    validation.set_required_spec_claims(&["exp", "sub", "iss", "aud"]);

    validation.leeway = 0;

    let decoded = decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )
    .map_err(|_| ApiError::Unauthorized("Invalid or expired access token".into()))?;

    if decoded.claims.exp <= Utc::now().timestamp() {
        return Err(ApiError::Unauthorized(
            "Invalid or expired access token".into(),
        ));
    }
    Ok(decoded.claims)
}
