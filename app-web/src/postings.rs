use std::{collections::HashSet, env, fmt, process::Stdio, time::Duration};

use scraper::{ElementRef, Html as HtmlDoc, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::process::Command;
use url::Url;

use crate::ats_registry;

pub const MAX_LINKS_PER_SOURCE: usize = 100;
pub const STATUS_DISCOVERED: &str = "discovered";
pub const STATUS_INGESTED: &str = "ingested";
pub const STATUS_GENERATED: &str = "generated";
pub const STATUS_STALE: &str = "stale";

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct CompanySourceInput {
    pub company: String,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct CompanyResolverInput {
    pub company: String,
    #[serde(default)]
    pub website_hint: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct ResolvedCompanySource {
    pub company: String,
    pub source_url: String,
    pub canonical_source_url: String,
    pub adapter: String,
    pub resolution_method: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct UnresolvedCompany {
    pub company: String,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct IndeedSearchInput {
    pub query: String,
    pub location: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostingAdapter {
    Greenhouse,
    Lever,
    Ashby,
    Indeed,
    Workday,
    SmartRecruiters,
    Icims,
    Jobvite,
    Workable,
    Recruitee,
    Teamtailor,
    Personio,
    Generic,
}

impl PostingAdapter {
    pub fn as_str(self) -> &'static str {
        match self {
            PostingAdapter::Greenhouse => "greenhouse",
            PostingAdapter::Lever => "lever",
            PostingAdapter::Ashby => "ashby",
            PostingAdapter::Indeed => "indeed",
            PostingAdapter::Workday => "workday",
            PostingAdapter::SmartRecruiters => "smartrecruiters",
            PostingAdapter::Icims => "icims",
            PostingAdapter::Jobvite => "jobvite",
            PostingAdapter::Workable => "workable",
            PostingAdapter::Recruitee => "recruitee",
            PostingAdapter::Teamtailor => "teamtailor",
            PostingAdapter::Personio => "personio",
            PostingAdapter::Generic => "generic",
        }
    }

    pub fn from_id(input: &str) -> Option<Self> {
        Some(match input {
            "greenhouse" => PostingAdapter::Greenhouse,
            "lever" => PostingAdapter::Lever,
            "ashby" => PostingAdapter::Ashby,
            "indeed" => PostingAdapter::Indeed,
            "workday" => PostingAdapter::Workday,
            "smartrecruiters" => PostingAdapter::SmartRecruiters,
            "icims" => PostingAdapter::Icims,
            "jobvite" => PostingAdapter::Jobvite,
            "workable" => PostingAdapter::Workable,
            "recruitee" => PostingAdapter::Recruitee,
            "teamtailor" => PostingAdapter::Teamtailor,
            "personio" => PostingAdapter::Personio,
            "generic" => PostingAdapter::Generic,
            _ => return None,
        })
    }
}

impl fmt::Display for PostingAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPosting {
    pub company: String,
    pub title: String,
    pub source_url: String,
    pub apply_url: String,
    pub canonical_apply_url: String,
    pub adapter: PostingAdapter,
}

#[derive(Debug, Error)]
pub enum PostingError {
    #[error("line {line}: expected 'Company | URL'")]
    InvalidSourceLine { line: usize },
    #[error("line {line}: expected 'Company' or 'Company | website'")]
    InvalidCompanyLine { line: usize },
    #[error("line {line}: company is required")]
    MissingCompany { line: usize },
    #[error("line {line}: url is required")]
    MissingUrl { line: usize },
    #[error("line {line}: website hint is required when using 'Company | website'")]
    MissingWebsiteHint { line: usize },
    #[error("indeed search query is required")]
    MissingIndeedQuery,
    #[error("indeed search location is required")]
    MissingIndeedLocation,
    #[error("invalid url: {0}")]
    InvalidUrl(String),
    #[error("unsupported url scheme: {0}")]
    UnsupportedScheme(String),
    #[error("failed to parse postings html: {0}")]
    Html(String),
    #[error("failed to fetch source url: {0}")]
    Fetch(String),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum IndeedCrawlerPayload {
    Response { postings: Vec<IndeedCrawlerPosting> },
    Postings(Vec<IndeedCrawlerPosting>),
}

#[derive(Debug, Deserialize)]
struct IndeedCrawlerPosting {
    pub company: String,
    pub title: String,
    pub apply_url: String,
    #[serde(default)]
    pub source_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum CompanyResolverPayload {
    Response {
        #[serde(default)]
        resolved: Option<CompanyResolverResolved>,
        #[serde(default)]
        unresolved: Option<CompanyResolverUnresolved>,
    },
    Resolved(CompanyResolverResolved),
    Unresolved(CompanyResolverUnresolved),
}

#[derive(Debug, Deserialize)]
struct CompanyResolverResolved {
    pub company: String,
    pub source_url: String,
    pub adapter: String,
    pub resolution_method: String,
}

#[derive(Debug, Deserialize)]
struct CompanyResolverUnresolved {
    pub company: String,
    pub reason: String,
}

pub fn parse_source_lines(input: &str) -> Result<Vec<CompanySourceInput>, PostingError> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        let Some((company, url)) = line.split_once('|') else {
            return Err(PostingError::InvalidSourceLine { line: line_no });
        };
        let company = company.trim();
        let url = url.trim();
        if company.is_empty() {
            return Err(PostingError::MissingCompany { line: line_no });
        }
        if url.is_empty() {
            return Err(PostingError::MissingUrl { line: line_no });
        }
        let canonical = canonicalize_url(url)?;
        if seen.insert(canonical) {
            out.push(CompanySourceInput {
                company: company.to_string(),
                url: url.to_string(),
            });
        }
    }

    Ok(out)
}

pub fn parse_company_lines(input: &str) -> Result<Vec<CompanyResolverInput>, PostingError> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        let (company, website_hint) = if let Some((company, website_hint)) = line.split_once('|') {
            let company = company.trim();
            let website_hint = website_hint.trim();
            if company.is_empty() {
                return Err(PostingError::MissingCompany { line: line_no });
            }
            if website_hint.is_empty() {
                return Err(PostingError::MissingWebsiteHint { line: line_no });
            }
            (company, Some(website_hint.to_string()))
        } else {
            if line.contains("http://") || line.contains("https://") {
                return Err(PostingError::InvalidCompanyLine { line: line_no });
            }
            (line, None)
        };

        if company.trim().is_empty() {
            return Err(PostingError::MissingCompany { line: line_no });
        }

        let dedupe_key = format!(
            "{}|{}",
            company.trim().to_ascii_lowercase(),
            website_hint
                .as_deref()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        );
        if seen.insert(dedupe_key) {
            out.push(CompanyResolverInput {
                company: company.trim().to_string(),
                website_hint,
            });
        }
    }

    Ok(out)
}

pub fn validate_indeed_search(search: &IndeedSearchInput) -> Result<(), PostingError> {
    if search.query.trim().is_empty() {
        return Err(PostingError::MissingIndeedQuery);
    }
    if search.location.trim().is_empty() {
        return Err(PostingError::MissingIndeedLocation);
    }
    Ok(())
}

pub fn indeed_search_source_company(search: &IndeedSearchInput) -> String {
    format!(
        "Indeed: {} @ {}",
        normalize_title(search.query.trim()),
        normalize_title(search.location.trim())
    )
}

pub fn indeed_search_url(search: &IndeedSearchInput) -> Result<String, PostingError> {
    validate_indeed_search(search)?;
    let mut url = Url::parse("https://www.indeed.com/jobs")
        .map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
    url.query_pairs_mut()
        .append_pair("q", search.query.trim())
        .append_pair("l", search.location.trim())
        .append_pair("sort", "date");
    Ok(url.to_string())
}

pub fn detect_adapter(input: &str) -> PostingAdapter {
    let Ok(url) = Url::parse(input) else {
        return PostingAdapter::Generic;
    };
    detect_adapter_for_url(&url)
}

pub fn canonicalize_url(input: &str) -> Result<String, PostingError> {
    let mut url = Url::parse(input).map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
    match url.scheme() {
        "http" | "https" => {}
        other => return Err(PostingError::UnsupportedScheme(other.to_string())),
    }

    if let Some(canonical) = canonicalize_indeed_job_url(&url)? {
        return Ok(canonical);
    }

    if let Some(canonical) = canonicalize_specialized_ats_url(&url)? {
        return Ok(canonical);
    }

    url.set_fragment(None);
    trim_trailing_slash(&mut url);

    let mut query_pairs = url
        .query_pairs()
        .filter(|(key, _)| !is_tracking_query_key(key))
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .filter(|(key, value)| !(key.is_empty() && value.is_empty()))
        .collect::<Vec<_>>();
    query_pairs.sort();
    url.set_query(None);
    if !query_pairs.is_empty() {
        url.query_pairs_mut().extend_pairs(query_pairs.iter());
    }

    Ok(url.to_string())
}

fn canonicalize_specialized_ats_url(url: &Url) -> Result<Option<String>, PostingError> {
    let adapter = detect_adapter_for_url(url);
    let should_strip_all_query = match adapter {
        PostingAdapter::Greenhouse => {
            url.path().to_ascii_lowercase().contains("/jobs/")
                || url.query().is_some_and(|query| query.contains("gh_jid="))
        }
        PostingAdapter::Lever => is_lever_job_path(url),
        PostingAdapter::Ashby => is_ashby_job_path(url),
        PostingAdapter::Workday => is_workday_job_path(url),
        PostingAdapter::SmartRecruiters => is_smartrecruiters_job_path(url),
        PostingAdapter::Icims => is_icims_job_path(url),
        PostingAdapter::Jobvite => is_jobvite_job_path(url),
        PostingAdapter::Workable => is_workable_job_path(url),
        PostingAdapter::Recruitee => is_recruitee_job_path(url),
        PostingAdapter::Teamtailor => is_teamtailor_job_path(url),
        PostingAdapter::Personio => is_personio_job_path(url),
        PostingAdapter::Indeed | PostingAdapter::Generic => false,
    };

    if !should_strip_all_query {
        return Ok(None);
    }

    let mut canonical = url.clone();
    canonical.set_fragment(None);
    trim_trailing_slash(&mut canonical);
    canonical.set_query(None);
    Ok(Some(canonical.to_string()))
}

fn trim_trailing_slash(url: &mut Url) {
    let path = url.path().to_string();
    if path.len() > 1 && path.ends_with('/') {
        url.set_path(path.trim_end_matches('/'));
    }
}

fn canonicalize_indeed_job_url(url: &Url) -> Result<Option<String>, PostingError> {
    if detect_adapter_for_url(url) != PostingAdapter::Indeed {
        return Ok(None);
    }
    let Some(job_key) = indeed_job_key(url) else {
        return Ok(None);
    };
    let host = url.host_str().unwrap_or("www.indeed.com");
    let mut canonical = Url::parse(&format!("{}://{host}/viewjob", url.scheme()))
        .map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
    canonical.query_pairs_mut().append_pair("jk", &job_key);
    Ok(Some(canonical.to_string()))
}

pub async fn fetch_source_html(
    client: &reqwest::Client,
    user_agent: &str,
    source_url: &str,
) -> Result<String, PostingError> {
    let response = client
        .get(source_url)
        .header("User-Agent", user_agent)
        .send()
        .await
        .map_err(|err| PostingError::Fetch(err.to_string()))?;
    let final_url = response.url().clone();
    if !response.status().is_success() {
        return Err(PostingError::Fetch(format!(
            "{} returned {}",
            source_url,
            response.status()
        )));
    }
    let html = response
        .text()
        .await
        .map_err(|err| PostingError::Fetch(err.to_string()))?;

    if let Some(board_html) =
        fetch_greenhouse_embedded_board(client, user_agent, &final_url, &html).await?
    {
        return Ok(board_html);
    }

    if let Some(specialized_html) =
        fetch_specialized_source_html(client, user_agent, &final_url, &html).await?
    {
        return Ok(specialized_html);
    }

    Ok(html)
}

pub async fn fetch_indeed_search_postings(
    crawler_bin: &str,
    crawler_script: &str,
    timeout_seconds: u64,
    search: &IndeedSearchInput,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    validate_indeed_search(search)?;
    let source_url = indeed_search_url(search)?;
    let mut command = Command::new(crawler_bin);
    command
        .arg(crawler_script)
        .arg("--query")
        .arg(search.query.trim())
        .arg("--location")
        .arg(search.location.trim())
        .arg("--source-url")
        .arg(&source_url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = tokio::time::timeout(
        Duration::from_secs(timeout_seconds.max(1)),
        command.output(),
    )
    .await
    .map_err(|_| PostingError::Fetch("indeed crawler timed out".to_string()))?
    .map_err(|err| PostingError::Fetch(format!("failed to run indeed crawler: {err}")))?;

    if !output.status.success() {
        return Err(PostingError::Fetch(format!(
            "indeed crawler exited with {}; stderr: {}",
            output.status,
            redact_sensitive(&String::from_utf8_lossy(&output.stderr))
        )));
    }

    let payload =
        serde_json::from_slice::<IndeedCrawlerPayload>(&output.stdout).map_err(|err| {
            PostingError::Fetch(format!(
                "failed to parse indeed crawler output: {err}; stderr: {}",
                redact_sensitive(&String::from_utf8_lossy(&output.stderr))
            ))
        })?;
    let crawler_postings = match payload {
        IndeedCrawlerPayload::Response { postings } => postings,
        IndeedCrawlerPayload::Postings(postings) => postings,
    };

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for posting in crawler_postings {
        let title = normalize_title(&posting.title);
        let company = normalize_title(&posting.company);
        if title.is_empty() || company.is_empty() {
            continue;
        }
        let apply_url = Url::parse(posting.apply_url.trim())
            .map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
        if !matches!(apply_url.scheme(), "http" | "https") {
            continue;
        }
        let canonical_apply_url = canonicalize_url(apply_url.as_str())?;
        if !seen.insert(canonical_apply_url.clone()) {
            continue;
        }

        let posting_source_url = posting
            .source_url
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(&source_url);

        out.push(DiscoveredPosting {
            company,
            title,
            source_url: posting_source_url.to_string(),
            apply_url: apply_url.to_string(),
            canonical_apply_url,
            adapter: PostingAdapter::Indeed,
        });
    }

    Ok(out)
}

pub async fn resolve_company_source(
    resolver_bin: &str,
    resolver_script: &str,
    timeout_seconds: u64,
    input: &CompanyResolverInput,
) -> Result<Result<ResolvedCompanySource, UnresolvedCompany>, PostingError> {
    let mut command = Command::new(resolver_bin);
    command
        .arg(resolver_script)
        .arg("--company")
        .arg(input.company.trim())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if let Some(website_hint) = input.website_hint.as_deref().filter(|value| !value.trim().is_empty()) {
        command.arg("--website-hint").arg(website_hint.trim());
    }

    let output = tokio::time::timeout(
        Duration::from_secs(timeout_seconds.max(1)),
        command.output(),
    )
    .await
    .map_err(|_| PostingError::Fetch("company resolver timed out".to_string()))?
    .map_err(|err| PostingError::Fetch(format!("failed to run company resolver: {err}")))?;

    if !output.status.success() {
        return Err(PostingError::Fetch(format!(
            "company resolver exited with {}; stderr: {}",
            output.status,
            redact_sensitive(&String::from_utf8_lossy(&output.stderr))
        )));
    }

    let payload = serde_json::from_slice::<CompanyResolverPayload>(&output.stdout).map_err(|err| {
        PostingError::Fetch(format!(
            "failed to parse company resolver output: {err}; stderr: {}",
            redact_sensitive(&String::from_utf8_lossy(&output.stderr))
        ))
    })?;

    match payload {
        CompanyResolverPayload::Resolved(resolved) => Ok(Ok(ResolvedCompanySource {
            company: normalize_title(&resolved.company),
            canonical_source_url: canonicalize_url(resolved.source_url.trim())?,
            source_url: resolved.source_url,
            adapter: resolved.adapter,
            resolution_method: resolved.resolution_method,
        })),
        CompanyResolverPayload::Unresolved(unresolved) => Ok(Err(UnresolvedCompany {
            company: normalize_title(&unresolved.company),
            reason: unresolved.reason,
        })),
        CompanyResolverPayload::Response {
            resolved: Some(resolved),
            unresolved: _,
        } => Ok(Ok(ResolvedCompanySource {
            company: normalize_title(&resolved.company),
            canonical_source_url: canonicalize_url(resolved.source_url.trim())?,
            source_url: resolved.source_url,
            adapter: resolved.adapter,
            resolution_method: resolved.resolution_method,
        })),
        CompanyResolverPayload::Response {
            resolved: _,
            unresolved: Some(unresolved),
        } => Ok(Err(UnresolvedCompany {
            company: normalize_title(&unresolved.company),
            reason: unresolved.reason,
        })),
        CompanyResolverPayload::Response {
            resolved: None,
            unresolved: None,
        } => Err(PostingError::Fetch(
            "company resolver returned neither resolved nor unresolved payload".to_string(),
        )),
    }
}

pub fn extract_postings_from_html(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    let source = Url::parse(source_url).map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
    let source_adapter = detect_adapter_for_url(&source);
    let cap = cap.max(1);

    let structured = extract_structured_postings(company, source_url, html, source_adapter, cap)?;
    if !structured.is_empty() {
        return Ok(structured);
    }

    let postings = match source_adapter {
        PostingAdapter::Greenhouse => extract_greenhouse_postings(company, source_url, html, cap)?,
        PostingAdapter::Lever => extract_lever_postings(company, source_url, html, cap)?,
        PostingAdapter::Ashby => extract_ashby_postings(company, source_url, html, cap)?,
        PostingAdapter::Indeed => extract_indeed_postings(company, source_url, html, cap)?,
        PostingAdapter::Workday => extract_workday_postings(company, source_url, html, cap)?,
        PostingAdapter::SmartRecruiters => {
            extract_smartrecruiters_postings(company, source_url, html, cap)?
        }
        PostingAdapter::Icims => extract_icims_postings(company, source_url, html, cap)?,
        PostingAdapter::Jobvite => extract_jobvite_postings(company, source_url, html, cap)?,
        PostingAdapter::Workable => extract_workable_postings(company, source_url, html, cap)?,
        PostingAdapter::Recruitee => extract_recruitee_postings(company, source_url, html, cap)?,
        PostingAdapter::Teamtailor => extract_teamtailor_postings(company, source_url, html, cap)?,
        PostingAdapter::Personio => extract_personio_postings(company, source_url, html, cap)?,
        PostingAdapter::Generic => extract_generic_anchor_postings(company, source_url, html, cap)?,
    };
    if !postings.is_empty() {
        return Ok(postings);
    }

    if source_adapter != PostingAdapter::Generic {
        return extract_generic_anchor_postings(company, source_url, html, cap);
    }

    Ok(Vec::new())
}

fn extract_greenhouse_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Greenhouse)
}

fn extract_lever_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Lever)
}

