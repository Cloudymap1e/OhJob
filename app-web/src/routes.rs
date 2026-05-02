use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use askama::Template;
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Form, Json, Router,
};
use chrono::Utc;
use exporter::{compile_latex_pdf, export_snapshot, render_latex, ExportFormat};
use serde::Deserialize;
use sqlx::PgPool;
use tailor_core::{
    extract_keywords, normalize_text, score_profile_items, select_for_one_page, JobDescription,
    LanguageMode, ProfileItem, SourceType, TailorPreset, TailorRequest,
};
use tokio::fs;
use tracing::{error, info};
use uuid::Uuid;

use crate::{
    ats_registry, auth,
    config::AppConfig,
    db,
    error::AppError,
    form_fill,
    ingest::{detect_language, extract_must_haves, extract_readable_text},
    llm::LlmRefiner,
    models::{
        ApplicationCreateRequest, ApplicationDraftRequest, ApplicationDraftResponse,
        ApplicationResponse, BatchGenerateRequest, BatchGenerateResponse, BatchIngestRequest,
        BatchIngestResponse, CoverLetterGenerateRequest, CoverLetterResponse, DashboardData,
        ExportRequest, ExportResponse, ExtensionContextResponse, FormFillDraftRequest,
        FormFillDraftResponse, FormFillSkippedField, FormFillSuggestion, GenerateRequest,
        GenerateResponse, ImportProfileRequest, IngestRequest, IngestResponse, JobPostingRecord,
        ListItemsQuery, LoginRequest, MeResponse, PostingGenerateRequest, PostingGenerateResponse,
        PostingIngestResponse, PostingSupportEntry, PostingSupportResponse, PostingSyncForm,
        PostingSyncRequest, PostingSyncResponse, ProfileData, RegisterRequest, RequestCodeRequest,
        ResumeArtifactMetadata, ResumeFilterQuery, SelectedEvidence, SelectionUpdateRequest,
        UpsertCommonAnswerRequest, UpsertDocumentRequest, UpsertProfileItemRequest,
        VerifyCodeRequest,
    },
    postings::{
        canonicalize_url, detect_adapter, extract_postings_from_html, fetch_indeed_search_postings,
        fetch_source_html, indeed_search_source_company, indeed_search_url, parse_company_lines,
        parse_source_lines, resolve_company_source, CompanyResolverInput, CompanySourceInput,
        IndeedSearchInput, MAX_LINKS_PER_SOURCE, STATUS_GENERATED, STATUS_INGESTED,
    },
    templates::{
        DashboardTemplate, LoginTemplate, PostingsTemplate, ProfileTemplate, ResumeDetailTemplate,
        ResumesTemplate, SettingsTemplate,
    },
};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<AppConfig>,
    pub http_client: reqwest::Client,
    pub llm: Arc<dyn LlmRefiner>,
    pub app_version: String,
}

#[derive(Debug, Deserialize)]
struct WebLoginForm {
    email: String,
    password: String,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(dashboard))
        .route("/login", get(login_page).post(web_login))
        .route("/logout", post(web_logout))
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/request-code", post(request_code))
        .route("/auth/verify-code", post(verify_code))
        .route("/auth/me", get(me))
        .route("/api/extension/context", get(extension_context))
        .route(
            "/api/info-pool/answers",
            get(list_common_answers).post(upsert_common_answer),
        )
        .route(
            "/api/info-pool/documents",
            get(list_documents).post(upsert_document),
        )
        .route("/api/form-fill/draft", post(form_fill_draft))
        .route("/api/application-drafts", post(application_draft))
        .route("/api/cover-letters/generate", post(generate_cover_letter))
        .route("/api/applications", post(create_application))
        .route("/api/postings", get(api_list_postings))
        .route("/api/postings/support", get(api_postings_support))
        .route("/api/postings/sync", post(api_sync_postings))
        .route("/api/postings/:id/ingest", post(api_ingest_posting))
        .route("/api/postings/:id/generate", post(api_generate_posting))
        .route("/profile", get(profile_page))
        .route("/profile/import", post(import_profile))
        .route(
            "/profile/items",
            get(list_profile_items).post(upsert_profile_item),
        )
        .route("/postings", get(postings_page))
        .route("/postings/sync", post(web_sync_postings))
        .route("/postings/:id/ingest", post(web_ingest_posting))
        .route("/postings/:id/generate", post(web_generate_posting))
        .route("/jobs/ingest", post(ingest_job))
        .route("/jobs/ingest/batch", post(ingest_jobs_batch))
        .route("/tailor/generate", post(generate_resume))
        .route("/tailor/generate/batch", post(generate_resume_batch))
        .route("/resumes", get(list_resumes))
        .route("/resumes/:id", get(get_resume_detail))
        .route("/resumes/:id/compiled", get(get_resume_compiled))
        .route("/resumes/:id/selection", post(update_selection))
        .route("/resumes/:id/export", post(export_resume))
        .route("/settings", get(settings_page))
        .route("/version", get(version))
        .route("/healthz", get(healthz))
        .with_state(state)
}

async fn extension_context(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ExtensionContextResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    let profile = db::get_profile_contact(&state.pool, user.id).await?;
    let profile_item_count = db::profile_item_count(&state.pool, user.id).await?;
    let common_answers = db::list_common_answers(&state.pool, user.id).await?;
    let documents = db::list_documents(&state.pool, user.id).await?;
    let recent_resumes = db::recent_resumes(&state.pool, user.id, 8).await?;

    Ok(Json(ExtensionContextResponse {
        user,
        profile,
        profile_item_count,
        common_answers,
        documents,
        recent_resumes,
    }))
}

async fn list_common_answers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<crate::models::CommonAnswerRecord>>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    Ok(Json(db::list_common_answers(&state.pool, user.id).await?))
}

async fn upsert_common_answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<UpsertCommonAnswerRequest>,
) -> Result<Json<crate::models::CommonAnswerRecord>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    validate_required(&request.key, "answer key")?;
    validate_required(&request.label, "answer label")?;
    validate_required(&request.answer, "answer")?;
    Ok(Json(
        db::upsert_common_answer(&state.pool, user.id, &request).await?,
    ))
}

