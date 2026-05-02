pub mod ats_registry;
pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod form_fill;
pub mod ingest;
pub mod llm;
pub mod models;
pub mod postings;
pub mod routes;
pub mod templates;

use std::sync::Arc;

use anyhow::Context;
use axum::{
    extract::Request,
    http::{header, HeaderValue, Method},
    middleware::{from_fn, Next},
    response::Response,
    Router,
};
use chrono::Utc;
use config::AppConfig;
use llm::{NoopRefiner, OpenAiCompatibleRefiner};
use routes::AppState;
use sqlx::postgres::PgPoolOptions;
use tower_http::{
    cors::{Any, CorsLayer},
    services::ServeDir,
};
use tracing::info;

pub async fn build_state(config: Arc<AppConfig>) -> anyhow::Result<AppState> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await
        .context("failed to connect database")?;

    db::migrate_and_seed(&pool)
        .await
        .context("failed to migrate database")?;

    let http_client = reqwest::Client::builder()
        .user_agent(config.fetch_user_agent.clone())
        .cookie_store(true)
        .build()
        .context("failed to build http client")?;

    let llm: Arc<dyn llm::LlmRefiner> = if let Some(api_key) = config.openai_api_key.clone() {
        Arc::new(OpenAiCompatibleRefiner::new(
            http_client.clone(),
            config.openai_base_url.clone(),
            config.openai_model.clone(),
            api_key,
        ))
    } else {
        Arc::new(NoopRefiner)
    };

    let app_version = std::env::var("APP_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| format!("dev-{}", Utc::now().format("%Y%m%d%H%M%S")));

    Ok(AppState {
        pool,
        config,
        http_client,
        llm,
        app_version,
    })
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .nest_service("/static", ServeDir::new("static"))
        .merge(routes::router(state))
        .layer(from_fn(no_cache_headers))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
                .allow_headers(Any),
        )
}

async fn no_cache_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache, must-revalidate, max-age=0"),
    );
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(header::EXPIRES, HeaderValue::from_static("0"));
    response
}

pub async fn run_server() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let config = Arc::new(AppConfig::from_env().context("failed to load env config")?);
    let state = build_state(config.clone()).await?;
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind(&config.app_addr)
        .await
        .with_context(|| format!("failed to bind {}", &config.app_addr))?;
    info!(addr = %config.app_addr, "ohjob web server starting");

    axum::serve(listener, app).await.context("server error")?;

    Ok(())
}
