pub mod auth;
mod cache;
pub mod config;
pub mod error;
pub mod middleware;
pub mod models;
pub mod seed;
pub mod state;
mod tasks;

use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{
        header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, ORIGIN},
        HeaderValue, Method, StatusCode,
    },
    middleware::{self as axum_middleware, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use utoipa_swagger_ui::{Config as SwaggerConfig, SwaggerUi};

use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    trace::TraceLayer,
};

use crate::state::AppState;

pub fn build_app(state: AppState) -> Router {
    let frontend_origin = state
        .config
        .frontend_url
        .parse::<HeaderValue>()
        .expect("Invalid FRONTEND_URL");

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list([
            frontend_origin,
            HeaderValue::from_static("http://localhost:3000"),
            HeaderValue::from_static("http://127.0.0.1:3000"),
        ]))
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([AUTHORIZATION, CONTENT_TYPE]);

    let mut router = Router::new()
        .route("/health", get(health))
        .route("/tasks", get(tasks::list).post(tasks::create))
        .route("/tasks/assign", post(tasks::assign))
        .route("/tasks/delete", post(tasks::delete))
        .route(
            "/tasks/import",
            post(tasks::import).layer(DefaultBodyLimit::max(tasks::CSV_MAX_BYTES)),
        )
        .route("/tasks/assignees", get(tasks::assignees))
        .route("/tasks/view-my-tasks", get(tasks::mine))
        .route("/auth/login", post(auth::handlers::login))
        .route("/auth/verify-2fa", post(auth::handlers::verify_2fa))
        .route("/auth/me", get(auth::handlers::me))
        .route("/auth/logout", post(auth::handlers::logout));

    // Development routes are not registered in production.
    if state.config.is_development {
        router = router
            .merge(
                SwaggerUi::new("/swagger-ui")
                    .external_url_unchecked(
                        "/api-docs/openapi.json",
                        serde_json::from_str::<Value>(include_str!("../openapi.json"))
                            .expect("Invalid OpenAPI JSON"),
                    )
                    .config(SwaggerConfig::new(["/api-docs/openapi.json"]).validator_url("none")),
            )
            .route("/seed/users", post(seed::seed_users))
            .route("/dev/email-logs/latest", get(auth::handlers::latest_email));
    }

    router
        .layer(DefaultBodyLimit::max(32 * 1024))
        .layer(axum_middleware::from_fn_with_state(
            state.clone(),
            trusted_write_origin,
        ))
        .layer(axum_middleware::from_fn(no_store))
        .layer(TraceLayer::new_for_http())
        .layer(cors)
        .with_state(state)
}

async fn trusted_write_origin(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if !request.method().is_safe() {
        let headers = request.headers();
        let mut origins = headers.get_all(ORIGIN).iter();
        let trusted = match origins.next() {
            Some(origin) => {
                is_trusted_frontend_origin(origin, &state.config.frontend_url)
                    && origins.next().is_none()
            }
            None => {
                middleware::auth::session_token(headers).is_none()
                    && !headers.contains_key("sec-fetch-site")
            }
        };
        if !trusted {
            return error::ApiError::Forbidden("Untrusted request origin".into()).into_response();
        }
    }
    next.run(request).await
}

fn is_trusted_frontend_origin(origin: &HeaderValue, frontend_url: &str) -> bool {
    origin.as_bytes() == frontend_url.as_bytes()
        || origin == "http://localhost:3000"
        || origin == "http://127.0.0.1:3000"
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn health(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    if let Err(error) = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db)
        .await
    {
        tracing::error!(%error, "Database health check failed");
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "unavailable"})),
        );
    }

    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "database": "connected"
        })),
    )
}