async fn list_documents(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<crate::models::DocumentRecord>>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    Ok(Json(db::list_documents(&state.pool, user.id).await?))
}

async fn upsert_document(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<UpsertDocumentRequest>,
) -> Result<Json<crate::models::DocumentRecord>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    validate_required(&request.kind, "document kind")?;
    validate_required(&request.name, "document name")?;
    Ok(Json(
        db::upsert_document(&state.pool, user.id, &request).await?,
    ))
}

async fn form_fill_draft(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<FormFillDraftRequest>,
) -> Result<Json<FormFillDraftResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    validate_required(&request.page_url, "page_url")?;
    if request.fields.len() > 200 {
        return Err(AppError::bad_request("form field list exceeds 200 fields"));
    }

    let profile = db::get_profile_contact(&state.pool, user.id).await?;
    let answers = db::list_common_answers(&state.pool, user.id).await?;
    let mut draft = form_fill::draft_form_fill(
        request.automation_stage,
        &request.fields,
        &profile,
        &answers,
    );
    if request.use_ai_fallback && state.llm.enabled() {
        draft
            .policy
            .push_str("; ai_fallback_available_but_sensitive_fields_remain_explicit_only");
    } else if request.use_ai_fallback {
        draft
            .policy
            .push_str("; ai_fallback_requested_but_llm_is_disabled");
    }

    db::insert_form_fill_event(
        &state.pool,
        user.id,
        &request.page_url,
        &request.adapter,
        draft.automation_stage,
        &serde_json::to_value(&request).map_err(|err| AppError::internal(err.to_string()))?,
        &serde_json::to_value(&draft).map_err(|err| AppError::internal(err.to_string()))?,
    )
    .await?;

    Ok(Json(draft))
}

async fn application_draft(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ApplicationDraftRequest>,
) -> Result<Json<ApplicationDraftResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    validate_required(&request.page_url, "page_url")?;
    validate_required(&request.page_text, "page_text")?;
    if request.fields.len() > 200 {
        return Err(AppError::bad_request("form field list exceeds 200 fields"));
    }

    let job_text = compose_application_job_text(&request);
    let job = ingest_one(
        &state,
        user.id,
        IngestRequest {
            source_type: SourceType::Text,
            text: Some(job_text),
            file_path: None,
            url: None,
        },
    )
    .await?;

    let preset = request
        .preset
        .unwrap_or_else(|| choose_preset_for_job(&job));
    let generated = generate_one(
        &state,
        user.id,
        &GenerateRequest {
            job_id: job.id,
            preset,
            page_limit: 1,
            llm_refine: false,
        },
    )
    .await?;

    let profile = db::get_profile_contact(&state.pool, user.id).await?;
    let answers = db::list_common_answers(&state.pool, user.id).await?;
    let mut draft = form_fill::draft_form_fill_with_context(
        request.automation_stage,
        &request.fields,
        &profile,
        &answers,
        form_fill::EvidenceFillContext {
            selected_evidence: &generated.selected_evidence,
            job_text: &job.raw_text,
            page_title: request.page_title.as_deref(),
        },
    );

    if request.use_ai_fallback && state.llm.enabled() {
        apply_ai_form_fill_fallback(
            state.llm.clone(),
            &request.fields,
            &job.raw_text,
            &generated.selected_evidence,
            &mut draft,
        )
        .await;
        draft
            .policy
            .push_str("; ai_fallback_uses_only_selected_evidence_and_job_text");
    } else if request.use_ai_fallback {
        draft
            .policy
            .push_str("; ai_fallback_requested_but_llm_is_disabled");
    }

    db::insert_form_fill_event(
        &state.pool,
        user.id,
        &request.page_url,
        &request.adapter,
        draft.automation_stage,
        &serde_json::to_value(&request).map_err(|err| AppError::internal(err.to_string()))?,
        &serde_json::to_value(&draft).map_err(|err| AppError::internal(err.to_string()))?,
    )
    .await?;

    let response = ApplicationDraftResponse {
        job_id: job.id,
        snapshot_id: generated.snapshot_id,
        preset: generated.preset.display_name().to_string(),
        selected_evidence: generated.selected_evidence,
        resume: ResumeArtifactMetadata {
            snapshot_id: generated.snapshot_id,
            compiled_pdf_url: format!("/resumes/{}/compiled", generated.snapshot_id),
            filename_hint: format!(
                "resume_{}_{}.pdf",
                generated
                    .preset
                    .display_name()
                    .replace(['/', ' '], "_")
                    .to_lowercase(),
                generated.snapshot_id
            ),
            upload_policy: "manual_upload_required_for_browser_file_inputs".to_string(),
        },
        form_fill: draft,
    };

    Ok(Json(response))
}

async fn generate_cover_letter(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CoverLetterGenerateRequest>,
) -> Result<Json<CoverLetterResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    validate_required(&request.company, "company")?;
    validate_required(&request.role, "role")?;

    let job_text = if let Some(job_id) = request.job_id {
        db::get_job_description(&state.pool, user.id, job_id)
            .await?
            .raw_text
    } else {
        request.job_text.clone().unwrap_or_default()
    };
    let profile_items = db::list_profile_items_for_user(&state.pool, user.id).await?;
    let fallback = deterministic_cover_letter(
        &user.display_name,
        &request.company,
        &request.role,
        &job_text,
        &profile_items,
    );

    let body = if request.use_ai && state.llm.enabled() {
        let prompt = format!(
            "Company: {}\nRole: {}\nJob description:\n{}\n\nCandidate evidence:\n{}\n\nDraft a concise, factual cover letter. Preserve facts and do not invent credentials.",
            request.company,
            request.role,
            job_text,
            profile_items
                .iter()
                .take(8)
                .map(|item| format!("- {}: {}", item.title, item.body_en))
                .collect::<Vec<_>>()
                .join("\n")
        );
        state
            .llm
            .complete(
                "You write concise job application cover letters. Use only supplied facts.",
                &prompt,
            )
            .await
            .unwrap_or(fallback)
    } else {
        fallback
    };

    Ok(Json(
        db::insert_cover_letter(
            &state.pool,
            user.id,
            request.job_id,
            request.company.trim(),
            request.role.trim(),
            &body,
        )
        .await?,
    ))
}

