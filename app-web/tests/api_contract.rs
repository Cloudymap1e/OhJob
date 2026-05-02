use std::sync::Arc;

use app_web::{build_router, build_state, config::AppConfig};
use axum::{body::Body, http::Request};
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

async fn register_token(app: axum::Router) -> String {
    let email = format!("test-{}@example.com", Uuid::new_v4());
    let req = Request::builder()
        .method("POST")
        .uri("/auth/register")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({
                "email": email,
                "password": "correct horse battery staple",
                "display_name": "Test User"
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

#[tokio::test]
async fn api_contract_profile_ingest_generate_export() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping api contract test");
        return;
    };

    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state.clone());
    let token = register_token(app.clone()).await;

    let yaml = r#"
full_name: Alex Morgan
email: alex@example.test
items:
  - item_type: experience
    title: Backend Engineer Intern
    body_en: Built Rust APIs with PostgreSQL and Redis.
    tags: [backend, rust, postgresql]
"#;

    let import_req = Request::builder()
        .method("POST")
        .uri("/profile/import")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({ "yaml": yaml, "markdown_notes": "# Notes" }).to_string(),
        ))
        .unwrap();
    let import_resp = app.clone().oneshot(import_req).await.unwrap();
    assert_eq!(import_resp.status(), 200);

    let ingest_req = Request::builder()
        .method("POST")
        .uri("/jobs/ingest")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({
                "source_type": "text",
                "text": "Looking for backend engineer with rust, redis and postgresql"
            })
            .to_string(),
        ))
        .unwrap();
    let ingest_resp = app.clone().oneshot(ingest_req).await.unwrap();
    assert_eq!(ingest_resp.status(), 200);
    let ingest_body = ingest_resp.into_body().collect().await.unwrap().to_bytes();
    let ingest_json: serde_json::Value = serde_json::from_slice(&ingest_body).unwrap();
    let job_id = ingest_json["job"]["id"].as_str().unwrap().to_string();

    let gen_req = Request::builder()
        .method("POST")
        .uri("/tailor/generate")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({
                "job_id": job_id,
                "preset": "backend_engineer",
                "page_limit": 1,
                "llm_refine": false
            })
            .to_string(),
        ))
        .unwrap();
    let gen_resp = app.clone().oneshot(gen_req).await.unwrap();
    assert_eq!(gen_resp.status(), 200);

    let list_req = Request::builder()
        .method("GET")
        .uri("/resumes")
        .header("authorization", bearer(&token))
        .body(Body::empty())
        .unwrap();
    let list_resp = app.clone().oneshot(list_req).await.unwrap();
    assert_eq!(list_resp.status(), 200);
}

#[tokio::test]
async fn api_contract_batch_endpoints() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping batch api contract test");
        return;
    };

    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let token = register_token(app.clone()).await;

    let req = Request::builder()
        .method("POST")
        .uri("/jobs/ingest/batch")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({
                "requests": [
                    {"source_type": "text", "text": "Need software engineer with go"},
                    {"source_type": "text", "text": "Need ml engineer with pytorch"}
                ]
            })
            .to_string(),
        ))
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), 200);
}
