use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use taskflow::{
    build_app,
    config::Config,
    seed::{ADMIN_EMAIL, ADMIN_PASSWORD, STAFF_EMAIL, STAFF_PASSWORD},
    state::AppState,
};
use tower::ServiceExt;
use uuid::Uuid;

fn app(db: PgPool, is_development: bool) -> Router {
    build_app(AppState::new(
        db,
        Config {
            database_url: String::new(),
            server_host: "127.0.0.1".into(),
            server_port: 0,
            jwt_secret: "integration-test-only-jwt-key-with-32-bytes".into(),
            otp_secret: "integration-test-only-otp-key-with-32-bytes".into(),
            frontend_url: "http://localhost:3000".into(),
            is_development,
        },
    ))
}

async fn request(
    app: &Router,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> axum::response::Response {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = if let Some(body) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(body.to_string())
    } else {
        Body::empty()
    };
    app.clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap()
}

async fn json_response(response: axum::response::Response, status: StatusCode) -> Value {
    let actual = response.status();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
    assert_eq!(actual, status, "{}", String::from_utf8_lossy(&body));
    serde_json::from_slice(&body).unwrap()
}

async fn get(app: &Router, path: &str, token: Option<&str>, status: StatusCode) -> Value {
    json_response(request(app, Method::GET, path, token, None).await, status).await
}

async fn post(
    app: &Router,
    path: &str,
    token: Option<&str>,
    body: Value,
    status: StatusCode,
) -> Value {
    json_response(
        request(app, Method::POST, path, token, Some(body)).await,
        status,
    )
    .await
}

async fn seed(app: &Router) -> Value {
    json_response(
        request(app, Method::POST, "/seed/users", None, None).await,
        StatusCode::OK,
    )
    .await
}

async fn challenge(app: &Router, email: &str, password: &str) -> (String, String) {
    let login = post(
        app,
        "/auth/login",
        None,
        json!({ "email": email, "password": password }),
        StatusCode::OK,
    )
    .await;
    assert!(login.get("access_token").is_none());
    assert!(login.get("code").is_none());
    assert_eq!(login["expires_in"], 300);
    let id = login["login_challenge_id"].as_str().unwrap().to_owned();
    let email = get(
        app,
        &format!("/dev/email-logs/latest?challenge_id={id}"),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(email["challenge_id"], id);
    let code = email["code"].as_str().unwrap().to_owned();
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|byte| byte.is_ascii_digit()));
    (id, code)
}

async fn verify(app: &Router, id: &str, code: &str, status: StatusCode) -> Value {
    post(
        app,
        "/auth/verify-2fa",
        None,
        json!({ "login_challenge_id": id, "code": code }),
        status,
    )
    .await
}

async fn sign_in(app: &Router, email: &str, password: &str) -> Value {
    let (id, code) = challenge(app, email, password).await;
    verify(app, &id, &code, StatusCode::OK).await
}

async fn my_tasks(app: &Router, token: &str, count: usize, hit: bool) -> Value {
    let response = get(app, "/tasks/view-my-tasks", Some(token), StatusCode::OK).await;
    assert_eq!(response["tasks"].as_array().unwrap().len(), count);
    assert_eq!(response["cache"]["hit"], hit);
    assert_eq!(response["cache"]["ttl_seconds"], 30);
    response
}