async fn create_application(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ApplicationCreateRequest>,
) -> Result<Json<ApplicationResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    validate_required(&request.company, "company")?;
    validate_required(&request.role, "role")?;
    if let Some(job_id) = request.job_id {
        let _ = db::get_job_description(&state.pool, user.id, job_id).await?;
    }
    Ok(Json(
        db::insert_application(&state.pool, user.id, &request).await?,
    ))
}

async fn api_list_postings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<JobPostingRecord>>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    Ok(Json(db::list_job_postings(&state.pool, user.id).await?))
}

async fn api_postings_support() -> Json<PostingSupportResponse> {
    Json(PostingSupportResponse {
        ats: posting_support_entries(),
    })
}

async fn api_sync_postings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<PostingSyncRequest>,
) -> Result<Json<PostingSyncResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    Ok(Json(
        sync_posting_sources(
            &state,
            user.id,
            request.sources,
            request.companies,
            request.indeed_searches,
        )
        .await?,
    ))
}

async fn api_ingest_posting(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<PostingIngestResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    let (posting, job) = ingest_posting(&state, user.id, id).await?;
    Ok(Json(PostingIngestResponse { posting, job }))
}

async fn api_generate_posting(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<PostingGenerateResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    let request = parse_optional_posting_generate_request(&body)?;
    let (posting, snapshot_id) = generate_from_posting(&state, user.id, id, request).await?;
    Ok(Json(PostingGenerateResponse {
        posting,
        snapshot_id,
        status: "ready".to_string(),
    }))
}

fn validate_required(value: &str, name: &str) -> Result<(), AppError> {
    if value.trim().is_empty() {
        return Err(AppError::bad_request(format!("{name} is required")));
    }
    Ok(())
}

fn posting_support_entries() -> Vec<PostingSupportEntry> {
    ats_registry::entries()
        .iter()
        .map(|entry| PostingSupportEntry {
            id: entry.id.clone(),
            label: entry.label.clone(),
            posting_sync_supported: entry.posting_sync_supported,
            form_dry_run_supported: entry.form_dry_run_supported,
            example_source_urls: entry.example_source_urls.clone(),
        })
        .collect()
}

fn compose_application_job_text(request: &ApplicationDraftRequest) -> String {
    let mut parts = Vec::new();
    if let Some(title) = request
        .page_title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(format!("Page title: {title}"));
    }
    parts.push(format!("Page URL: {}", request.page_url.trim()));
    parts.push(request.page_text.trim().to_string());
    parts.join("\n\n")
}

fn choose_preset_for_job(job: &JobDescription) -> TailorPreset {
    let haystack = format!(
        "{} {} {}",
        job.normalized_text,
        job.keywords.join(" "),
        job.must_haves.join(" ")
    );

    let mut best = TailorPreset::SoftwareEngineer;
    let mut best_score = 0.0;
    for preset in TailorPreset::all() {
        let score = preset_match_score(preset, &haystack);
        if score > best_score {
            best = preset;
            best_score = score;
        }
    }
    best
}

fn preset_match_score(preset: TailorPreset, haystack: &str) -> f64 {
    preset
        .tags()
        .iter()
        .map(|tag| haystack.matches(tag).count() as f64)
        .sum()
}

async fn apply_ai_form_fill_fallback(
    llm: Arc<dyn LlmRefiner>,
    fields: &[crate::models::FormFieldDescriptor],
    job_text: &str,
    selected_evidence: &[SelectedEvidence],
    draft: &mut FormFillDraftResponse,
) {
    let evidence_text = selected_evidence
        .iter()
        .take(8)
        .map(|item| format!("- {}: {}", item.title, item.body))
        .collect::<Vec<_>>()
        .join("\n");
    if evidence_text.trim().is_empty() {
        return;
    }

    let skipped = draft.skipped.clone();
    let mut inserted = Vec::new();
    for skipped_field in skipped
        .iter()
        .filter(|field| should_attempt_ai_fallback(field))
        .take(5)
    {
        let Some(field) = fields
            .iter()
            .find(|candidate| candidate.field_key == skipped_field.field_key)
        else {
            continue;
        };
        if !field.options.is_empty() || form_fill::is_file_upload_field(field) {
            continue;
        }

        let prompt = format!(
            "Job description:\n{}\n\nSelected candidate evidence:\n{}\n\nApplication field:\nkey: {}\nlabel: {}\nname: {}\ninput type: {}\n\nReturn only a concise answer for this non-sensitive application field using only the supplied evidence. If the evidence is insufficient, return SKIP.",
            trim_chars(job_text, 6_000),
            evidence_text,
            field.field_key,
            field.label,
            field.name,
            field.input_type,
        );

        match llm
            .complete(
                "You fill job application drafts. Do not invent facts. Never answer sensitive demographic, visa, salary, disability, veteran, or EEO questions unless explicitly supplied; return SKIP instead.",
                &prompt,
            )
            .await
        {
            Ok(value) => {
                let answer = value.trim();
                if answer.is_empty()
                    || answer.eq_ignore_ascii_case("skip")
                    || answer.len() > 1_200
                {
                    continue;
                }
                inserted.push(FormFillSuggestion {
                    field_key: field.field_key.clone(),
                    value: answer.to_string(),
                    confidence: 0.81,
                    source: "ai_evidence_fallback".to_string(),
                    requires_review: true,
                    reason: "mapped from selected evidence and job description; review required"
                        .to_string(),
                    sensitive: false,
                });
            }
            Err(err) => {
                error!(error = %err, field_key = %field.field_key, "ai form-fill fallback failed");
            }
        }
    }

    if inserted.is_empty() {
        return;
    }

    for suggestion in inserted {
        draft
            .skipped
            .retain(|field| field.field_key != suggestion.field_key);
        draft.suggestions.push(suggestion);
    }
}