fn extract_indeed_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Indeed)
}

fn extract_workday_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    let postings = extract_workday_postings_from_api_json(company, source_url, html, cap)?;
    if !postings.is_empty() {
        return Ok(postings);
    }
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Workday)
}

fn extract_smartrecruiters_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::SmartRecruiters)
}

fn extract_icims_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Icims)
}

fn extract_jobvite_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Jobvite)
}

fn extract_workable_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    let postings = extract_workable_postings_from_api_json(company, source_url, html, cap)?;
    if !postings.is_empty() {
        return Ok(postings);
    }
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Workable)
}

fn extract_recruitee_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Recruitee)
}

fn extract_teamtailor_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Teamtailor)
}

fn extract_personio_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Personio)
}

fn extract_generic_anchor_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    extract_anchor_postings(company, source_url, html, cap, PostingAdapter::Generic)
}

fn extract_anchor_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
    source_adapter: PostingAdapter,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    let source = Url::parse(source_url).map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
    let document = HtmlDoc::parse_document(html);
    let selector = Selector::parse("a[href]").map_err(|err| PostingError::Html(err.to_string()))?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for element in document.select(&selector) {
        if out.len() >= cap {
            break;
        }
        let Some(href) = element.value().attr("href") else {
            continue;
        };
        let Ok(apply_url) = source.join(href.trim()) else {
            continue;
        };
        if !matches!(apply_url.scheme(), "http" | "https") {
            continue;
        }

        let link_adapter = detect_adapter_for_url(&apply_url);
        let effective_adapter = if link_adapter == PostingAdapter::Generic {
            source_adapter
        } else {
            link_adapter
        };
        let title = match title_for_anchor(&element, effective_adapter)
            .or_else(|| element.value().attr("title").map(normalize_title))
            .or_else(|| element.value().attr("aria-label").map(normalize_title))
            .filter(|title| !title.is_empty())
        {
            Some(title) => title,
            None if requires_nonempty_anchor_title(effective_adapter) => continue,
            None => title_from_url(&apply_url),
        };

        if !is_candidate_job_link(&source, &apply_url, &title, effective_adapter) {
            continue;
        }

        let canonical_apply_url = canonicalize_url(apply_url.as_str())?;
        if !seen.insert(canonical_apply_url.clone()) {
            continue;
        }

        out.push(DiscoveredPosting {
            company: company.trim().to_string(),
            title,
            source_url: source_url.to_string(),
            apply_url: apply_url.to_string(),
            canonical_apply_url,
            adapter: effective_adapter,
        });
    }

    Ok(out)
}

