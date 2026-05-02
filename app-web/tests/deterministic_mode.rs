use std::sync::Arc;

use app_web::{build_state, config::AppConfig};

#[tokio::test]
async fn deterministic_mode_without_llm_key() {
    let Some(database_url) = std::env::var("TEST_DATABASE_URL").ok() else {
        eprintln!("TEST_DATABASE_URL not set; skipping deterministic mode test");
        return;
    };

    let cfg = AppConfig {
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
    };

    let state = build_state(Arc::new(cfg)).await.expect("state creation");
    assert!(!state.llm.enabled());
}