fn should_attempt_ai_fallback(field: &FormFillSkippedField) -> bool {
    !field.sensitive && field.reason == "no_confident_mapping"
}

fn trim_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn deterministic_cover_letter(
    display_name: &str,
    company: &str,
    role: &str,
    job_text: &str,
    profile_items: &[ProfileItem],
) -> String {
    let evidence = profile_items
        .iter()
        .filter(|item| !item.body_en.trim().is_empty())
        .take(3)
        .map(|item| format!("{}: {}", item.title, item.body_en.trim()))
        .collect::<Vec<_>>();
    let evidence_sentence = if evidence.is_empty() {
        "My background aligns with the role requirements, and I would welcome the chance to discuss fit in more detail.".to_string()
    } else {
        format!("Relevant evidence includes {}.", evidence.join("; "))
    };
    let jd_sentence = if job_text.trim().is_empty() {
        "I am excited by the opportunity and the impact this role can have.".to_string()
    } else {
        "The role requirements strongly match the experience I want to bring to the team."
            .to_string()
    };

    format!(
        "Dear Hiring Team,\n\nI am excited to apply for the {role} role at {company}. {jd_sentence} {evidence_sentence}\n\nI would be grateful for the opportunity to contribute, learn quickly, and help the team deliver strong results.\n\nSincerely,\n{display_name}"
    )
}

fn login_html(state: &AppState, error_message: Option<&str>) -> Result<Html<String>, AppError> {
    let message = error_message.unwrap_or_default().to_string();
    Ok(Html(
        LoginTemplate {
            has_error: !message.is_empty(),
            error_message: message,
            app_version: state.app_version.clone(),
        }
        .render()
        .map_err(|err| AppError::internal(err.to_string()))?,
    ))
}

fn append_set_cookie(response: &mut Response, cookie: String) -> Result<(), AppError> {
    let value = HeaderValue::from_str(&cookie)
        .map_err(|err| AppError::internal(format!("invalid session cookie header: {err}")))?;
    response.headers_mut().append(header::SET_COOKIE, value);
    Ok(())
}

async fn login_page(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    login_html(&state, None)
}

async fn web_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<WebLoginForm>,
) -> Result<Response, AppError> {
    let invalid = "invalid email or password";
    let Ok(email) = auth::normalize_email(&form.email) else {
        return Ok(login_html(&state, Some(invalid))?.into_response());
    };
    let Some((user, Some(password_hash))) = db::find_user_by_email(&state.pool, &email).await?
    else {
        return Ok(login_html(&state, Some(invalid))?.into_response());
    };
    if !auth::verify_password(&form.password, &password_hash) {
        return Ok(login_html(&state, Some(invalid))?.into_response());
    }

    let session = auth::issue_session(&state, user, &headers).await?;
    let mut response = Redirect::to("/postings").into_response();
    append_set_cookie(
        &mut response,
        auth::session_cookie(&session.token, session.expires_at),
    )?;
    Ok(response)
}

async fn web_logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    if let Some(token) = auth::cookie_token(&headers).or_else(|| auth::bearer_token(&headers).ok())
    {
        db::revoke_session(&state.pool, &auth::hash_token(&token)).await?;
    }

    let mut response = Redirect::to("/login").into_response();
    append_set_cookie(&mut response, auth::expired_session_cookie())?;
    Ok(response)
}

async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<RegisterRequest>,
) -> Result<Json<crate::models::AuthResponse>, AppError> {
    let email = auth::normalize_email(&request.email)?;
    if db::find_user_by_email(&state.pool, &email).await?.is_some() {
        return Err(AppError::conflict("email is already registered"));
    }
    let password_hash = auth::hash_password(&request.password)?;
    let display_name = request
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| auth::display_name_from_email(&email));
    let user = db::create_user(&state.pool, &email, &display_name, Some(&password_hash)).await?;
    Ok(Json(auth::issue_session(&state, user, &headers).await?))
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> Result<Json<crate::models::AuthResponse>, AppError> {
    let email = auth::normalize_email(&request.email)?;
    let Some((user, Some(password_hash))) = db::find_user_by_email(&state.pool, &email).await?
    else {
        return Err(AppError::unauthorized("invalid email or password"));
    };
    if !auth::verify_password(&request.password, &password_hash) {
        return Err(AppError::unauthorized("invalid email or password"));
    }
    Ok(Json(auth::issue_session(&state, user, &headers).await?))
}

async fn request_code(
    State(state): State<AppState>,
    Json(request): Json<RequestCodeRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    let email = auth::normalize_email(&request.email)?;
    auth::create_and_log_otp(&state, &email).await?;
    Ok(Json(serde_json::json!({
        "status": "ok",
        "delivery": "dev_log"
    })))
}

async fn verify_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<VerifyCodeRequest>,
) -> Result<Json<crate::models::AuthResponse>, AppError> {
    let email = auth::normalize_email(&request.email)?;
    let code_hash = auth::hash_token(request.code.trim());
    if !db::consume_otp_code(&state.pool, &email, &code_hash).await? {
        return Err(AppError::unauthorized("invalid or expired code"));
    }

    let user = if let Some((user, _)) = db::find_user_by_email(&state.pool, &email).await? {
        user
    } else {
        let display_name = request
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| auth::display_name_from_email(&email));
        db::create_user(&state.pool, &email, &display_name, None).await?
    };

    Ok(Json(auth::issue_session(&state, user, &headers).await?))
}

async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, AppError> {
    let token = auth::bearer_token(&headers)?;
    db::revoke_session(&state.pool, &auth::hash_token(&token)).await?;
    Ok(Json(serde_json::json!({ "status": "ok" })))
}

async fn me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MeResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    Ok(Json(MeResponse { user }))
}