fn requires_nonempty_anchor_title(adapter: PostingAdapter) -> bool {
    !matches!(adapter, PostingAdapter::Ashby | PostingAdapter::Generic)
}

fn extract_structured_postings(
    company: &str,
    source_url: &str,
    html: &str,
    adapter: PostingAdapter,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    let document = HtmlDoc::parse_document(html);
    let selector = Selector::parse(r#"script[type="application/ld+json"]"#)
        .map_err(|err| PostingError::Html(err.to_string()))?;
    let source = Url::parse(source_url).map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for script in document.select(&selector) {
        if out.len() >= cap {
            break;
        }
        let json = script.text().collect::<Vec<_>>().join(" ");
        if json.trim().is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) else {
            continue;
        };
        collect_structured_postings_from_value(
            &value,
            company,
            &source,
            adapter,
            cap,
            &mut seen,
            &mut out,
        )?;
    }

    Ok(out)
}

fn collect_structured_postings_from_value(
    value: &serde_json::Value,
    fallback_company: &str,
    source: &Url,
    adapter: PostingAdapter,
    cap: usize,
    seen: &mut HashSet<String>,
    out: &mut Vec<DiscoveredPosting>,
) -> Result<(), PostingError> {
    if out.len() >= cap {
        return Ok(());
    }

    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                if out.len() >= cap {
                    break;
                }
                collect_structured_postings_from_value(
                    item,
                    fallback_company,
                    source,
                    adapter,
                    cap,
                    seen,
                    out,
                )?;
            }
        }
        serde_json::Value::Object(map) => {
            if looks_like_job_posting(map) {
                if let Some(posting) = posting_from_structured_object(map, fallback_company, source, adapter)? {
                    if seen.insert(posting.canonical_apply_url.clone()) {
                        out.push(posting);
                    }
                }
            }
            for nested_key in ["itemListElement", "mainEntity", "hasPart", "jobs", "jobPostings"] {
                if let Some(nested) = map.get(nested_key) {
                    collect_structured_postings_from_value(
                        nested,
                        fallback_company,
                        source,
                        adapter,
                        cap,
                        seen,
                        out,
                    )?;
                }
            }
            if let Some(item) = map.get("item") {
                collect_structured_postings_from_value(
                    item,
                    fallback_company,
                    source,
                    adapter,
                    cap,
                    seen,
                    out,
                )?;
            }
        }
        _ => {}
    }

    Ok(())
}

