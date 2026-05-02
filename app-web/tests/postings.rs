use std::sync::Arc;

use app_web::{build_router, build_state, config::AppConfig};
use axum::{body::Body, response::Html, routing::get, Router};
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
        indeed_crawler_bin: "sh".to_string(),
        indeed_crawler_script: format!(
            "{}/tests/fixtures/fake_indeed_crawler.sh",
            env!("CARGO_MANIFEST_DIR")
        ),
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
    let email = format!("postings-{}@example.com", Uuid::new_v4());
    let req = axum::http::Request::builder()
        .method("POST")
        .uri("/auth/register")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({
                "email": email,
                "password": "correct horse battery staple",
                "display_name": "Postings User"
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

async fn import_profile(app: axum::Router, token: &str) {
    let yaml = r#"
full_name: Posting User
email: posting@example.com
items:
  - item_type: experience
    title: Backend Engineer Intern
    body_en: Built Rust APIs with PostgreSQL and reliable service ownership.
    tags: [backend, rust, postgresql]
    impact_score: 1.9
  - item_type: project
    title: Job Aggregator
    body_en: Implemented robust HTML parsing and de-duplication for job links.
    tags: [rust, html, parsing]
    impact_score: 1.4
"#;
    let req = axum::http::Request::builder()
        .method("POST")
        .uri("/profile/import")
        .header("content-type", "application/json")
        .header("authorization", bearer(token))
        .body(Body::from(
            serde_json::json!({ "yaml": yaml, "markdown_notes": "" }).to_string(),
        ))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), 200);
}

async fn start_mock_careers_server() -> String {
    let careers_html = Arc::new(
        r#"
        <html><body>
          <a href="/jobs/backend-engineer?utm_source=newsletter">Mock Backend Engineer</a>
          <a href="/jobs/backend-engineer">Duplicate Backend Engineer</a>
          <a href="/privacy">Privacy</a>
        </body></html>
        "#
        .to_string(),
    );
    let job_html = Arc::new(
        r#"
        <html><body>
          <h1>Mock Backend Engineer</h1>
          <p>We need a backend engineer with Rust, PostgreSQL, reliable APIs, and job link parsing.</p>
          <p>Required: Rust and PostgreSQL.</p>
        </body></html>
        "#
        .to_string(),
    );

    let app = Router::new()
        .route(
            "/careers",
            get({
                let careers_html = Arc::clone(&careers_html);
                move || {
                    let careers_html = Arc::clone(&careers_html);
                    async move { Html((*careers_html).clone()) }
                }
            }),
        )
        .route(
            "/jobs/backend-engineer",
            get({
                let job_html = Arc::clone(&job_html);
                move || {
                    let job_html = Arc::clone(&job_html);
                    async move { Html((*job_html).clone()) }
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/careers")
}

#[tokio::test]
async fn sync_dedupes_ingest_generate_and_render_postings() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping postings integration test");
        return;
    };

    let source_url = start_mock_careers_server().await;
    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let token = register_token(app.clone()).await;
    import_profile(app.clone(), &token).await;

    let sync_body = serde_json::json!({
        "sources": [{"company": "MockCo", "url": source_url}]
    })
    .to_string();
    let sync_req = axum::http::Request::builder()
        .method("POST")
        .uri("/api/postings/sync")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(sync_body.clone()))
        .unwrap();
    let sync_resp = app.clone().oneshot(sync_req).await.unwrap();
    assert_eq!(sync_resp.status(), 200);
    let body = sync_resp.into_body().collect().await.unwrap().to_bytes();
    let sync_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sync_json["discovered"], 1);
    assert_eq!(sync_json["postings"].as_array().unwrap().len(), 1);
    let posting_id = sync_json["postings"][0]["id"].as_str().unwrap().to_string();

    let second_sync_req = axum::http::Request::builder()
        .method("POST")
        .uri("/api/postings/sync")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(sync_body))
        .unwrap();
    let second_sync_resp = app.clone().oneshot(second_sync_req).await.unwrap();
    assert_eq!(second_sync_resp.status(), 200);
    let second_body = second_sync_resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes();
    let second_json: serde_json::Value = serde_json::from_slice(&second_body).unwrap();
    assert_eq!(second_json["postings"].as_array().unwrap().len(), 1);

    let page_req = axum::http::Request::builder()
        .method("GET")
        .uri("/postings")
        .header("authorization", bearer(&token))
        .body(Body::empty())
        .unwrap();
    let page_resp = app.clone().oneshot(page_req).await.unwrap();
    assert_eq!(page_resp.status(), 200);
    let page_body = page_resp.into_body().collect().await.unwrap().to_bytes();
    let page = String::from_utf8(page_body.to_vec()).unwrap();
    assert!(page.contains("Company | https://jobs.lever.co/company"));
    assert!(page.contains("Companies for URL discovery"));
    assert!(page.contains("Indeed role / keywords"));
    assert!(page.contains("Supported ATS matrix"));
    assert!(page.contains("Workday"));
    assert!(page.contains("Mock Backend Engineer"));
    assert!(page.contains("Apply Page"));

    let ingest_req = axum::http::Request::builder()
        .method("POST")
        .uri(format!("/api/postings/{posting_id}/ingest"))
        .header("authorization", bearer(&token))
        .body(Body::empty())
        .unwrap();
    let ingest_resp = app.clone().oneshot(ingest_req).await.unwrap();
    assert_eq!(ingest_resp.status(), 200);
    let ingest_body = ingest_resp.into_body().collect().await.unwrap().to_bytes();
    let ingest_json: serde_json::Value = serde_json::from_slice(&ingest_body).unwrap();
    assert!(ingest_json["job"]["id"].as_str().is_some());
    assert_eq!(ingest_json["posting"]["status"], "ingested");

    let generate_req = axum::http::Request::builder()
        .method("POST")
        .uri(format!("/api/postings/{posting_id}/generate"))
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(
            serde_json::json!({
                "preset": "backend_engineer",
                "page_limit": 1,
                "llm_refine": false
            })
            .to_string(),
        ))
        .unwrap();
    let generate_resp = app.clone().oneshot(generate_req).await.unwrap();
    assert_eq!(generate_resp.status(), 200);
    let generate_body = generate_resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes();
    let generate_json: serde_json::Value = serde_json::from_slice(&generate_body).unwrap();
    assert!(generate_json["snapshot_id"].as_str().is_some());
    assert_eq!(generate_json["posting"]["status"], "generated");
}

