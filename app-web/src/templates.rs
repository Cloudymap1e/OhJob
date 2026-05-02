use crate::models::{
    DashboardData, JobPostingRecord, PostingSupportEntry, ProfileData, ResumeDetailResponse,
    ResumeListItem,
};
use askama::Template;

#[derive(Template)]
#[template(path = "dashboard.html")]
pub struct DashboardTemplate {
    pub data: DashboardData,
    pub app_version: String,
}

#[derive(Template)]
#[template(path = "login.html")]
pub struct LoginTemplate {
    pub error_message: String,
    pub has_error: bool,
    pub app_version: String,
}

#[derive(Template)]
#[template(path = "profile.html")]
pub struct ProfileTemplate {
    pub data: ProfileData,
    pub app_version: String,
}

#[derive(Template)]
#[template(path = "resumes.html")]
pub struct ResumesTemplate {
    pub resumes: Vec<ResumeListItem>,
    pub app_version: String,
}

#[derive(Template)]
#[template(path = "postings.html")]
pub struct PostingsTemplate {
    pub sources_input: String,
    pub companies_input: String,
    pub support_entries: Vec<PostingSupportEntry>,
    pub postings: Vec<JobPostingRecord>,
    pub app_version: String,
}

#[derive(Template)]
#[template(path = "resume_detail.html")]
pub struct ResumeDetailTemplate {
    pub detail: ResumeDetailResponse,
    pub app_version: String,
}

#[derive(Template)]
#[template(path = "settings.html")]
pub struct SettingsTemplate {
    pub llm_enabled: bool,
    pub tectonic_bin: String,
    pub app_version: String,
}