#[sqlx::test]
async fn task_workflow_and_cache_isolation(pool: PgPool) {
    let app = app(pool.clone(), true);
    assert_eq!(
        get(&app, "/health", None, StatusCode::OK).await["status"],
        "ok"
    );
    let first_seed = seed(&app).await;
    assert_eq!(first_seed, seed(&app).await);
    assert_eq!(first_seed["users"].as_array().unwrap().len(), 2);

    let admin = sign_in(&app, ADMIN_EMAIL, ADMIN_PASSWORD).await;
    let admin_token = admin["access_token"].as_str().unwrap();
    assert_eq!(admin["user"]["role"], "admin");
    assert!(
        get(&app, "/tasks", Some(admin_token), StatusCode::OK).await["tasks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for path in ["/tasks", "/tasks/view-my-tasks", "/tasks/assignees"] {
        get(&app, path, None, StatusCode::UNAUTHORIZED).await;
    }
    get(
        &app,
        "/tasks",
        Some("invalid-token"),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    post(
        &app,
        "/tasks",
        None,
        json!({"title":"Unauthorized"}),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    post(
        &app,
        "/tasks/assign",
        None,
        json!({}),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    post(
        &app,
        "/tasks",
        Some(admin_token),
        json!({"title":"  "}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    post(
        &app,
        "/tasks",
        Some(admin_token),
        json!({"title":"Valid","priority":"urgent"}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;

    let people = get(&app, "/tasks/assignees", Some(admin_token), StatusCode::OK).await;
    assert_eq!(people[0]["full_name"], "James Bond");
    let james_id = people[0]["id"].as_str().unwrap();
    let mut ids = Vec::new();
    for number in 1..=5 {
        let task = post(
            &app,
            "/tasks",
            Some(admin_token),
            json!({"title": format!("Assessment task {number}")}),
            StatusCode::CREATED,
        )
        .await;
        assert_eq!(task["created_by_id"], admin["user"]["id"]);
        assert!(task["assigned_to_id"].is_null());
        ids.push(task["id"].as_str().unwrap().to_owned());
    }
    let missing_id = Uuid::new_v4();
    for (ids, assignee, status) in [
        (json!([]), json!(james_id), StatusCode::BAD_REQUEST),
        (
            json!([ids[0], ids[0]]),
            json!(james_id),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!(["invalid"]),
            json!(james_id),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!([ids[0], missing_id]),
            json!(james_id),
            StatusCode::NOT_FOUND,
        ),
        (json!([ids[0]]), json!(missing_id), StatusCode::NOT_FOUND),
        (
            json!([ids[0]]),
            admin["user"]["id"].clone(),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        post(
            &app,
            "/tasks/assign",
            Some(admin_token),
            json!({"task_ids":ids,"assigned_to_id":assignee}),
            status,
        )
        .await;
    }
    let all = get(&app, "/tasks", Some(admin_token), StatusCode::OK).await;
    assert_eq!(all["tasks"].as_array().unwrap().len(), 5);
    assert!(all["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .all(|task| task["assigned_to_id"].is_null()));

    let assigned = post(
        &app,
        "/tasks/assign",
        Some(admin_token),
        json!({"task_ids": &ids[..3], "assigned_to_id": james_id}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(assigned["tasks"].as_array().unwrap().len(), 3);
    let james = sign_in(&app, STAFF_EMAIL, STAFF_PASSWORD).await;
    let james_token = james["access_token"].as_str().unwrap();
    assert_eq!(james["user"]["role"], "staff");
    post(
        &app,
        "/tasks",
        Some(james_token),
        json!({"title":"Forbidden"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    post(
        &app,
        "/tasks/assign",
        Some(james_token),
        json!({"task_ids":[ids[3]],"assigned_to_id":james_id}),
        StatusCode::FORBIDDEN,
    )
    .await;
    for path in ["/tasks", "/tasks/assignees"] {
        get(&app, path, Some(james_token), StatusCode::FORBIDDEN).await;
    }
    let first = my_tasks(&app, james_token, 3, false).await;
    assert_eq!(first["tasks"], assigned["tasks"]);
    let second = my_tasks(&app, james_token, 3, true).await;
    assert_eq!(second["tasks"], first["tasks"]);

    let second_staff = Uuid::new_v4();
    let second_email = "other-staff@example.com";
    sqlx::query(
        "INSERT INTO users (id, full_name, email, hashed_password, role)
        SELECT $1, 'Other Staff', $2, hashed_password, 'staff' FROM users WHERE email = $3",
    )
    .bind(second_staff)
    .bind(second_email)
    .bind(STAFF_EMAIL)
    .execute(&pool)
    .await
    .unwrap();
    let other = sign_in(&app, second_email, STAFF_PASSWORD).await;
    let other_token = other["access_token"].as_str().unwrap();
    my_tasks(&app, other_token, 0, false).await;
    my_tasks(&app, other_token, 0, true).await;
    my_tasks(&app, admin_token, 0, false).await;

    post(
        &app,
        "/tasks/assign",
        Some(admin_token),
        json!({"task_ids":[ids[0]],"assigned_to_id":second_staff}),
        StatusCode::OK,
    )
    .await;
    let james_after = my_tasks(&app, james_token, 2, false).await;
    assert!(james_after["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .all(|task| task["id"] != ids[0]));
    assert_eq!(
        my_tasks(&app, other_token, 1, false).await["tasks"][0]["id"],
        ids[0]
    );
    my_tasks(&app, admin_token, 0, true).await;

    post(
        &app,
        "/tasks/assign",
        Some(admin_token),
        json!({"task_ids":[ids[0]],"assigned_to_id":james_id}),
        StatusCode::OK,
    )
    .await;
    let (a, b) = tokio::join!(
        get(
            &app,
            "/tasks/view-my-tasks",
            Some(james_token),
            StatusCode::OK
        ),
        get(
            &app,
            "/tasks/view-my-tasks",
            Some(james_token),
            StatusCode::OK
        )
    );
    assert_ne!(a["cache"]["hit"], b["cache"]["hit"]);
    assert_eq!(a["tasks"].as_array().unwrap().len(), 3);
    assert_eq!(a["tasks"], b["tasks"]);
    my_tasks(&app, other_token, 0, false).await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM tasks")
            .fetch_one(&pool)
            .await
            .unwrap(),
        5
    );
}

#[sqlx::test]
async fn otp_expiry_limits_and_concurrent_consumption(pool: PgPool) {
    let app = app(pool.clone(), true);
    seed(&app).await;
    let stored_hash: String =
        sqlx::query_scalar("SELECT hashed_password FROM users WHERE email = $1")
            .bind(ADMIN_EMAIL)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(stored_hash.starts_with("$argon2id$"));
    for email in [ADMIN_EMAIL, "missing@example.com"] {
        post(
            &app,
            "/auth/login",
            None,
            json!({"email":email,"password":"wrong"}),
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }

    let (id, code) = challenge(&app, ADMIN_EMAIL, ADMIN_PASSWORD).await;
    let parsed_id = Uuid::parse_str(&id).unwrap();
    let hash: Vec<u8> = sqlx::query_scalar("SELECT code_hash FROM login_challenges WHERE id = $1")
        .bind(parsed_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hash.len(), 32);
    assert_ne!(hash, code.as_bytes());
    verify(&app, &id, "12345", StatusCode::BAD_REQUEST).await;
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for _ in 0..4 {
        verify(&app, &id, wrong, StatusCode::UNAUTHORIZED).await;
    }
    verify(&app, &id, wrong, StatusCode::TOO_MANY_REQUESTS).await;
    verify(&app, &id, &code, StatusCode::TOO_MANY_REQUESTS).await;
    let attempts: i32 =
        sqlx::query_scalar("SELECT failed_attempts FROM login_challenges WHERE id = $1")
            .bind(parsed_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(attempts, 5);

    let (id, code) = challenge(&app, ADMIN_EMAIL, ADMIN_PASSWORD).await;
    sqlx::query("UPDATE login_challenges SET expires_at = clock_timestamp() - interval '1 second' WHERE id = $1")
        .bind(Uuid::parse_str(&id).unwrap()).execute(&pool).await.unwrap();
    let expired = verify(&app, &id, &code, StatusCode::UNAUTHORIZED).await;
    assert_eq!(expired["error"], "Verification code has expired");

    let (id, code) = challenge(&app, ADMIN_EMAIL, ADMIN_PASSWORD).await;
    let payload = json!({"login_challenge_id": id, "code": code});
    let (a, b) = tokio::join!(
        request(
            &app,
            Method::POST,
            "/auth/verify-2fa",
            None,
            Some(payload.clone())
        ),
        request(&app, Method::POST, "/auth/verify-2fa", None, Some(payload))
    );
    let (success, failure) = if a.status() == StatusCode::OK {
        (a, b)
    } else {
        (b, a)
    };
    assert!(json_response(success, StatusCode::OK).await["access_token"].is_string());
    assert!(json_response(failure, StatusCode::UNAUTHORIZED)
        .await
        .get("access_token")
        .is_none());
    verify(&app, &id, &code, StatusCode::UNAUTHORIZED).await;
    get(
        &app,
        &format!("/dev/email-logs/latest?challenge_id={id}"),
        None,
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[sqlx::test]
async fn development_routes_and_docs_are_gated(pool: PgPool) {
    let production = app(pool.clone(), false);
    assert_eq!(
        request(&production, Method::POST, "/seed/users", None, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    for path in [
        "/dev/email-logs/latest",
        "/swagger-ui/",
        "/api-docs/openapi.json",
    ] {
        assert_eq!(
            request(&production, Method::GET, path, None, None)
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
    }
    let development = app(pool, true);
    let spec = get(&development, "/api-docs/openapi.json", None, StatusCode::OK).await;
    assert_eq!(spec["openapi"], "3.0.3");
    assert!(spec["paths"]["/tasks/assign"]["post"]["security"].is_array());
    assert_eq!(
        request(&development, Method::GET, "/swagger-ui/", None, None)
            .await
            .status(),
        StatusCode::OK
    );
}
