use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};

use crate::error::{ApiError, ApiResult};
use tokio::sync::{Semaphore, SemaphorePermit};

static HASH_SLOTS: Semaphore = Semaphore::const_new(4);
const DUMMY_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$dGFza2Zsb3ctZHVtbXktc2FsdA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

fn hash_slot() -> ApiResult<SemaphorePermit<'static>> {
    HASH_SLOTS
        .try_acquire()
        .map_err(|_| ApiError::TooManyRequests("Authentication is busy. Please try again.".into()))
}

pub async fn hash_password(password: String) -> ApiResult<String> {
    let permit = hash_slot()?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let salt = SaltString::generate(&mut OsRng);

        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|_| ApiError::Internal)
    })
    .await
    .map_err(|_| ApiError::Internal)?
}

pub async fn verify_password(password: String, stored_hash: Option<String>) -> ApiResult<bool> {
    let permit = hash_slot()?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        // Run Argon2 even for an unknown email to avoid a cheap account existence check.
        let parsed_hash = PasswordHash::new(stored_hash.as_deref().unwrap_or(DUMMY_HASH))
            .map_err(|_| ApiError::Internal)?;

        Ok(Argon2::default()
            .verify_password(password.as_bytes(), &parsed_hash)
            .is_ok())
    })
    .await
    .map_err(|_| ApiError::Internal)?
}
