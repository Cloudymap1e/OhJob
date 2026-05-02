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
    let email = format!("extension-{}@example.com", Uuid::new_v4());
    let req = Request::builder()
        .method("POST")
        .uri("/auth/register")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({
                "email": email,
                "password": "correct horse battery staple",
                "display_name": "Extension User"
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
async fn info_pool_and_form_fill_respect_sensitive_policy() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping extension api test");
        return;
    };

    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let token = register_token(app.clone()).await;

    let answer_req = Request::builder()
        .method("POST")
        .uri("/api/info-pool/answers")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({
                "key": "visa",
                "label": "Need visa sponsorship?",
                "answer": "No",
                "is_sensitive": true
            })
            .to_string(),
        ))
        .unwrap();
    assert_eq!(app.clone().oneshot(answer_req).await.unwrap().status(), 200);

    let draft_req = Request::builder()
        .method("POST")
        .uri("/api/form-fill/draft")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({
                "page_url": "https://jobs.example/apply",
                "adapter": "generic",
                "automation_stage": 1,
                "fields": [
                    {"field_key": "email", "label": "Email", "name": "email", "input_type": "email"},
                    {"field_key": "visa", "label": "Need visa sponsorship?", "name": "visa", "input_type": "select"},
                    {"field_key": "gender", "label": "Gender", "name": "gender", "input_type": "select"}
                ]
            })
            .to_string(),
        ))
        .unwrap();
    let draft_resp = app.clone().oneshot(draft_req).await.unwrap();
    assert_eq!(draft_resp.status(), 200);
    let body = draft_resp.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["automation_stage"], 1);
    assert!(json["suggestions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| { s["field_key"] == "email" && s["requires_review"] == true }));
    assert!(json["suggestions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| { s["field_key"] == "visa" && s["value"] == "No" && s["sensitive"] == true }));
    assert!(json["skipped"].as_array().unwrap().iter().any(|s| {
        s["field_key"] == "gender" && s["reason"] == "sensitive_requires_explicit_answer"
    }));
}

#[tokio::test]
async fn cover_letter_and_application_are_created() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping cover/application test");
        return;
    };

    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let token = register_token(app.clone()).await;

    let cover_req = Request::builder()
        .method("POST")
        .uri("/api/cover-letters/generate")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({
                "company": "Example Co",
                "role": "Backend Engineer",
                "job_text": "Build reliable Rust APIs.",
                "use_ai": false
            })
            .to_string(),
        ))
        .unwrap();
    let cover_resp = app.clone().oneshot(cover_req).await.unwrap();
    assert_eq!(cover_resp.status(), 200);
    let body = cover_resp.into_body().collect().await.unwrap().to_bytes();
    let cover: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(cover["body"].as_str().unwrap().contains("Example Co"));

    let app_req = Request::builder()
        .method("POST")
        .uri("/api/applications")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({
                "company": "Example Co",
                "role": "Backend Engineer",
                "job_url": "https://jobs.example/backend",
                "cover_letter_id": cover["id"],
                "status": "draft"
            })
            .to_string(),
        ))
        .unwrap();
    let app_resp = app.oneshot(app_req).await.unwrap();
    assert_eq!(app_resp.status(), 200);
}

#[tokio::test]
async fn application_draft_creates_tailored_snapshot_and_evidence_fill() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping application draft test");
        return;
    };

    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let token = register_token(app.clone()).await;

    let yaml = r#"
full_name: Alex Morgan
email: ryan@example.com
phone: "+1 555 0100"
items:
  - item_type: experience
    title: Backend Engineer Intern
    body_en: Built reliable Rust APIs with PostgreSQL and Redis for high-throughput services.
    tags: [backend, rust, postgresql, redis]
    impact_score: 1.8
  - item_type: project
    title: Distributed Storage
    body_en: Implemented Raft replication and dynamic sharding for a distributed key-value store.
    tags: [distributed, raft, backend]
    impact_score: 1.7
"#;

    let import_req = Request::builder()
        .method("POST")
        .uri("/profile/import")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({ "yaml": yaml, "markdown_notes": "" }).to_string(),
        ))
        .unwrap();
    assert_eq!(app.clone().oneshot(import_req).await.unwrap().status(), 200);

    let draft_req = Request::builder()
        .method("POST")
        .uri("/api/application-drafts")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({
                "page_url": "https://jobs.example/backend",
                "page_title": "Backend Engineer",
                "page_text": "We need a backend engineer with Rust, PostgreSQL, Redis, distributed systems, and reliable APIs.",
                "adapter": "generic",
                "automation_stage": 1,
                "preset": "backend_engineer",
                "fields": [
                    {"field_key": "summary", "label": "Professional summary", "name": "summary", "input_type": "textarea"},
                    {"field_key": "skills", "label": "Relevant skills", "name": "skills", "input_type": "text"},
                    {"field_key": "resume", "label": "Resume", "name": "resume", "input_type": "file"},
                    {"field_key": "gender", "label": "Gender", "name": "gender", "input_type": "select"}
                ]
            })
            .to_string(),
        ))
        .unwrap();

    let draft_resp = app.clone().oneshot(draft_req).await.unwrap();
    assert_eq!(draft_resp.status(), 200);
    let body = draft_resp.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

    assert!(json["job_id"].as_str().is_some());
    assert!(json["snapshot_id"].as_str().is_some());
    assert_eq!(json["preset"], "Backend Engineer");
    assert!(json["selected_evidence"].as_array().unwrap().len() >= 2);
    assert_eq!(
        json["resume"]["upload_policy"],
        "manual_upload_required_for_browser_file_inputs"
    );
    assert!(json["form_fill"]["suggestions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["field_key"] == "summary" && s["source"] == "selected_resume_evidence"));
    assert!(json["form_fill"]["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| { s["field_key"] == "resume" && s["reason"] == "manual_resume_upload_required" }));
    assert!(json["form_fill"]["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| {
            s["field_key"] == "gender" && s["reason"] == "sensitive_requires_explicit_answer"
        }));
}
