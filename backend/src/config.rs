use std::env;

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub server_host: String,
    pub server_port: u16,
    pub jwt_secret: String,
    pub otp_secret: String,
    pub frontend_url: String,
    pub is_development: bool,
}

impl Config {
    pub fn from_env() -> Self {
        dotenvy::dotenv().ok();

        let jwt_secret = required("JWT_SECRET");
        let otp_secret = required("OTP_SECRET");

        assert!(
            jwt_secret.len() >= 32 && otp_secret.len() >= 32,
            "Authentication secrets must contain at least 32 bytes"
        );

        assert_ne!(
            jwt_secret, otp_secret,
            "JWT and OTP secrets must be different"
        );

        Self {
            database_url: required("DATABASE_URL"),

            server_host: env::var("SERVER_HOST").unwrap_or_else(|_| "127.0.0.1".into()),

            server_port: env::var("SERVER_PORT")
                .unwrap_or_else(|_| "8080".into())
                .parse()
                .expect("Invalid SERVER_PORT"),

            jwt_secret,
            otp_secret,

            frontend_url: env::var("FRONTEND_URL")
                .unwrap_or_else(|_| "http://localhost:3000".into()),

            is_development: env::var("APP_ENV").unwrap_or_default() == "development",
        }
    }
}

fn required(key: &str) -> String {
    env::var(key).unwrap_or_else(|_| panic!("{key} must be configured"))
}
