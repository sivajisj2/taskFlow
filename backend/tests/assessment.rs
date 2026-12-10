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

const FRONTEND_ORIGIN: &str = "http://localhost:3000";

async fn browser_request(
    app: &Router,
    method: Method,
    path: &str,
    origin: Option<&str>,
    cookie: Option<&str>,
    body: Body,
) -> axum::response::Response {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    app.clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap()
}

async fn browser_sign_in(app: &Router, email: &str, password: &str) -> (String, Value) {
    let login = browser_request(
        app,
        Method::POST,
        "/auth/login",
        Some(FRONTEND_ORIGIN),
        None,
        Body::from(json!({ "email": email, "password": password }).to_string()),
    )
    .await;
    assert!(!login.headers().contains_key(header::SET_COOKIE));
    let login = json_response(login, StatusCode::OK).await;
    let id = login["login_challenge_id"].as_str().unwrap();
    let email = get(
        app,
        &format!("/dev/email-logs/latest?challenge_id={id}"),
        None,
        StatusCode::OK,
    )
    .await;
    let verify = browser_request(
        app,
        Method::POST,
        "/auth/verify-2fa",
        Some(FRONTEND_ORIGIN),
        None,
        Body::from(json!({ "login_challenge_id": id, "code": email["code"] }).to_string()),
    )
    .await;
    let cookie = verify.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(cookie.contains("; Path=/; HttpOnly; SameSite=Lax; Max-Age="));
    assert!(!cookie.contains("Domain"));
    let session = json_response(verify, StatusCode::OK).await;
    assert!(session.get("access_token").is_none());
    let cookie = cookie.split(';').next().unwrap().to_owned();
    (cookie, session)
}