async fn dashboard(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Html<String>, AppError> {
    let user = auth::current_web_user(&state, &headers).await?;
    let count = db::profile_item_count(&state.pool, user.id).await?;
    let recent = db::recent_resumes(&state.pool, user.id, 12).await?;
    let data = DashboardData {
        profile_item_count: count,
        recent_resumes: recent,
        presets: TailorPreset::all()
            .iter()
            .map(|p| p.display_name().to_string())
            .collect(),
    };

    Ok(Html(
        DashboardTemplate {
            data,
            app_version: state.app_version.clone(),
        }
        .render()
        .map_err(|err| AppError::internal(err.to_string()))?,
    ))
}

async fn profile_page(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Html<String>, AppError> {
    let user = auth::current_web_user(&state, &headers).await?;
    let items = db::list_profile_items(
        &state.pool,
        user.id,
        &ListItemsQuery {
            item_type: None,
            lang: None,
            tag: None,
            strength: None,
        },
    )
    .await?;

    let completeness_score = (((items.len() as f64 / 24.0) * 100.0).min(100.0).round()) as i32;

    Ok(Html(
        ProfileTemplate {
            data: ProfileData {
                items,
                completeness_score,
            },
            app_version: state.app_version.clone(),
        }
        .render()
        .map_err(|err| AppError::internal(err.to_string()))?,
    ))
}

async fn postings_page(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Html<String>, AppError> {
    let user = auth::current_web_user(&state, &headers).await?;
    let postings = db::list_job_postings(&state.pool, user.id).await?;
    Ok(Html(
        PostingsTemplate {
            sources_input: [
                "Company | https://jobs.lever.co/company",
                "Company | https://jobs.ashbyhq.com/company",
                "Company | https://company.wd1.myworkdayjobs.com/Careers",
                "Company | https://apply.workable.com/company",
            ]
            .join("\n"),
            companies_input: "OpenAI | openai.com\nAnthropic".to_string(),
            support_entries: posting_support_entries(),
            postings,
            app_version: state.app_version.clone(),
        }
        .render()
        .map_err(|err| AppError::internal(err.to_string()))?,
    ))
}

async fn web_sync_postings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<PostingSyncForm>,
) -> Result<Redirect, AppError> {
    let user = auth::current_web_user(&state, &headers).await?;
    let sources = parse_source_lines(&form.sources)
        .map_err(|err| AppError::bad_request(format!("invalid sources: {err}")))?;
    let companies = parse_company_lines(&form.companies)
        .map_err(|err| AppError::bad_request(format!("invalid companies: {err}")))?;
    let mut indeed_searches = Vec::new();
    let indeed_query = form.indeed_query.trim();
    let indeed_location = form.indeed_location.trim();
    if !indeed_query.is_empty() || !indeed_location.is_empty() {
        if indeed_query.is_empty() {
            return Err(AppError::bad_request("indeed query is required"));
        }
        if indeed_location.is_empty() {
            return Err(AppError::bad_request("indeed location is required"));
        }
        indeed_searches.push(IndeedSearchInput {
            query: indeed_query.to_string(),
            location: indeed_location.to_string(),
        });
    }
    sync_posting_sources(&state, user.id, sources, companies, indeed_searches).await?;
    Ok(Redirect::to("/postings"))
}

async fn web_ingest_posting(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Redirect, AppError> {
    let user = auth::current_web_user(&state, &headers).await?;
    ingest_posting(&state, user.id, id).await?;
    Ok(Redirect::to("/postings"))
}

async fn web_generate_posting(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Redirect, AppError> {
    let user = auth::current_web_user(&state, &headers).await?;
    let (_, snapshot_id) =
        generate_from_posting(&state, user.id, id, PostingGenerateRequest::default()).await?;
    Ok(Redirect::to(&format!("/resumes/{snapshot_id}")))
}

async fn import_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ImportProfileRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    let inserted =
        db::import_profile(&state.pool, user.id, &request.yaml, &request.markdown_notes).await?;

    Ok(Json(serde_json::json!({
        "inserted": inserted,
        "status": "ok"
    })))
}

async fn list_profile_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListItemsQuery>,
) -> Result<Json<Vec<ProfileItem>>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    let items = db::list_profile_items(&state.pool, user.id, &query).await?;
    Ok(Json(items))
}

async fn upsert_profile_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<UpsertProfileItemRequest>,
) -> Result<Json<ProfileItem>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    let item = db::upsert_profile_item(&state.pool, user.id, &request).await?;
    Ok(Json(item))
}

async fn ingest_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<IngestRequest>,
) -> Result<Json<IngestResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    let job = ingest_one(&state, user.id, request).await?;
    Ok(Json(IngestResponse { job }))
}

async fn ingest_jobs_batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<BatchIngestRequest>,
) -> Result<Json<BatchIngestResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    if request.requests.len() > state.config.max_batch_size {
        return Err(AppError::bad_request(format!(
            "batch exceeds max size {}",
            state.config.max_batch_size
        )));
    }

    let mut jobs = Vec::with_capacity(request.requests.len());
    for req in request.requests {
        jobs.push(ingest_one(&state, user.id, req).await?);
    }

    Ok(Json(BatchIngestResponse { jobs }))
}

async fn generate_resume(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<GenerateRequest>,
) -> Result<Json<GenerateResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    let generated = generate_one(&state, user.id, &request).await?;
    Ok(Json(GenerateResponse {
        snapshot_id: generated.snapshot_id,
        status: "ready".to_string(),
    }))
}

async fn generate_resume_batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<BatchGenerateRequest>,
) -> Result<Json<BatchGenerateResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    if request.requests.len() > state.config.max_batch_size {
        return Err(AppError::bad_request(format!(
            "batch exceeds max size {}",
            state.config.max_batch_size
        )));
    }

    let mut results = Vec::with_capacity(request.requests.len());
    for req in &request.requests {
        let generated = generate_one(&state, user.id, req).await?;
        results.push(GenerateResponse {
            snapshot_id: generated.snapshot_id,
            status: "ready".to_string(),
        });
    }

    Ok(Json(BatchGenerateResponse { results }))
}