#[tokio::test]
async fn sync_indeed_search_uses_crawler_and_preserves_companies() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping indeed postings integration test");
        return;
    };

    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let token = register_token(app.clone()).await;

    let sync_body = serde_json::json!({
        "indeed_searches": [{"query": "rust backend engineer", "location": "Remote"}]
    })
    .to_string();
    let sync_req = axum::http::Request::builder()
        .method("POST")
        .uri("/api/postings/sync")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(sync_body.clone()))
        .unwrap();
    let sync_resp = app.clone().oneshot(sync_req).await.unwrap();
    assert_eq!(sync_resp.status(), 200);
    let body = sync_resp.into_body().collect().await.unwrap().to_bytes();
    let sync_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sync_json["synced_sources"], 1);
    assert_eq!(sync_json["discovered"], 2);

    let postings = sync_json["postings"].as_array().unwrap();
    assert_eq!(postings.len(), 2);
    assert!(postings
        .iter()
        .any(|posting| posting["company"] == "Acme Systems"
            && posting["adapter"] == "indeed"
            && posting["apply_url"].as_str().unwrap().contains("jk=abc123")));
    assert!(postings
        .iter()
        .any(|posting| posting["company"] == "Globex" && posting["adapter"] == "indeed"));

    let second_sync_req = axum::http::Request::builder()
        .method("POST")
        .uri("/api/postings/sync")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(sync_body))
        .unwrap();
    let second_sync_resp = app.clone().oneshot(second_sync_req).await.unwrap();
    assert_eq!(second_sync_resp.status(), 200);
    let second_body = second_sync_resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes();
    let second_json: serde_json::Value = serde_json::from_slice(&second_body).unwrap();
    assert_eq!(second_json["postings"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn support_api_and_company_resolution_surface_results() {
    let Some(config) = maybe_test_config() else {
        eprintln!("TEST_DATABASE_URL not set; skipping support api test");
        return;
    };

    let source_url = start_mock_careers_server().await;
    let state = build_state(Arc::new(config)).await.expect("build state");
    let app = build_router(state);
    let token = register_token(app.clone()).await;

    let support_req = axum::http::Request::builder()
        .method("GET")
        .uri("/api/postings/support")
        .body(Body::empty())
        .unwrap();
    let support_resp = app.clone().oneshot(support_req).await.unwrap();
    assert_eq!(support_resp.status(), 200);
    let support_body = support_resp.into_body().collect().await.unwrap().to_bytes();
    let support_json: serde_json::Value = serde_json::from_slice(&support_body).unwrap();
    assert!(support_json["ats"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["id"] == "workday" && entry["form_dry_run_supported"] == true));

    let sync_body = serde_json::json!({
        "companies": [{"company": "Mock Resolver Co", "website_hint": source_url}],
        "indeed_searches": []
    })
    .to_string();
    let sync_req = axum::http::Request::builder()
        .method("POST")
        .uri("/api/postings/sync")
        .header("content-type", "application/json")
        .header("authorization", bearer(&token))
        .body(Body::from(sync_body))
        .unwrap();
    let sync_resp = app.oneshot(sync_req).await.unwrap();
    assert_eq!(sync_resp.status(), 200);
    let sync_body = sync_resp.into_body().collect().await.unwrap().to_bytes();
    let sync_json: serde_json::Value = serde_json::from_slice(&sync_body).unwrap();
    assert_eq!(sync_json["resolved_sources"].as_array().unwrap().len(), 1);
    assert_eq!(sync_json["unresolved_companies"].as_array().unwrap().len(), 0);
    assert_eq!(sync_json["postings"].as_array().unwrap().len(), 1);
    assert_eq!(
        sync_json["resolved_sources"][0]["resolution_method"],
        "website_hint_probe"
    );
}