fn looks_like_job_posting(map: &serde_json::Map<String, serde_json::Value>) -> bool {
    map.get("@type")
        .map(value_contains_jobposting)
        .unwrap_or(false)
        || (map.contains_key("title") || map.contains_key("name")) && map.contains_key("url")
}

fn value_contains_jobposting(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(text) => text.eq_ignore_ascii_case("JobPosting"),
        serde_json::Value::Array(values) => values.iter().any(value_contains_jobposting),
        _ => false,
    }
}

fn posting_from_structured_object(
    map: &serde_json::Map<String, serde_json::Value>,
    fallback_company: &str,
    source: &Url,
    adapter: PostingAdapter,
) -> Result<Option<DiscoveredPosting>, PostingError> {
    let Some(url_text) = string_field(map, "url")
        .or_else(|| string_field(map, "applyUrl"))
        .or_else(|| map.get("item").and_then(|item| item.get("url")).and_then(serde_json::Value::as_str))
    else {
        return Ok(None);
    };
    let Ok(apply_url) = source.join(url_text.trim()) else {
        return Ok(None);
    };
    let title = string_field(map, "title")
        .or_else(|| string_field(map, "name"))
        .map(normalize_title)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| title_from_url(&apply_url));
    let company = map
        .get("hiringOrganization")
        .and_then(|value| value.get("name"))
        .and_then(serde_json::Value::as_str)
        .map(normalize_title)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback_company.trim().to_string());
    let effective_adapter = if adapter == PostingAdapter::Generic {
        detect_adapter_for_url(&apply_url)
    } else {
        adapter
    };
    if !is_candidate_job_link(source, &apply_url, &title, effective_adapter) {
        return Ok(None);
    }
    Ok(Some(DiscoveredPosting {
        company,
        title,
        source_url: source.to_string(),
        apply_url: apply_url.to_string(),
        canonical_apply_url: canonicalize_url(apply_url.as_str())?,
        adapter: effective_adapter,
    }))
}

fn string_field<'a>(map: &'a serde_json::Map<String, serde_json::Value>, key: &str) -> Option<&'a str> {
    map.get(key).and_then(serde_json::Value::as_str)
}

async fn fetch_greenhouse_embedded_board(
    client: &reqwest::Client,
    user_agent: &str,
    page_url: &Url,
    html_or_js: &str,
) -> Result<Option<String>, PostingError> {
    let Some(board_uri) = extract_greenhouse_board_uri(page_url, html_or_js) else {
        return Ok(None);
    };

    let response = client
        .get(board_uri.as_str())
        .header("User-Agent", user_agent)
        .send()
        .await
        .map_err(|err| PostingError::Fetch(err.to_string()))?;
    if !response.status().is_success() {
        return Err(PostingError::Fetch(format!(
            "{} returned {}",
            board_uri,
            response.status()
        )));
    }

    response
        .text()
        .await
        .map(Some)
        .map_err(|err| PostingError::Fetch(err.to_string()))
}

async fn fetch_specialized_source_html(
    client: &reqwest::Client,
    user_agent: &str,
    page_url: &Url,
    html: &str,
) -> Result<Option<String>, PostingError> {
    match detect_adapter_for_url(page_url) {
        PostingAdapter::Workday => fetch_workday_jobs_json(client, user_agent, page_url, html).await,
        PostingAdapter::Icims => fetch_icims_iframe_html(client, user_agent, page_url, html).await,
        PostingAdapter::Workable => fetch_workable_jobs_json(client, user_agent, page_url).await,
        _ => Ok(None),
    }
}

async fn fetch_workday_jobs_json(
    _client: &reqwest::Client,
    user_agent: &str,
    page_url: &Url,
    html: &str,
) -> Result<Option<String>, PostingError> {
    let Some((approot_endpoint, jobs_endpoint)) = workday_jobs_endpoints(page_url, html) else {
        return Ok(None);
    };

    let workday_client = reqwest::Client::builder()
        .user_agent(user_agent)
        .cookie_store(true)
        .build()
        .map_err(|err| PostingError::Fetch(err.to_string()))?;

    let page_response = workday_client
        .get(page_url.as_str())
        .header("User-Agent", user_agent)
        .send()
        .await
        .map_err(|err| PostingError::Fetch(err.to_string()))?;
    if !page_response.status().is_success() {
        return Ok(None);
    }

    let approot_response = workday_client
        .get(approot_endpoint.as_str())
        .header("User-Agent", user_agent)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|err| PostingError::Fetch(err.to_string()))?;
    if !approot_response.status().is_success() {
        return Ok(None);
    }

    let response = workday_client
        .post(jobs_endpoint.as_str())
        .header("User-Agent", user_agent)
        .header("Accept", "application/json")
        .header(
            "Accept-Language",
            quoted_value_after(html, "requestLocale:")
                .unwrap_or_else(|| "en-US".to_string()),
        )
        .header("Referer", page_url.as_str())
        .json(&serde_json::json!({
            "appliedFacets": {},
            "limit": MAX_LINKS_PER_SOURCE,
            "offset": 0,
            "searchText": "",
        }))
        .send()
        .await
        .map_err(|err| PostingError::Fetch(err.to_string()))?;
    if !response.status().is_success() {
        return Ok(None);
    }
    response
        .text()
        .await
        .map(Some)
        .map_err(|err| PostingError::Fetch(err.to_string()))
}

async fn fetch_icims_iframe_html(
    client: &reqwest::Client,
    user_agent: &str,
    page_url: &Url,
    html: &str,
) -> Result<Option<String>, PostingError> {
    let Some(iframe_url) = extract_icims_iframe_url(page_url, html) else {
        return Ok(None);
    };

    let response = client
        .get(iframe_url.as_str())
        .header("User-Agent", user_agent)
        .send()
        .await
        .map_err(|err| PostingError::Fetch(err.to_string()))?;
    if !response.status().is_success() {
        return Ok(None);
    }
    response
        .text()
        .await
        .map(Some)
        .map_err(|err| PostingError::Fetch(err.to_string()))
}

async fn fetch_workable_jobs_json(
    client: &reqwest::Client,
    user_agent: &str,
    page_url: &Url,
) -> Result<Option<String>, PostingError> {
    let Some(account_slug) = workable_account_slug(page_url) else {
        return Ok(None);
    };
    let endpoint = format!(
        "https://apply.workable.com/api/v3/accounts/{account_slug}/jobs"
    );
    let response = client
        .post(&endpoint)
        .header("User-Agent", user_agent)
        .header("Accept", "application/json, text/plain, */*")
        .header("Referer", page_url.as_str())
        .json(&serde_json::json!({
            "query": "",
            "department": [],
            "location": [],
            "workplace": [],
            "worktype": [],
        }))
        .send()
        .await
        .map_err(|err| PostingError::Fetch(err.to_string()))?;
    if !response.status().is_success() {
        return Ok(None);
    }
    response
        .text()
        .await
        .map(Some)
        .map_err(|err| PostingError::Fetch(err.to_string()))
}