async fn list_resumes(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ResumeFilterQuery>,
) -> Result<impl IntoResponse, AppError> {
    let user = auth::current_web_user(&state, &headers).await?;
    let resumes = db::list_resumes(&state.pool, user.id, &query).await?;
    Ok(Html(
        ResumesTemplate {
            resumes,
            app_version: state.app_version.clone(),
        }
        .render()
        .map_err(|err| AppError::internal(err.to_string()))?,
    ))
}

async fn get_resume_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Html<String>, AppError> {
    let user = auth::current_web_user(&state, &headers).await?;
    let detail = db::get_resume_detail(&state.pool, user.id, id).await?;
    Ok(Html(
        ResumeDetailTemplate {
            detail,
            app_version: state.app_version.clone(),
        }
        .render()
        .map_err(|err| AppError::internal(err.to_string()))?,
    ))
}

async fn get_resume_compiled(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let user = auth::current_web_user(&state, &headers).await?;
    let latex_en = db::get_snapshot_latex_en(&state.pool, user.id, id).await?;
    let out_dir = PathBuf::from(&state.config.export_dir);
    let artifact = compile_latex_pdf(id, &latex_en, &out_dir, &state.config.tectonic_bin)
        .await
        .map_err(|err| AppError::internal(err.to_string()))?;
    let bytes = fs::read(&artifact.path).await?;
    let tex_path = artifact.path.with_extension("tex");
    let _ = fs::remove_file(&artifact.path).await;
    let _ = fs::remove_file(tex_path).await;

    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_DISPOSITION, "inline"),
        ],
        bytes,
    ))
}

async fn update_selection(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(request): Json<SelectionUpdateRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    db::update_selection_lock(
        &state.pool,
        user.id,
        id,
        request.profile_item_id,
        request.locked_by_user,
    )
    .await?;

    Ok(Json(serde_json::json!({ "status": "ok" })))
}

async fn export_resume(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(request): Json<ExportRequest>,
) -> Result<Json<ExportResponse>, AppError> {
    let user = auth::current_user(&state, &headers).await?;
    let payload = db::get_snapshot_payload(&state.pool, user.id, id).await?;
    let export_dir = PathBuf::from(&state.config.export_dir);
    let format = ExportFormat::parse(&request.format)
        .ok_or_else(|| AppError::bad_request("invalid format; use pdf|tex|json"))?;

    let artifact = export_snapshot(
        id,
        &payload,
        format,
        &export_dir,
        &state.config.tectonic_bin,
    )
    .await
    .map_err(|err| AppError::internal(err.to_string()))?;

    db::insert_export_artifact(
        &state.pool,
        user.id,
        id,
        artifact.format.as_str(),
        &artifact.path.to_string_lossy(),
        artifact.size_bytes as i64,
    )
    .await?;

    Ok(Json(ExportResponse {
        path: artifact.path.to_string_lossy().to_string(),
        format: artifact.format.as_str().to_string(),
        size_bytes: artifact.size_bytes,
    }))
}

async fn settings_page(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Html<String>, AppError> {
    let _user = auth::current_web_user(&state, &headers).await?;
    Ok(Html(
        SettingsTemplate {
            llm_enabled: state.llm.enabled(),
            tectonic_bin: state.config.tectonic_bin.clone(),
            app_version: state.app_version.clone(),
        }
        .render()
        .map_err(|err| AppError::internal(err.to_string()))?,
    ))
}

async fn version(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "version": state.app_version
    }))
}

async fn healthz(State(state): State<AppState>) -> Result<Json<serde_json::Value>, AppError> {
    let db_ok = sqlx::query("SELECT 1 as ok")
        .fetch_one(&state.pool)
        .await
        .is_ok();
    let tectonic_ok = tokio::process::Command::new(&state.config.tectonic_bin)
        .arg("--version")
        .output()
        .await
        .map(|x| x.status.success())
        .unwrap_or(false);

    Ok(Json(serde_json::json!({
        "status": if db_ok {"ok"} else {"degraded"},
        "database": db_ok,
        "tectonic": tectonic_ok,
        "llm_enabled": state.llm.enabled(),
    })))
}

