use std::env;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub app_addr: String,
    pub database_url: String,
    pub export_dir: String,
    pub tectonic_bin: String,
    pub openai_base_url: String,
    pub openai_api_key: Option<String>,
    pub openai_model: String,
    pub fetch_user_agent: String,
    pub indeed_crawler_bin: String,
    pub indeed_crawler_script: String,
    pub indeed_crawler_timeout_seconds: u64,
    pub careers_resolver_bin: String,
    pub careers_resolver_script: String,
    pub careers_resolver_timeout_seconds: u64,
    pub max_batch_size: usize,
    pub auth_session_ttl_hours: i64,
    pub otp_ttl_minutes: i64,
    pub dev_log_auth_codes: bool,
}

impl AppConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            app_addr: env::var("APP_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string()),
            database_url: env::var("DATABASE_URL")?,
            export_dir: env::var("EXPORT_DIR")
                .unwrap_or_else(|_| "./artifacts/exports".to_string()),
            tectonic_bin: env::var("TECTONIC_BIN").unwrap_or_else(|_| "tectonic".to_string()),
            openai_base_url: env::var("OPENAI_BASE_URL")
                .unwrap_or_else(|_| "https://api.openai.com/v1".to_string()),
            openai_api_key: env::var("OPENAI_API_KEY")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            openai_model: env::var("OPENAI_MODEL").unwrap_or_else(|_| "gpt-4o-mini".to_string()),
            fetch_user_agent: env::var("FETCH_USER_AGENT")
                .unwrap_or_else(|_| "ohjob/0.1".to_string()),
            indeed_crawler_bin: env::var("INDEED_CRAWLER_BIN")
                .unwrap_or_else(|_| "node".to_string()),
            indeed_crawler_script: env::var("INDEED_CRAWLER_SCRIPT")
                .unwrap_or_else(|_| "crawler/indeed_crawler.mjs".to_string()),
            indeed_crawler_timeout_seconds: env::var("INDEED_CRAWLER_TIMEOUT_SECONDS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(180),
            careers_resolver_bin: env::var("CAREERS_RESOLVER_BIN")
                .unwrap_or_else(|_| "node".to_string()),
            careers_resolver_script: env::var("CAREERS_RESOLVER_SCRIPT")
                .unwrap_or_else(|_| "crawler/company_resolver.mjs".to_string()),
            careers_resolver_timeout_seconds: env::var("CAREERS_RESOLVER_TIMEOUT_SECONDS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(45),
            max_batch_size: env::var("MAX_BATCH_SIZE")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(25),
            auth_session_ttl_hours: env::var("AUTH_SESSION_TTL_HOURS")
                .ok()
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(720),
            otp_ttl_minutes: env::var("OTP_TTL_MINUTES")
                .ok()
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(10),
            dev_log_auth_codes: env::var("DEV_LOG_AUTH_CODES")
                .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
                .unwrap_or(true),
        })
    }
}
