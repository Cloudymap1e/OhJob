use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tailor_core::{ItemType, JobDescription, ProfileItem, SourceType, TailorPreset};
use uuid::Uuid;

use crate::postings::{CompanyResolverInput, CompanySourceInput, IndeedSearchInput, ResolvedCompanySource, UnresolvedCompany};

#[derive(Debug, Clone, Deserialize)]
pub struct ImportProfileRequest {
    pub yaml: String,
    #[serde(default)]
    pub markdown_notes: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListItemsQuery {
    #[serde(rename = "type")]
    pub item_type: Option<String>,
    pub lang: Option<String>,
    pub tag: Option<String>,
    pub strength: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertProfileItemRequest {
    pub id: Option<Uuid>,
    pub item_type: ItemType,
    pub title: String,
    #[serde(default)]
    pub body_zh: String,
    #[serde(default)]
    pub body_en: String,
    #[serde(default)]
    pub evidence: Option<String>,
    #[serde(default)]
    pub impact_score: f64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub date_range: Option<String>,
    #[serde(default = "default_priority")]
    pub priority: i32,
}

fn default_priority() -> i32 {
    5
}

#[derive(Debug, Clone, Deserialize)]
pub struct IngestRequest {
    pub source_type: SourceType,
    pub text: Option<String>,
    pub file_path: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchIngestRequest {
    pub requests: Vec<IngestRequest>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IngestResponse {
    pub job: JobDescription,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchIngestResponse {
    pub jobs: Vec<JobDescription>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GenerateRequest {
    pub job_id: Uuid,
    pub preset: TailorPreset,
    #[serde(default = "default_page_limit")]
    pub page_limit: usize,
    #[serde(default)]
    pub llm_refine: bool,
}

fn default_page_limit() -> usize {
    1
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchGenerateRequest {
    pub requests: Vec<GenerateRequest>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GenerateResponse {
    pub snapshot_id: Uuid,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchGenerateResponse {
    pub results: Vec<GenerateResponse>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PostingSyncRequest {
    #[serde(default)]
    pub sources: Vec<CompanySourceInput>,
    #[serde(default)]
    pub companies: Vec<CompanyResolverInput>,
    #[serde(default)]
    pub indeed_searches: Vec<IndeedSearchInput>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PostingSyncForm {
    #[serde(default)]
    pub sources: String,
    #[serde(default)]
    pub companies: String,
    #[serde(default)]
    pub indeed_query: String,
    #[serde(default)]
    pub indeed_location: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompanySourceRecord {
    pub id: Uuid,
    pub company: String,
    pub source_url: String,
    pub canonical_source_url: String,
    pub adapter: String,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JobPostingRecord {
    pub id: Uuid,
    pub company: String,
    pub title: String,
    pub source_url: String,
    pub apply_url: String,
    pub adapter: String,
    pub status: String,
    pub job_id: Option<Uuid>,
    pub last_seen_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl JobPostingRecord {
    pub fn can_ingest(&self) -> bool {
        self.job_id.is_none()
    }

    pub fn can_generate(&self) -> bool {
        self.job_id.is_some()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PostingSyncResponse {
    pub synced_sources: usize,
    pub discovered: usize,
    pub postings: Vec<JobPostingRecord>,
    pub resolved_sources: Vec<ResolvedCompanySource>,
    pub unresolved_companies: Vec<UnresolvedCompany>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PostingSupportEntry {
    pub id: String,
    pub label: String,
    pub posting_sync_supported: bool,
    pub form_dry_run_supported: bool,
    pub example_source_urls: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PostingSupportResponse {
    pub ats: Vec<PostingSupportEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PostingIngestResponse {
    pub posting: JobPostingRecord,
    pub job: JobDescription,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PostingGenerateRequest {
    #[serde(default)]
    pub preset: Option<TailorPreset>,
    #[serde(default = "default_page_limit")]
    pub page_limit: usize,
    #[serde(default)]
    pub llm_refine: bool,
}

impl Default for PostingGenerateRequest {
    fn default() -> Self {
        Self {
            preset: None,
            page_limit: default_page_limit(),
            llm_refine: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PostingGenerateResponse {
    pub posting: JobPostingRecord,
    pub snapshot_id: Uuid,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResumeFilterQuery {
    pub preset: Option<String>,
    pub keyword: Option<String>,
    pub language: Option<String>,
    pub company: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResumeListItem {
    pub id: Uuid,
    pub preset: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResumeDetailResponse {
    pub snapshot: ResumeListItem,
    pub latex_zh: String,
    pub latex_en: String,
    pub payload: serde_json::Value,
    pub selections: Vec<SelectionRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectionUpdateRequest {
    pub profile_item_id: Uuid,
    pub locked_by_user: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportRequest {
    pub format: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportResponse {
    pub path: String,
    pub format: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DashboardData {
    pub profile_item_count: i64,
    pub recent_resumes: Vec<ResumeListItem>,
    pub presets: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileData {
    pub items: Vec<ProfileItem>,
    pub completeness_score: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct SelectionRow {
    pub profile_item_id: Uuid,
    pub score: f64,
    pub reason_codes: Vec<String>,
    pub locked_by_user: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthUser {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: AuthUser,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RequestCodeRequest {
    pub email: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VerifyCodeRequest {
    pub email: String,
    pub code: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeResponse {
    pub user: AuthUser,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileContact {
    pub full_name: String,
    pub preferred_name: Option<String>,
    pub email: String,
    pub phone: Option<String>,
    pub linkedin: Option<String>,
    pub github: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommonAnswerRecord {
    pub id: Uuid,
    pub key: String,
    pub label: String,
    pub answer: String,
    pub is_sensitive: bool,
    pub tags: Vec<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertCommonAnswerRequest {
    pub id: Option<Uuid>,
    pub key: String,
    pub label: String,
    pub answer: String,
    #[serde(default)]
    pub is_sensitive: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentRecord {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub url: Option<String>,
    pub path: Option<String>,
    pub mime_type: Option<String>,
    pub size_bytes: Option<i64>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertDocumentRequest {
    pub id: Option<Uuid>,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtensionContextResponse {
    pub user: AuthUser,
    pub profile: ProfileContact,
    pub profile_item_count: i64,
    pub common_answers: Vec<CommonAnswerRecord>,
    pub documents: Vec<DocumentRecord>,
    pub recent_resumes: Vec<ResumeListItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormFieldDescriptor {
    pub field_key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub input_type: String,
    #[serde(default)]
    pub autocomplete: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub current_value: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FormFillDraftRequest {
    pub page_url: String,
    #[serde(default = "default_form_adapter")]
    pub adapter: String,
    #[serde(default = "default_automation_stage")]
    pub automation_stage: i32,
    #[serde(default)]
    pub use_ai_fallback: bool,
    #[serde(default)]
    pub fields: Vec<FormFieldDescriptor>,
}

fn default_form_adapter() -> String {
    "generic".to_string()
}

fn default_automation_stage() -> i32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormFillSuggestion {
    pub field_key: String,
    pub value: String,
    pub confidence: f64,
    pub source: String,
    pub requires_review: bool,
    pub reason: String,
    pub sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormFillSkippedField {
    pub field_key: String,
    pub reason: String,
    pub sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormFillDraftResponse {
    pub automation_stage: i32,
    pub suggestions: Vec<FormFillSuggestion>,
    pub skipped: Vec<FormFillSkippedField>,
    pub policy: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ApplicationDraftRequest {
    pub page_url: String,
    #[serde(default)]
    pub page_title: Option<String>,
    pub page_text: String,
    #[serde(default = "default_form_adapter")]
    pub adapter: String,
    #[serde(default = "default_automation_stage")]
    pub automation_stage: i32,
    #[serde(default)]
    pub preset: Option<TailorPreset>,
    #[serde(default)]
    pub use_ai_fallback: bool,
    #[serde(default)]
    pub fields: Vec<FormFieldDescriptor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectedEvidence {
    pub profile_item_id: Uuid,
    pub item_type: String,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub score: f64,
    pub reason_codes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResumeArtifactMetadata {
    pub snapshot_id: Uuid,
    pub compiled_pdf_url: String,
    pub filename_hint: String,
    pub upload_policy: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplicationDraftResponse {
    pub job_id: Uuid,
    pub snapshot_id: Uuid,
    pub preset: String,
    pub selected_evidence: Vec<SelectedEvidence>,
    pub resume: ResumeArtifactMetadata,
    pub form_fill: FormFillDraftResponse,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CoverLetterGenerateRequest {
    #[serde(default)]
    pub job_id: Option<Uuid>,
    #[serde(default)]
    pub job_text: Option<String>,
    pub company: String,
    pub role: String,
    #[serde(default = "default_cover_letter_language")]
    pub language: String,
    #[serde(default)]
    pub use_ai: bool,
}

fn default_cover_letter_language() -> String {
    "en".to_string()
}

#[derive(Debug, Clone, Serialize)]
pub struct CoverLetterResponse {
    pub id: Uuid,
    pub company: String,
    pub role: String,
    pub body: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApplicationCreateRequest {
    pub company: String,
    pub role: String,
    #[serde(default)]
    pub job_url: Option<String>,
    #[serde(default)]
    pub job_id: Option<Uuid>,
    #[serde(default)]
    pub snapshot_id: Option<Uuid>,
    #[serde(default)]
    pub cover_letter_id: Option<Uuid>,
    #[serde(default = "default_application_status")]
    pub status: String,
    #[serde(default)]
    pub notes: Option<String>,
}

fn default_application_status() -> String {
    "draft".to_string()
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplicationResponse {
    pub id: Uuid,
    pub company: String,
    pub role: String,
    pub job_url: Option<String>,
    pub status: String,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
}