pub fn extract_greenhouse_board_uri(page_url: &Url, html_or_js: &str) -> Option<Url> {
    if let Some(uri) = parse_greenhouse_board_uri_from_js(html_or_js) {
        return Url::parse(&uri).ok();
    }

    let document = HtmlDoc::parse_document(html_or_js);
    let selector = Selector::parse("script[src]").ok()?;
    for script in document.select(&selector) {
        let src = script.value().attr("src")?.trim();
        if !src.contains("/embed/job_board/js?for=") || !src.contains("greenhouse.io") {
            continue;
        }
        let js_url = page_url.join(src).ok()?;
        let company = js_url
            .query_pairs()
            .find(|(key, _)| key == "for")
            .map(|(_, value)| value.into_owned())?;
        return Url::parse(&format!(
            "https://job-boards.greenhouse.io/embed/job_board?for={company}"
        ))
        .ok();
    }

    None
}

fn extract_icims_iframe_url(page_url: &Url, html: &str) -> Option<Url> {
    if page_url.path().to_ascii_lowercase().contains("/jobs/search") {
        let mut iframe_url = page_url.clone();
        iframe_url.query_pairs_mut().append_pair("in_iframe", "1");
        return Some(iframe_url);
    }
    let document = HtmlDoc::parse_document(html);
    let selector = Selector::parse("iframe[src]").ok()?;
    for frame in document.select(&selector) {
        let src = frame.value().attr("src")?.trim();
        if !src.contains("in_iframe=1") {
            continue;
        }
        return page_url.join(src).ok();
    }
    if let Some(src) = quoted_value_after(html, "icimsFrame.src =") {
        if src.contains("in_iframe=1") {
            let normalized = src.replace(r"\/", "/");
            return page_url.join(&normalized).ok().or_else(|| Url::parse(&normalized).ok());
        }
    }
    None
}

fn parse_greenhouse_board_uri_from_js(js: &str) -> Option<String> {
    let marker = "boardURI:";
    let start = js.find(marker)? + marker.len();
    let rest = js[start..].trim_start();
    let quote = rest.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let rest = &rest[quote.len_utf8()..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

fn quoted_value_after(input: &str, marker: &str) -> Option<String> {
    let start = input.find(marker)? + marker.len();
    let rest = input[start..].trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &rest[quote.len_utf8()..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

fn workday_jobs_endpoints(page_url: &Url, html: &str) -> Option<(Url, Url)> {
    let tenant = quoted_value_after(html, "tenant:")?;
    let site_id = quoted_value_after(html, "siteId:")?;
    let approot = page_url
        .join(&format!("/wday/cxs/{tenant}/{site_id}/approot"))
        .ok()?;
    let jobs = page_url
        .join(&format!("/wday/cxs/{tenant}/{site_id}/jobs"))
        .ok()?;
    Some((approot, jobs))
}

fn workable_account_slug(page_url: &Url) -> Option<String> {
    page_url
        .path_segments()?
        .find(|segment| !segment.trim().is_empty())
        .map(|segment| segment.to_string())
}

fn extract_ashby_postings(
    company: &str,
    source_url: &str,
    html: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    let Some(app_data) = extract_ashby_app_data(html)? else {
        return Ok(Vec::new());
    };
    let Some(postings) = app_data
        .pointer("/jobBoard/jobPostings")
        .and_then(serde_json::Value::as_array)
    else {
        return Ok(Vec::new());
    };

    let source = Url::parse(source_url).map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for posting in postings {
        if out.len() >= cap.max(1) {
            break;
        }
        if posting
            .get("isListed")
            .and_then(serde_json::Value::as_bool)
            .is_some_and(|listed| !listed)
        {
            continue;
        }
        let Some(id) = posting.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(title) = posting.get("title").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let apply_url = source
            .join(&format!("{}/{}", source.path().trim_end_matches('/'), id))
            .map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
        let canonical_apply_url = canonicalize_url(apply_url.as_str())?;
        if !seen.insert(canonical_apply_url.clone()) {
            continue;
        }

        out.push(DiscoveredPosting {
            company: company.trim().to_string(),
            title: normalize_title(title),
            source_url: source_url.to_string(),
            apply_url: apply_url.to_string(),
            canonical_apply_url,
            adapter: PostingAdapter::Ashby,
        });
    }

    Ok(out)
}

fn extract_workday_postings_from_api_json(
    company: &str,
    source_url: &str,
    json: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    let value = match serde_json::from_str::<serde_json::Value>(json) {
        Ok(value) => value,
        Err(_) => return Ok(Vec::new()),
    };
    let Some(postings) = value.get("jobPostings").and_then(serde_json::Value::as_array) else {
        return Ok(Vec::new());
    };

    let source = Url::parse(source_url).map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for posting in postings {
        if out.len() >= cap.max(1) {
            break;
        }
        let Some(map) = posting.as_object() else {
            continue;
        };
        let Some(external_path) = string_field(map, "externalPath") else {
            continue;
        };
        let Ok(apply_url) = source.join(external_path.trim()) else {
            continue;
        };
        let title = string_field(map, "title")
            .map(normalize_title)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| title_from_url(&apply_url));
        if !is_workday_job_path(&apply_url) {
            continue;
        }
        let canonical_apply_url = canonicalize_url(apply_url.as_str())?;
        if !seen.insert(canonical_apply_url.clone()) {
            continue;
        }
        out.push(DiscoveredPosting {
            company: company.trim().to_string(),
            title,
            source_url: source_url.to_string(),
            apply_url: apply_url.to_string(),
            canonical_apply_url,
            adapter: PostingAdapter::Workday,
        });
    }

    Ok(out)
}

fn extract_workable_postings_from_api_json(
    company: &str,
    source_url: &str,
    json: &str,
    cap: usize,
) -> Result<Vec<DiscoveredPosting>, PostingError> {
    let value = match serde_json::from_str::<serde_json::Value>(json) {
        Ok(value) => value,
        Err(_) => return Ok(Vec::new()),
    };
    let Some(results) = value.get("results").and_then(serde_json::Value::as_array) else {
        return Ok(Vec::new());
    };

    let source = Url::parse(source_url).map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
    let Some(account_slug) = workable_account_slug(&source) else {
        return Ok(Vec::new());
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for result in results {
        if out.len() >= cap.max(1) {
            break;
        }
        let Some(map) = result.as_object() else {
            continue;
        };
        if map
            .get("isInternal")
            .and_then(serde_json::Value::as_bool)
            .is_some_and(|internal| internal)
        {
            continue;
        }
        if map
            .get("state")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|state| state != "published")
        {
            continue;
        }
        let Some(shortcode) = string_field(map, "shortcode").filter(|value| !value.trim().is_empty()) else {
            continue;
        };
        let apply_url = source
            .join(&format!("/{account_slug}/j/{shortcode}"))
            .map_err(|err| PostingError::InvalidUrl(err.to_string()))?;
        let title = string_field(map, "title")
            .map(normalize_title)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| title_from_url(&apply_url));
        if !is_workable_job_path(&apply_url) {
            continue;
        }
        let canonical_apply_url = canonicalize_url(apply_url.as_str())?;
        if !seen.insert(canonical_apply_url.clone()) {
            continue;
        }
        out.push(DiscoveredPosting {
            company: company.trim().to_string(),
            title,
            source_url: source_url.to_string(),
            apply_url: apply_url.to_string(),
            canonical_apply_url,
            adapter: PostingAdapter::Workable,
        });
    }

    Ok(out)
}

fn extract_ashby_app_data(html: &str) -> Result<Option<serde_json::Value>, PostingError> {
    let marker = "window.__appData = ";
    let Some(start) = html.find(marker).map(|idx| idx + marker.len()) else {
        return Ok(None);
    };
    let Some(end) = balanced_json_object_end(html, start) else {
        return Err(PostingError::Html(
            "failed to locate Ashby app data object end".to_string(),
        ));
    };
    serde_json::from_str(&html[start..end])
        .map(Some)
        .map_err(|err| PostingError::Html(format!("failed to parse Ashby app data: {err}")))
}

fn balanced_json_object_end(input: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in input[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(start + offset + ch.len_utf8());
                }
            }
            _ => {}
        }
    }
    None
}