async fn sync_posting_sources(
    state: &AppState,
    user_id: Uuid,
    sources: Vec<CompanySourceInput>,
    companies: Vec<CompanyResolverInput>,
    indeed_searches: Vec<IndeedSearchInput>,
) -> Result<PostingSyncResponse, AppError> {
    if sources.is_empty() && companies.is_empty() && indeed_searches.is_empty() {
        return Err(AppError::bad_request(
            "at least one posting source, company, or indeed search is required",
        ));
    }
    let total_sources = sources.len() + companies.len() + indeed_searches.len();
    if total_sources > state.config.max_batch_size {
        return Err(AppError::bad_request(format!(
            "source list exceeds max size {}",
            state.config.max_batch_size
        )));
    }

    let mut resolved_sources = Vec::new();
    let mut unresolved_companies = Vec::new();
    let mut sync_sources = sources;
    for company in companies {
        validate_required(&company.company, "company")?;
        if let Some(website_hint) = company.website_hint.as_deref() {
            validate_required(website_hint, "website hint")?;
        }
        match resolve_company_source(
            &state.config.careers_resolver_bin,
            &state.config.careers_resolver_script,
            state.config.careers_resolver_timeout_seconds,
            &company,
        )
        .await
        .map_err(|err| AppError::bad_request(format!("company resolution failed: {err}")))?
        {
            Ok(resolved) => {
                sync_sources.push(CompanySourceInput {
                    company: resolved.company.clone(),
                    url: resolved.source_url.clone(),
                });
                resolved_sources.push(resolved);
            }
            Err(unresolved) => unresolved_companies.push(unresolved),
        }
    }

    let mut unique_sources = Vec::new();
    let mut seen_source_urls = std::collections::HashSet::new();
    for source in sync_sources {
        let canonical_source_url = canonicalize_url(&source.url)
            .map_err(|err| AppError::bad_request(format!("invalid source url: {err}")))?;
        if seen_source_urls.insert(canonical_source_url.clone()) {
            unique_sources.push((source, canonical_source_url));
        }
    }

    let synced_sources = unique_sources.len() + indeed_searches.len();
    let mut discovered = 0usize;
    for (source, canonical_source_url) in unique_sources {
        validate_required(&source.company, "company")?;
        validate_required(&source.url, "source url")?;
        let adapter = detect_adapter(&source.url);
        let source_record = db::upsert_company_source(
            &state.pool,
            user_id,
            &source.company,
            &source.url,
            &canonical_source_url,
            adapter.as_str(),
        )
        .await?;

        let html = fetch_source_html(
            &state.http_client,
            &state.config.fetch_user_agent,
            &source.url,
        )
        .await
        .map_err(|err| AppError::bad_request(format!("source fetch failed: {err}")))?;
        let postings =
            extract_postings_from_html(&source.company, &source.url, &html, MAX_LINKS_PER_SOURCE)
                .map_err(|err| AppError::bad_request(format!("source parse failed: {err}")))?;
        db::mark_company_source_sync_success(&state.pool, user_id, source_record.id).await?;

        let mut seen_canonical_urls = Vec::with_capacity(postings.len());
        for posting in postings {
            seen_canonical_urls.push(posting.canonical_apply_url.clone());
            db::upsert_job_posting(&state.pool, user_id, source_record.id, &posting).await?;
        }
        if !seen_canonical_urls.is_empty() {
            db::mark_missing_postings_stale(
                &state.pool,
                user_id,
                source_record.id,
                &seen_canonical_urls,
            )
            .await?;
        }
        discovered += seen_canonical_urls.len();
    }
    for search in indeed_searches {
        validate_required(&search.query, "indeed query")?;
        validate_required(&search.location, "indeed location")?;
        let source_url = indeed_search_url(&search)
            .map_err(|err| AppError::bad_request(format!("invalid indeed search: {err}")))?;
        let source_company = indeed_search_source_company(&search);
        let canonical_source_url = canonicalize_url(&source_url)
            .map_err(|err| AppError::bad_request(format!("invalid indeed search url: {err}")))?;
        let source_record = db::upsert_company_source(
            &state.pool,
            user_id,
            &source_company,
            &source_url,
            &canonical_source_url,
            detect_adapter(&source_url).as_str(),
        )
        .await?;

        let postings = fetch_indeed_search_postings(
            &state.config.indeed_crawler_bin,
            &state.config.indeed_crawler_script,
            state.config.indeed_crawler_timeout_seconds,
            &search,
        )
        .await
        .map_err(|err| AppError::bad_request(format!("indeed search failed: {err}")))?;
        db::mark_company_source_sync_success(&state.pool, user_id, source_record.id).await?;

        let mut seen_canonical_urls = Vec::with_capacity(postings.len());
        for posting in postings {
            seen_canonical_urls.push(posting.canonical_apply_url.clone());
            db::upsert_job_posting(&state.pool, user_id, source_record.id, &posting).await?;
        }
        if !seen_canonical_urls.is_empty() {
            db::mark_missing_postings_stale(
                &state.pool,
                user_id,
                source_record.id,
                &seen_canonical_urls,
            )
            .await?;
        }
        discovered += seen_canonical_urls.len();
    }

    let postings = db::list_job_postings(&state.pool, user_id).await?;
    Ok(PostingSyncResponse {
        synced_sources,
        discovered,
        postings,
        resolved_sources,
        unresolved_companies,
    })
}

async fn ingest_posting(
    state: &AppState,
    user_id: Uuid,
    posting_id: Uuid,
) -> Result<(JobPostingRecord, JobDescription), AppError> {
    let posting = db::get_job_posting(&state.pool, user_id, posting_id).await?;
    if let Some(job_id) = posting.job_id {
        let job = db::get_job_description(&state.pool, user_id, job_id).await?;
        return Ok((posting, job));
    }

    let job = ingest_one(
        state,
        user_id,
        IngestRequest {
            source_type: SourceType::Url,
            text: None,
            file_path: None,
            url: Some(posting.apply_url.clone()),
        },
    )
    .await?;
    let posting =
        db::update_job_posting_job(&state.pool, user_id, posting_id, job.id, STATUS_INGESTED)
            .await?;
    Ok((posting, job))
}

async fn generate_from_posting(
    state: &AppState,
    user_id: Uuid,
    posting_id: Uuid,
    request: PostingGenerateRequest,
) -> Result<(JobPostingRecord, Uuid), AppError> {
    let posting = db::get_job_posting(&state.pool, user_id, posting_id).await?;
    let Some(job_id) = posting.job_id else {
        return Err(AppError::bad_request(
            "posting must be ingested before generating a resume",
        ));
    };
    let job = db::get_job_description(&state.pool, user_id, job_id).await?;
    let preset = request
        .preset
        .unwrap_or_else(|| choose_preset_for_job(&job));
    let generated = generate_one(
        state,
        user_id,
        &GenerateRequest {
            job_id,
            preset,
            page_limit: request.page_limit,
            llm_refine: request.llm_refine,
        },
    )
    .await?;
    let posting =
        db::update_job_posting_job(&state.pool, user_id, posting_id, job_id, STATUS_GENERATED)
            .await?;
    Ok((posting, generated.snapshot_id))
}

fn parse_optional_posting_generate_request(
    body: &Bytes,
) -> Result<PostingGenerateRequest, AppError> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(PostingGenerateRequest::default());
    }
    serde_json::from_slice(body)
        .map_err(|err| AppError::bad_request(format!("invalid generate request: {err}")))
}

