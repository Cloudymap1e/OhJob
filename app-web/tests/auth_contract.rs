use std::sync::Arc;

use app_web::{build_router, build_state, config::AppConfig};
use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use http_body_util::BodyExt;
use tower::util::ServiceExt;
use uuid::Uuid;

fn maybe_test_config() -> Option<AppConfig> {
    let database_url = std::env::var("TEST_DATABASE_URL").ok()?;
    Some(AppConfig {
        app_addr: "127.0.0.1:0".to_string(),
        database_url,
        export_dir: "./artifacts/exports".to_string(),
        tectonic_bin: "tectonic".to_string(),
        openai_base_url: "https://api.openai.com/v1".to_string(),
        openai_api_key: None,
        openai_model: "gpt-4o-mini".to_string(),
        fetch_user_agent: "ohjob-test/0.1".to_string(),
        indeed_crawler_bin: "node".to_string(),
        indeed_crawler_script: "crawler/indeed_crawler.mjs".to_string(),
        indeed_crawler_timeout_seconds: 30,
        careers_resolver_bin: "sh".to_string(),
        careers_resolver_script: format!(
            "{}/tests/fixtures/fake_company_resolver.sh",
            env!("CARGO_MANIFEST_DIR")
        ),
        careers_resolver_timeout_seconds: 30,
        max_batch_size: 25,
        auth_session_ttl_hours: 24,
        otp_ttl_minutes: 10,
        dev_log_auth_codes: true,
    })
}

const TEST_PASSWORD: &str = "correct horse battery staple";

async fn register(app: axum::Router, email: &str) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/auth/register")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({
                "email": email,
                "password": TEST_PASSWORD,
                "display_name": "Auth User"
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), 200);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    json["token"].as_str().unwrap().to_string()
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

fn login_form_body(email: &str) -> String {
    format!(
        "email={}&password={}",
        email.replace('@', "%40"),
        TEST_PASSWORD.replace(' ', "+")
    )
}

fn cookie_pair(set_cookie: &str) -> &str {
    set_cookie
        .split(';')
        .next()
        .expect("set-cookie should include a cookie pair")
}

#[tokio::test]
async fn register_me_and_logout_revokes_session() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping auth contract test");
        return;
    };

    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let email = format!("auth-{}@example.com", Uuid::new_v4());
    let token = register(app.clone(), &email).await;

    let me_req = Request::builder()
        .method("GET")
        .uri("/auth/me")
        .header("authorization", bearer(&token))
        .body(Body::empty())
        .unwrap();
    let me_resp = app.clone().oneshot(me_req).await.unwrap();
    assert_eq!(me_resp.status(), 200);

    let logout_req = Request::builder()
        .method("POST")
        .uri("/auth/logout")
        .header("authorization", bearer(&token))
        .body(Body::empty())
        .unwrap();
    let logout_resp = app.clone().oneshot(logout_req).await.unwrap();
    assert_eq!(logout_resp.status(), 200);

    let revoked_req = Request::builder()
        .method("GET")
        .uri("/auth/me")
        .header("authorization", bearer(&token))
        .body(Body::empty())
        .unwrap();
    let revoked_resp = app.oneshot(revoked_req).await.unwrap();
    assert_eq!(revoked_resp.status(), 401);
}

#[tokio::test]
async fn protected_profile_requires_bearer_token() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping protected route test");
        return;
    };

    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let resp = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/profile/items")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
async fn web_login_sets_session_cookie_for_browser_pages_without_expanding_api_auth() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping web login contract test");
        return;
    };

    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let email = format!("web-auth-{}@example.com", Uuid::new_v4());
    let _token = register(app.clone(), &email).await;

    let login_req = Request::builder()
        .method("POST")
        .uri("/login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(login_form_body(&email)))
        .unwrap();
    let login_resp = app.clone().oneshot(login_req).await.unwrap();
    assert_eq!(login_resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        login_resp.headers().get(header::LOCATION).unwrap(),
        "/postings"
    );
    let set_cookie = login_resp
        .headers()
        .get(header::SET_COOKIE)
        .expect("web login should set a browser session cookie")
        .to_str()
        .unwrap();
    assert!(set_cookie.starts_with("rw_session="));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("Path=/"));
    assert!(set_cookie.contains("SameSite=Lax"));

    let postings_req = Request::builder()
        .method("GET")
        .uri("/postings")
        .header(header::COOKIE, cookie_pair(set_cookie))
        .body(Body::empty())
        .unwrap();
    let postings_resp = app.clone().oneshot(postings_req).await.unwrap();
    assert_eq!(postings_resp.status(), StatusCode::OK);
    let postings_body = postings_resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes();
    let postings_html = String::from_utf8(postings_body.to_vec()).unwrap();
    assert!(postings_html.contains("Supported ATS matrix"));

    let api_req = Request::builder()
        .method("GET")
        .uri("/auth/me")
        .header(header::COOKIE, cookie_pair(set_cookie))
        .body(Body::empty())
        .unwrap();
    let api_resp = app.oneshot(api_req).await.unwrap();
    assert_eq!(api_resp.status(), StatusCode::UNAUTHORIZED);
}