fn detect_adapter_for_url(url: &Url) -> PostingAdapter {
    ats_registry::detect_adapter_id(url)
        .and_then(PostingAdapter::from_id)
        .unwrap_or(PostingAdapter::Generic)
}

fn indeed_job_key(url: &Url) -> Option<String> {
    if detect_adapter_for_url(url) != PostingAdapter::Indeed {
        return None;
    }
    url.query_pairs()
        .find(|(key, value)| key == "jk" && !value.trim().is_empty())
        .map(|(_, value)| value.into_owned())
}

fn is_candidate_job_link(
    source: &Url,
    apply_url: &Url,
    title: &str,
    adapter: PostingAdapter,
) -> bool {
    if source.as_str() == apply_url.as_str() {
        return false;
    }
    if is_obvious_non_job_url(apply_url) {
        return false;
    }

    match adapter {
        PostingAdapter::Greenhouse => {
            let path = apply_url.path().to_ascii_lowercase();
            path.contains("/jobs/") || apply_url.query().is_some_and(|q| q.contains("gh_jid="))
        }
        PostingAdapter::Lever => is_lever_job_path(apply_url),
        PostingAdapter::Ashby => is_ashby_job_path(apply_url),
        PostingAdapter::Indeed => indeed_job_key(apply_url).is_some(),
        PostingAdapter::Workday => is_workday_job_path(apply_url),
        PostingAdapter::SmartRecruiters => is_smartrecruiters_job_path(apply_url),
        PostingAdapter::Icims => is_icims_job_path(apply_url),
        PostingAdapter::Jobvite => is_jobvite_job_path(apply_url),
        PostingAdapter::Workable => is_workable_job_path(apply_url),
        PostingAdapter::Recruitee => is_recruitee_job_path(apply_url),
        PostingAdapter::Teamtailor => is_teamtailor_job_path(apply_url),
        PostingAdapter::Personio => is_personio_job_path(apply_url),
        PostingAdapter::Generic => generic_job_signal(source, apply_url, title),
    }
}

fn is_lever_job_path(url: &Url) -> bool {
    url.host_str().is_some_and(|host| host.ends_with("lever.co"))
        && url
            .path_segments()
            .map(|segments| segments.filter(|segment| !segment.is_empty()).count() >= 2)
            .unwrap_or(false)
}

fn is_ashby_job_path(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    url.host_str().is_some_and(|host| host.contains("ashbyhq.com"))
        && (path.contains("/job/")
            || path.contains("/jobs/")
            || url
                .path_segments()
                .map(|segments| segments.filter(|segment| !segment.is_empty()).count() >= 2)
                .unwrap_or(false))
}

fn is_workday_job_path(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("/job/") || path.contains("/jobs/")
}

fn is_smartrecruiters_job_path(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("/jobs/")
        || url
            .path_segments()
            .map(|segments| segments.filter(|segment| !segment.is_empty()).count() >= 2)
            .unwrap_or(false)
}

fn is_icims_job_path(url: &Url) -> bool {
    url.path().to_ascii_lowercase().contains("/jobs/")
}

fn is_jobvite_job_path(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("/job/") || path.contains("/jobs/")
}

fn is_workable_job_path(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("/j/") || path.contains("/jobs/")
}

fn is_recruitee_job_path(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("/o/") || path.contains("/job/") || path.contains("/jobs/")
}

fn is_teamtailor_job_path(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("/jobs/")
}

fn is_personio_job_path(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("/job/") || path.contains("/jobs/")
}

fn generic_job_signal(source: &Url, apply_url: &Url, title: &str) -> bool {
    let same_host = source.host_str() == apply_url.host_str();
    let haystack = format!(
        "{} {} {}",
        apply_url.host_str().unwrap_or_default(),
        apply_url.path(),
        title
    )
    .to_ascii_lowercase();
    let has_job_word = [
        "job",
        "jobs",
        "career",
        "careers",
        "opening",
        "openings",
        "position",
        "positions",
        "role",
        "roles",
        "apply",
        "requisition",
        "posting",
        "opportunity",
    ]
    .iter()
    .any(|needle| haystack.contains(needle));
    let has_role_word = [
        "engineer",
        "developer",
        "manager",
        "analyst",
        "scientist",
        "designer",
        "intern",
        "specialist",
        "architect",
        "lead",
    ]
    .iter()
    .any(|needle| haystack.contains(needle));
    same_host && (has_job_word || has_role_word)
        || detect_adapter_for_url(apply_url) != PostingAdapter::Generic
}

fn is_obvious_non_job_url(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    if [
        "linkedin.com",
        "twitter.com",
        "x.com",
        "facebook.com",
        "instagram.com",
        "youtube.com",
    ]
    .iter()
    .any(|needle| host == *needle || host.ends_with(&format!(".{needle}")))
    {
        return true;
    }

    if [".pdf", ".png", ".jpg", ".jpeg", ".svg", ".css", ".js"]
        .iter()
        .any(|extension| path.ends_with(extension))
    {
        return true;
    }

    url.path_segments()
        .into_iter()
        .flatten()
        .map(|segment| segment.to_ascii_lowercase())
        .any(|segment| {
            matches!(
                segment.as_str(),
                "privacy" | "terms" | "cookie" | "cookies" | "cookie-policy"
            )
        })
}

fn title_for_anchor(element: &ElementRef<'_>, adapter: PostingAdapter) -> Option<String> {
    let selector = match adapter {
        PostingAdapter::Lever => Some("h5[data-qa=\"posting-name\"], h5"),
        PostingAdapter::Greenhouse => Some(".body--medium, [data-testid=\"job-title\"]"),
        PostingAdapter::Indeed => Some("[data-testid=\"jobTitle\"], .jobTitle, span[title], h2"),
        PostingAdapter::Workday => Some("[data-automation-id=\"jobTitle\"], [data-automation-id=\"jobPostingHeader\"], h3, h2"),
        PostingAdapter::SmartRecruiters => Some("[data-testid=\"job-title\"], h3, h2"),
        PostingAdapter::Icims => Some("[class*=\"title\"], h3, h2"),
        PostingAdapter::Jobvite => Some("[class*=\"job\"], h3, h2"),
        PostingAdapter::Workable => Some("[data-ui=\"job-title\"], h3, h2"),
        PostingAdapter::Recruitee => Some("[data-testid=\"job-opening-title\"], h3, h2"),
        PostingAdapter::Teamtailor => Some("[data-ui=\"job-title\"], h3, h2"),
        PostingAdapter::Personio => Some("h3, h2"),
        PostingAdapter::Ashby | PostingAdapter::Generic => None,
    };
    if let Some(selector) = selector.and_then(|value| Selector::parse(value).ok()) {
        for child in element.select(&selector) {
            if let Some(title) = normalized_element_text(&child) {
                return Some(title);
            }
        }
    }

    normalized_anchor_text(element).filter(|title| !title.eq_ignore_ascii_case("apply"))
}

fn normalized_anchor_text(element: &ElementRef<'_>) -> Option<String> {
    normalized_element_text(element)
}

fn normalized_element_text(element: &ElementRef<'_>) -> Option<String> {
    let text = element.text().collect::<Vec<_>>().join(" ");
    let title = normalize_title(&text);
    if title.is_empty() {
        None
    } else {
        Some(title)
    }
}

fn normalize_title(value: &str) -> String {
    let mut normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() > 160 {
        normalized = normalized.chars().take(160).collect();
    }
    normalized
}