#[sqlx::test]
async fn browser_sessions_and_write_origins(db: PgPool) {
    use taskflow::auth::jwt::verify_token;

    let api = app(db.clone(), true);
    seed(&api).await;
    let (admin, admin_session) = browser_sign_in(&api, ADMIN_EMAIL, ADMIN_PASSWORD).await;
    let (staff, staff_session) = browser_sign_in(&api, STAFF_EMAIL, STAFF_PASSWORD).await;
    for (cookie, session, role) in [
        (&admin, &admin_session, "admin"),
        (&staff, &staff_session, "staff"),
    ] {
        let profile = browser_request(
            &api,
            Method::GET,
            "/auth/me",
            None,
            Some(cookie),
            Body::empty(),
        )
        .await;
        assert_eq!(&json_response(profile, StatusCode::OK).await, session);
        assert_eq!(session["user"]["role"], role);
    }

    for path in [
        "/auth/login",
        "/auth/verify-2fa",
        "/auth/logout",
        "/tasks",
        "/tasks/assign",
        "/tasks/delete",
        "/tasks/import",
    ] {
        for origin in [
            Some("https://evil.example"),
            Some("http://localhost:3001"),
            None,
        ] {
            let response = browser_request(
                &api,
                Method::POST,
                path,
                origin,
                Some(&admin),
                Body::empty(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
            assert!(!response.headers().contains_key(header::SET_COOKIE));
        }
    }
    for path in ["/tasks", "/tasks/assign", "/tasks/delete", "/tasks/import"] {
        let response = browser_request(
            &api,
            Method::POST,
            path,
            Some(FRONTEND_ORIGIN),
            Some(&staff),
            Body::empty(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
    }

    let secret = "integration-test-only-jwt-key-with-32-bytes";
    let (name, token) = admin.split_once('=').unwrap();
    let mut claims = verify_token(token, secret).unwrap();
    assert_eq!(admin_session["expires_at"], claims.exp);
    claims.exp = chrono::Utc::now().timestamp() - 1;
    let expired = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(secret.as_bytes()),
    )
    .unwrap();
    let expired_cookie = format!("{name}={expired}");
    let response = browser_request(
        &api,
        Method::GET,
        "/auth/me",
        None,
        Some(&expired_cookie),
        Body::empty(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = browser_request(
        &api,
        Method::POST,
        "/auth/logout",
        Some(FRONTEND_ORIGIN),
        Some(&admin),
        Body::empty(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));
    get(&api, "/auth/me", None, StatusCode::UNAUTHORIZED).await;

    let production = app(db, false);
    let response = browser_request(
        &production,
        Method::POST,
        "/auth/logout",
        Some(FRONTEND_ORIGIN),
        None,
        Body::empty(),
    )
    .await;
    assert!(response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .ends_with("; Secure"));
}

#[sqlx::test]
async fn csv_import_validates_limits_and_is_atomic(db: PgPool) {
    let api = app(db.clone(), true);
    seed(&api).await;
    let (cookie, session) = browser_sign_in(&api, ADMIN_EMAIL, ADMIN_PASSWORD).await;
    let import = |body| {
        browser_request(
            &api,
            Method::POST,
            "/tasks/import",
            Some(FRONTEND_ORIGIN),
            Some(&cookie),
            body,
        )
    };

    let valid = include_str!("../../frontend/public/task-import-sample.csv");
    let bad = format!("{valid},missing title,high\nA title,description,urgent\n");
    let result = json_response(import(Body::from(bad)).await, StatusCode::BAD_REQUEST).await;
    let errors = result["error"].as_str().unwrap();
    assert!(
        errors.contains("Row 4") && errors.contains("Row 5"),
        "{errors}"
    );

    let bad_quotes = "title,description,priority\nBad,description,\"high";
    let result = json_response(
        import(Body::from(bad_quotes)).await,
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert!(result["error"].as_str().unwrap().contains("Row 2"));
    let large = vec![b'x'; 1_048_577];
    assert_eq!(
        import(Body::from(large)).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let too_many = format!(
        "title,description,priority\n{}",
        "Title,,medium\n".repeat(201)
    );
    let result = json_response(import(Body::from(too_many)).await, StatusCode::BAD_REQUEST).await;
    assert!(result["error"].as_str().unwrap().contains("Row 202"));

    sqlx::query("ALTER TABLE tasks ADD CHECK (title <> 'Force insert failure')")
        .execute(&db)
        .await
        .unwrap();
    let fails_insert = format!("{valid}Force insert failure,,medium\n");
    assert_eq!(
        import(Body::from(fails_insert)).await.status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);

    let multiline = format!("{valid}\"A, \"\"title\"\"\",\"Line one\nLine two\",low\n");
    let result = json_response(import(Body::from(multiline)).await, StatusCode::CREATED).await;
    assert_eq!(result["imported"], 3);
    let response = browser_request(
        &api,
        Method::GET,
        "/tasks",
        None,
        Some(&cookie),
        Body::empty(),
    )
    .await;
    let tasks = json_response(response, StatusCode::OK).await;
    let tasks = tasks["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 3);
    let task = tasks
        .iter()
        .find(|task| task["title"] == "A, \"title\"")
        .unwrap();
    assert_eq!(task["description"], "Line one\nLine two");
    for task in tasks {
        assert_eq!(task["status"], "todo");
        assert_eq!(task["assigned_to_id"], Value::Null);
        assert_eq!(task["created_by_id"], session["user"]["id"]);
    }
}

#[sqlx::test]
async fn delete_tasks_is_atomic_admin_only_and_invalidates_my_tasks(db: PgPool) {
    let app = app(db.clone(), true);
    seed(&app).await;
    let admin = sign_in(&app, ADMIN_EMAIL, ADMIN_PASSWORD).await;
    let staff = sign_in(&app, STAFF_EMAIL, STAFF_PASSWORD).await;
    let admin_token = admin["access_token"].as_str().unwrap();
    let staff_token = staff["access_token"].as_str().unwrap();
    let staff_id = staff["user"]["id"].as_str().unwrap();
    let mut ids = Vec::new();
    for title in ["Delete one", "Delete in bulk", "Keep this"] {
        let task = post(
            &app,
            "/tasks",
            Some(admin_token),
            json!({"title": title}),
            StatusCode::CREATED,
        )
        .await;
        ids.push(task["id"].as_str().unwrap().to_owned());
    }
    post(
        &app,
        "/tasks/assign",
        Some(admin_token),
        json!({"task_ids": [ids[0], ids[1]], "assigned_to_id": staff_id}),
        StatusCode::OK,
    )
    .await;
    my_tasks(&app, staff_token, 2, false).await;
    my_tasks(&app, staff_token, 2, true).await;

    for body in [
        json!({"task_ids": []}),
        json!({"task_ids": [ids[0], ids[0]]}),
    ] {
        post(
            &app,
            "/tasks/delete",
            Some(admin_token),
            body,
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    post(
        &app,
        "/tasks/delete",
        Some(admin_token),
        json!({"task_ids": [ids[0], Uuid::new_v4()]}),
        StatusCode::NOT_FOUND,
    )
    .await;
    post(
        &app,
        "/tasks/delete",
        Some(staff_token),
        json!({"task_ids": [ids[0]]}),
        StatusCode::FORBIDDEN,
    )
    .await;
    post(
        &app,
        "/tasks/delete",
        None,
        json!({"task_ids": [ids[0]]}),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    my_tasks(&app, staff_token, 2, true).await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 3);

    let result = post(
        &app,
        "/tasks/delete",
        Some(admin_token),
        json!({"task_ids": [ids[0]]}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["deleted"], 1);
    my_tasks(&app, staff_token, 1, false).await;
    my_tasks(&app, staff_token, 1, true).await;

    let result = post(
        &app,
        "/tasks/delete",
        Some(admin_token),
        json!({"task_ids": [ids[1], ids[2]]}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["deleted"], 2);
    my_tasks(&app, staff_token, 0, false).await;
    assert!(
        get(&app, "/tasks", Some(admin_token), StatusCode::OK).await["tasks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