async fn ingest_one(
    state: &AppState,
    user_id: Uuid,
    request: IngestRequest,
) -> Result<JobDescription, AppError> {
    let raw = match request.source_type {
        SourceType::Text => request
            .text
            .ok_or_else(|| AppError::bad_request("text is required for source_type=text"))?,
        SourceType::File => {
            let path = request.file_path.ok_or_else(|| {
                AppError::bad_request("file_path is required for source_type=file")
            })?;
            fs::read_to_string(path).await?
        }
        SourceType::Url => {
            let url = request
                .url
                .ok_or_else(|| AppError::bad_request("url is required for source_type=url"))?;
            let resp = state
                .http_client
                .get(url)
                .header("User-Agent", &state.config.fetch_user_agent)
                .send()
                .await?;
            if !resp.status().is_success() {
                return Err(AppError::bad_request(format!(
                    "url fetch failed with status {}",
                    resp.status()
                )));
            }
            let html = resp.text().await?;
            extract_readable_text(&html)
        }
    };

    let normalized = normalize_text(&raw);
    let keywords = extract_keywords(&normalized, 24);
    let must_haves = extract_must_haves(&raw);
    let language = detect_language(&raw).to_string();

    let job = JobDescription {
        id: Uuid::new_v4(),
        user_id,
        source_type: request.source_type,
        raw_text: raw,
        normalized_text: normalized,
        language,
        keywords,
        must_haves,
    };

    db::insert_job_description(&state.pool, &job).await?;
    Ok(job)
}

#[derive(Debug, Clone)]
struct GeneratedResume {
    snapshot_id: Uuid,
    preset: TailorPreset,
    selected_evidence: Vec<SelectedEvidence>,
}

async fn generate_one(
    state: &AppState,
    user_id: Uuid,
    request: &GenerateRequest,
) -> Result<GeneratedResume, AppError> {
    let job = db::get_job_description(&state.pool, user_id, request.job_id).await?;
    let items = db::list_profile_items_for_user(&state.pool, user_id).await?;
    if items.is_empty() {
        return Err(AppError::bad_request(
            "profile is empty; import profile before generating resumes",
        ));
    }

    let tailor_req = TailorRequest {
        job_id: request.job_id,
        preset: request.preset,
        language_mode: LanguageMode::Bilingual,
        page_limit: request.page_limit,
        llm_refine: request.llm_refine,
    };

    let ranked = score_profile_items(&tailor_req, &job, &items);
    let selected = if request.page_limit <= 1 {
        select_for_one_page(&ranked, &items)
    } else {
        ranked.into_iter().take(18).collect()
    };

    let mut refined_items = items.clone();
    if request.llm_refine && state.llm.enabled() {
        apply_llm_refinement(state.llm.clone(), &selected, &mut refined_items).await;
    }

    let payload = build_payload(&refined_items, &selected, request.preset);
    let latex_zh = render_latex(&payload, "zh");
    let latex_en = render_latex(&payload, "en");
    let selected_evidence = build_selected_evidence(&refined_items, &selected);

    let run_id = db::create_tailor_run(&state.pool, user_id, job.id, request.preset).await?;
    db::insert_run_selections(&state.pool, run_id, &selected).await?;

    let snapshot_id = db::insert_resume_snapshot(
        &state.pool,
        db::SnapshotInsert {
            user_id,
            job_id: job.id,
            run_id,
            preset: request.preset,
            latex_zh: &latex_zh,
            latex_en: &latex_en,
            payload: &payload,
        },
    )
    .await?;

    info!(snapshot_id = %snapshot_id, "resume snapshot generated");
    Ok(GeneratedResume {
        snapshot_id,
        preset: request.preset,
        selected_evidence,
    })
}

fn build_selected_evidence(
    items: &[ProfileItem],
    selected: &[tailor_core::SelectionDecision],
) -> Vec<SelectedEvidence> {
    let item_lookup: std::collections::HashMap<Uuid, &ProfileItem> =
        items.iter().map(|item| (item.id, item)).collect();

    selected
        .iter()
        .filter_map(|decision| {
            let item = item_lookup.get(&decision.profile_item_id)?;
            let body = if !item.body_en.trim().is_empty() {
                item.body_en.trim().to_string()
            } else {
                item.body_zh.trim().to_string()
            };
            Some(SelectedEvidence {
                profile_item_id: item.id,
                item_type: item.item_type_label().to_string(),
                title: item.title.clone(),
                body,
                tags: item.tags.clone(),
                score: decision.score,
                reason_codes: decision.reason_codes.clone(),
            })
        })
        .collect()
}

fn build_payload(
    items: &[ProfileItem],
    selected: &[tailor_core::SelectionDecision],
    preset: TailorPreset,
) -> serde_json::Value {
    let item_lookup: std::collections::HashMap<Uuid, &ProfileItem> =
        items.iter().map(|x| (x.id, x)).collect();
    let mut sections: BTreeMap<String, Vec<&ProfileItem>> = BTreeMap::new();

    for decision in selected {
        if let Some(item) = item_lookup.get(&decision.profile_item_id) {
            sections
                .entry(format!("{:?}", item.item_type))
                .or_default()
                .push(*item);
        }
    }

    let sections_json = sections
        .into_iter()
        .map(|(title, section_items)| {
            serde_json::json!({
                "title": title,
                "items": section_items
            })
        })
        .collect::<Vec<_>>();

    serde_json::json!({
        "name": "Alex Morgan",
        "preset": preset.display_name(),
        "generated_at": Utc::now(),
        "sections": sections_json,
    })
}

async fn apply_llm_refinement(
    llm: Arc<dyn LlmRefiner>,
    selections: &[tailor_core::SelectionDecision],
    items: &mut [ProfileItem],
) {
    let lookup: std::collections::HashMap<Uuid, usize> =
        items.iter().enumerate().map(|(i, it)| (it.id, i)).collect();

    for selection in selections.iter() {
        if let Some(idx) = lookup.get(&selection.profile_item_id) {
            let item = &mut items[*idx];
            let original_en = item.body_en.clone();
            let original_zh = item.body_zh.clone();

            match llm.refine(&original_en, "English").await {
                Ok(v) => item.body_en = v,
                Err(err) => error!(error = %err, "llm refine failed for english"),
            }
            match llm.refine(&original_zh, "Chinese").await {
                Ok(v) => item.body_zh = v,
                Err(err) => error!(error = %err, "llm refine failed for chinese"),
            }
        }
    }
}