fn title_from_url(url: &Url) -> String {
    let fallback = "Untitled Posting";
    let Some(segment) = url
        .path_segments()
        .and_then(|segments| segments.filter(|s| !s.is_empty()).next_back())
    else {
        return fallback.to_string();
    };
    let title = segment
        .trim_matches(|c: char| !c.is_alphanumeric())
        .replace(['-', '_'], " ");
    let title = normalize_title(&title);
    if title.is_empty() || title.chars().all(|c| c.is_ascii_digit()) {
        fallback.to_string()
    } else {
        title
    }
}

fn is_tracking_query_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.starts_with("utm_")
        || matches!(
            key.as_str(),
            "gh_src"
                | "lever-source"
                | "source"
                | "ref"
                | "referrer"
                | "fbclid"
                | "gclid"
                | "mc_cid"
                | "mc_eid"
                | "lang"
                | "language"
                | "locale"
                | "mode"
                | "codes"
                | "source_type"
        )
}

fn redact_sensitive(value: &str) -> String {
    let mut redacted = redact_proxy_credentials(value);
    if let Ok(password) = env::var("INDEED_PROXY_PASSWORD") {
        if !password.is_empty() {
            redacted = redacted.replace(&password, "***");
        }
    }
    redacted
}

fn redact_proxy_credentials(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(scheme_idx) = rest.find("://") {
        let (before, after_scheme) = rest.split_at(scheme_idx + 3);
        out.push_str(before);
        let after = after_scheme;
        let authority_end = after
            .find(['/', ' ', '\n', '\t', '\'', '"'])
            .unwrap_or(after.len());
        let (authority, tail) = after.split_at(authority_end);
        if authority.contains('@') {
            out.push_str("***:***@");
            out.push_str(
                authority
                    .rsplit_once('@')
                    .map(|(_, host)| host)
                    .unwrap_or(authority),
            );
        } else {
            out.push_str(authority);
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_source_lines_and_dedupes_by_canonical_url() {
        let input = "\nAcme | https://jobs.lever.co/acme/?utm_source=x\nAcme Duplicate | https://jobs.lever.co/acme\n";
        let sources = parse_source_lines(input).expect("source lines parse");
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].company, "Acme");
        assert_eq!(sources[0].url, "https://jobs.lever.co/acme/?utm_source=x");
    }

    #[test]
    fn parses_company_lines_with_optional_website_hint() {
        let input = "\nOpenAI | openai.com\nAnthropic\nOpenAI | openai.com\n";
        let companies = parse_company_lines(input).expect("company lines parse");
        assert_eq!(companies.len(), 2);
        assert_eq!(companies[0].company, "OpenAI");
        assert_eq!(companies[0].website_hint.as_deref(), Some("openai.com"));
        assert_eq!(companies[1].company, "Anthropic");
        assert!(companies[1].website_hint.is_none());
    }

    #[test]
    fn rejects_source_lines_without_pipe() {
        let err = parse_source_lines("Acme https://jobs.lever.co/acme").unwrap_err();
        assert!(matches!(err, PostingError::InvalidSourceLine { line: 1 }));
    }

    #[test]
    fn detects_known_ats_adapters() {
        assert_eq!(
            detect_adapter("https://boards.greenhouse.io/acme"),
            PostingAdapter::Greenhouse
        );
        assert_eq!(
            detect_adapter("https://jobs.lever.co/acme"),
            PostingAdapter::Lever
        );
        assert_eq!(
            detect_adapter("https://jobs.ashbyhq.com/acme"),
            PostingAdapter::Ashby
        );
        assert_eq!(
            detect_adapter("https://www.indeed.com/viewjob?jk=abc123"),
            PostingAdapter::Indeed
        );
        assert_eq!(
            detect_adapter("https://company.wd1.myworkdayjobs.com/Careers"),
            PostingAdapter::Workday
        );
        assert_eq!(
            detect_adapter("https://jobs.smartrecruiters.com/Acme"),
            PostingAdapter::SmartRecruiters
        );
        assert_eq!(
            detect_adapter("https://careers-acme.icims.com/jobs/search?ss=1"),
            PostingAdapter::Icims
        );
        assert_eq!(
            detect_adapter("https://jobs.jobvite.com/acme"),
            PostingAdapter::Jobvite
        );
        assert_eq!(
            detect_adapter("https://apply.workable.com/acme"),
            PostingAdapter::Workable
        );
        assert_eq!(
            detect_adapter("https://acme.recruitee.com"),
            PostingAdapter::Recruitee
        );
        assert_eq!(
            detect_adapter("https://jobs.acme.teamtailor.com/jobs"),
            PostingAdapter::Teamtailor
        );
        assert_eq!(
            detect_adapter("https://acme.jobs.personio.de"),
            PostingAdapter::Personio
        );
        assert_eq!(
            detect_adapter("https://careers.example.com"),
            PostingAdapter::Generic
        );
    }

    #[test]
    fn canonicalizes_urls_for_dedupe() {
        let canonical = canonicalize_url(
            "https://Jobs.Lever.co/acme/backend/?utm_source=foo&team=platform#apply",
        )
        .expect("canonical url");
        assert_eq!(canonical, "https://jobs.lever.co/acme/backend");
    }

    #[test]
    fn canonicalizes_indeed_job_urls_by_job_key() {
        let canonical = canonicalize_url(
            "https://www.indeed.com/rc/clk?jk=abc123&from=serp&vjs=3&utm_source=x#apply",
        )
        .expect("canonical indeed url");
        assert_eq!(canonical, "https://www.indeed.com/viewjob?jk=abc123");
    }

    #[test]
    fn canonicalizes_workable_job_urls() {
        let canonical = canonicalize_url(
            "https://apply.workable.com/acme/j/ABC123/?lng=en&utm_source=test",
        )
        .expect("canonical workable url");
        assert_eq!(canonical, "https://apply.workable.com/acme/j/ABC123");
    }

    #[test]
    fn builds_indeed_search_identity() {
        let search = IndeedSearchInput {
            query: "rust backend engineer".to_string(),
            location: "Remote".to_string(),
        };
        assert_eq!(
            indeed_search_source_company(&search),
            "Indeed: rust backend engineer @ Remote"
        );
        assert_eq!(
            indeed_search_url(&search).expect("indeed search url"),
            "https://www.indeed.com/jobs?q=rust+backend+engineer&l=Remote&sort=date"
        );
    }

    #[test]
    fn extracts_relative_links_and_dedupes() {
        let html = r#"
            <a href="/jobs/backend-engineer?utm_campaign=x">Backend Engineer</a>
            <a href="/jobs/backend-engineer">Backend Engineer Duplicate</a>
            <a href="/privacy">Privacy</a>
        "#;
        let postings = extract_postings_from_html(
            "Acme",
            "https://careers.example.com/openings",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("postings parse");
        assert_eq!(postings.len(), 1);
        assert_eq!(postings[0].company, "Acme");
        assert_eq!(postings[0].title, "Backend Engineer");
        assert_eq!(
            postings[0].canonical_apply_url,
            "https://careers.example.com/jobs/backend-engineer"
        );
    }

    #[test]
    fn extracts_lever_titles_from_posting_title_anchor_not_apply_button() {
        let html = r#"
            <div class="posting" data-qa-posting-id="abc">
              <div class="posting-apply">
                <a href="https://jobs.lever.co/acme/abc" class="posting-btn-submit">Apply</a>
              </div>
              <a class="posting-title" href="https://jobs.lever.co/acme/abc">
                <h5 data-qa="posting-name">Senior Software Engineer</h5>
                <div class="posting-categories">Remote</div>
              </a>
            </div>
        "#;
        let postings = extract_postings_from_html(
            "Acme",
            "https://jobs.lever.co/acme",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("lever postings parse");
        assert_eq!(postings.len(), 1);
        assert_eq!(postings[0].title, "Senior Software Engineer");
    }

    #[test]
    fn extracts_ashby_postings_from_app_data() {
        let html = r#"
          <script>
            window.__appData = {
              "jobBoard": {
                "jobPostings": [
                  {"id":"f8af6d8b-3f86-4b4f-90db-839b9ae5be7e","title":"Business Development Representative - EMEA","isListed":true},
                  {"id":"hidden","title":"Hidden Role","isListed":false}
                ]
              }
            };
          </script>
        "#;
        let postings = extract_postings_from_html(
            "Ashby",
            "https://jobs.ashbyhq.com/ashby",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("ashby postings parse");
        assert_eq!(postings.len(), 1);
        assert_eq!(
            postings[0].title,
            "Business Development Representative - EMEA"
        );
        assert_eq!(
            postings[0].apply_url,
            "https://jobs.ashbyhq.com/ashby/f8af6d8b-3f86-4b4f-90db-839b9ae5be7e"
        );
    }

    #[test]
    fn extracts_greenhouse_titles_from_board_html() {
        let html = r#"
            <a href="https://job-boards.greenhouse.io/acme/jobs/2154269?gh_jid=2154269" target="_top">
              <p class="body body--medium">Don’t see what you’re looking for?</p>
              <p class="body body__secondary body--metadata">Anywhere in the United States</p>
            </a>
        "#;
        let postings = extract_postings_from_html(
            "Acme",
            "https://job-boards.greenhouse.io/acme",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("greenhouse postings parse");
        assert_eq!(postings.len(), 1);
        assert_eq!(postings[0].title, "Don’t see what you’re looking for?");
    }

    #[test]
    fn extracts_workday_postings_from_anchor_patterns() {
        let html = r#"
            <a href="https://acme.wd1.myworkdayjobs.com/en-US/Careers/job/San-Francisco-CA/Backend-Engineer_JR-12345">
              <span data-automation-id="jobTitle">Backend Engineer</span>
            </a>
        "#;
        let postings = extract_postings_from_html(
            "Acme",
            "https://acme.wd1.myworkdayjobs.com/en-US/Careers",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("workday postings parse");
        assert_eq!(postings.len(), 1);
        assert_eq!(postings[0].adapter, PostingAdapter::Workday);
        assert_eq!(postings[0].title, "Backend Engineer");
    }

    #[test]
    fn extracts_structured_postings_for_workable() {
        let html = r#"
          <script type="application/ld+json">
            {
              "@context": "https://schema.org",
              "@type": "ItemList",
              "itemListElement": [
                {
                  "@type": "JobPosting",
                  "title": "Platform Engineer",
                  "url": "https://apply.workable.com/acme/j/ABC123/?lng=en",
                  "hiringOrganization": {"name": "Acme"}
                }
              ]
            }
          </script>
        "#;
        let postings = extract_postings_from_html(
            "Acme",
            "https://apply.workable.com/acme",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("workable postings parse");
        assert_eq!(postings.len(), 1);
        assert_eq!(postings[0].adapter, PostingAdapter::Workable);
        assert_eq!(postings[0].title, "Platform Engineer");
        assert_eq!(
            postings[0].canonical_apply_url,
            "https://apply.workable.com/acme/j/ABC123"
        );
    }


    #[test]
    fn extracts_workday_postings_from_workday_api_json() {
        let html = include_str!("../tests/fixtures/workday_jobs.json");
        let postings = extract_postings_from_html(
            "Target",
            "https://target.wd5.myworkdayjobs.com/targetcareers",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("workday api postings parse");
        assert_eq!(postings.len(), 2);
        assert_eq!(postings[0].adapter, PostingAdapter::Workday);
        assert_eq!(postings[0].title, "Principal Engineer");
        assert_eq!(
            postings[0].apply_url,
            "https://target.wd5.myworkdayjobs.com/job/Tower-02-Manyata-Embassy-Business-Park-Racenahali--Nagawara-Villages-Outer-Ring-Rd-Bangalore-540065/Principal-Engineer_R0000435428-1"
        );
    }

    #[test]
    fn extracts_workable_postings_from_workable_api_json() {
        let html = include_str!("../tests/fixtures/workable_jobs.json");
        let postings = extract_postings_from_html(
            "OysterHR",
            "https://apply.workable.com/oysterhr/",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("workable api postings parse");
        assert_eq!(postings.len(), 2);
        assert_eq!(postings[0].adapter, PostingAdapter::Workable);
        assert_eq!(postings[0].title, "Nerf Herder");
        assert_eq!(
            postings[0].canonical_apply_url,
            "https://apply.workable.com/oysterhr/j/F85BAC556B"
        );
    }

    #[test]
    fn extracts_icims_iframe_search_url_from_outer_page() {
        let html = r#"
            <iframe src="https://jobs-microsoft.icims.com/jobs/search?ss=1&amp;in_iframe=1"></iframe>
        "#;
        let page_url = Url::parse("https://jobs-microsoft.icims.com/jobs/search?ss=1").unwrap();
        let iframe_url = extract_icims_iframe_url(&page_url, html).expect("iframe url");
        assert_eq!(
            iframe_url.as_str(),
            "https://jobs-microsoft.icims.com/jobs/search?ss=1&in_iframe=1"
        );
    }



    #[test]
    fn extracts_icims_postings_from_fixture_iframe_html() {
        let html = include_str!("../tests/fixtures/icims_microsoft_iframe.html");
        let postings = extract_postings_from_html(
            "Microsoft",
            "https://jobs-microsoft.icims.com/jobs/search?ss=1",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("icims fixture postings parse");
        assert!(!postings.is_empty(), "expected at least one iCIMS posting from fixture html");
    }

    #[test]
    fn extracts_icims_postings_from_live_like_iframe_html() {
        let html = r#"
            <a href="https://jobs-microsoft.icims.com/jobs/42066/software-engineering/job?in_iframe=1">
              <div class="iCIMS_JobsTable-title">Software Engineering</div>
            </a>
        "#;
        let postings = extract_postings_from_html(
            "Microsoft",
            "https://jobs-microsoft.icims.com/jobs/search?ss=1",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("icims postings parse");
        assert_eq!(postings.len(), 1);
        assert_eq!(postings[0].adapter, PostingAdapter::Icims);
        assert_eq!(postings[0].title, "Software Engineering");
    }

    #[test]
    fn teamtailor_ignores_department_listing_pages_as_apply_urls() {
        let html = r#"
            <a href="https://career.teamtailor.com/departments/integration-operations">Integration Operations</a>
            <a href="https://career.teamtailor.com/jobs/7125215-analytics-engineer">Analytics Engineer</a>
        "#;
        let postings = extract_postings_from_html(
            "Teamtailor",
            "https://career.teamtailor.com/jobs",
            html,
            MAX_LINKS_PER_SOURCE,
        )
        .expect("teamtailor postings parse");
        assert_eq!(postings.len(), 1);
        assert_eq!(
            postings[0].apply_url,
            "https://career.teamtailor.com/jobs/7125215-analytics-engineer"
        );
    }

    #[test]
    fn extracts_greenhouse_embed_board_uri_from_script_tag() {
        let page_url = Url::parse("https://www.greenhouse.com/careers/opportunities").unwrap();
        let html = r#"
            <script src="https://boards.greenhouse.io/embed/job_board/js?for=greenhouse"></script>
        "#;
        let uri = extract_greenhouse_board_uri(&page_url, html).expect("board uri");
        assert_eq!(
            uri.as_str(),
            "https://job-boards.greenhouse.io/embed/job_board?for=greenhouse"
        );
    }

    #[test]
    fn caps_extracted_links_per_source() {
        let html = (0..5)
            .map(|idx| format!("<a href=\"/jobs/{idx}\">Role {idx}</a>"))
            .collect::<Vec<_>>()
            .join("\n");
        let postings = extract_postings_from_html("Acme", "https://careers.example.com", &html, 3)
            .expect("postings parse");
        assert_eq!(postings.len(), 3);
    }
}
