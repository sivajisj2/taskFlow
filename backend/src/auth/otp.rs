use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, Rng};
use sha2::Sha256;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

type HmacSha256 = Hmac<Sha256>;

pub const OTP_EXPIRY_MINUTES: i64 = 5;
pub const MAX_OTP_ATTEMPTS: i32 = 5;

pub fn generate_code() -> String {
    let number = OsRng.gen_range(0..1_000_000_u32);

    format!("{number:06}")
}

fn build_mac(secret: &str, challenge_id: Uuid, code: &str) -> ApiResult<HmacSha256> {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).map_err(|_| ApiError::Internal)?;

    mac.update(challenge_id.as_bytes());
    mac.update(code.as_bytes());

    Ok(mac)
}

pub fn hash_code(secret: &str, challenge_id: Uuid, code: &str) -> ApiResult<Vec<u8>> {
    let mac = build_mac(secret, challenge_id, code)?;

    Ok(mac.finalize().into_bytes().to_vec())
}

pub fn verify_code(
    secret: &str,
    challenge_id: Uuid,
    code: &str,
    expected_hash: &[u8],
) -> ApiResult<bool> {
    let mac = build_mac(secret, challenge_id, code)?;

    Ok(mac.verify_slice(expected_hash).is_ok())
}

pub fn valid_format(code: &str) -> bool {
    code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_digit())
}
