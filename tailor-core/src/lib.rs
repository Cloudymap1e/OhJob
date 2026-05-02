use chrono::{Datelike, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ItemType {
    Summary,
    Education,
    Experience,
    Project,
    Award,
    Skill,
    Certification,
    Note,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    Text,
    File,
    Url,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LanguageMode {
    Bilingual,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TailorPreset {
    SoftwareEngineer,
    BackendEngineer,
    FullstackEngineer,
    MlEngineer,
    DataEngineer,
    InfraDevops,
    ResearchEngineer,
    TechnicalPm,
}

impl TailorPreset {
    pub fn all() -> [TailorPreset; 8] {
        [
            TailorPreset::SoftwareEngineer,
            TailorPreset::BackendEngineer,
            TailorPreset::FullstackEngineer,
            TailorPreset::MlEngineer,
            TailorPreset::DataEngineer,
            TailorPreset::InfraDevops,
            TailorPreset::ResearchEngineer,
            TailorPreset::TechnicalPm,
        ]
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            TailorPreset::SoftwareEngineer => "Software Engineer",
            TailorPreset::BackendEngineer => "Backend Engineer",
            TailorPreset::FullstackEngineer => "Fullstack Engineer",
            TailorPreset::MlEngineer => "ML Engineer",
            TailorPreset::DataEngineer => "Data Engineer",
            TailorPreset::InfraDevops => "Infrastructure/DevOps",
            TailorPreset::ResearchEngineer => "Research Engineer",
            TailorPreset::TechnicalPm => "Technical PM",
        }
    }

    pub fn weight_for_item_type(&self, item_type: &ItemType) -> f64 {
        match (self, item_type) {
            (_, ItemType::Summary) => 0.85,
            (_, ItemType::Education) => 0.9,
            (_, ItemType::Experience) => 1.35,
            (_, ItemType::Project) => 1.2,
            (_, ItemType::Award) => 0.9,
            (_, ItemType::Skill) => 1.15,
            (_, ItemType::Certification) => 0.8,
            (_, ItemType::Note) => 0.4,
        }
    }

    pub fn tags(&self) -> &'static [&'static str] {
        match self {
            TailorPreset::SoftwareEngineer => &["software", "api", "distributed", "backend"],
            TailorPreset::BackendEngineer => &["backend", "database", "api", "microservice"],
            TailorPreset::FullstackEngineer => &["frontend", "backend", "react", "api"],
            TailorPreset::MlEngineer => &["ml", "deep learning", "model", "python"],
            TailorPreset::DataEngineer => &["data", "pipeline", "etl", "warehouse"],
            TailorPreset::InfraDevops => &["devops", "kubernetes", "cloud", "ci/cd"],
            TailorPreset::ResearchEngineer => &["research", "algorithm", "publication", "analysis"],
            TailorPreset::TechnicalPm => &["product", "stakeholder", "roadmap", "leadership"],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileItem {
    pub id: Uuid,
    pub user_id: Uuid,
    pub item_type: ItemType,
    pub title: String,
    pub body_zh: String,
    pub body_en: String,
    pub evidence: Option<String>,
    pub impact_score: f64,
    pub tags: Vec<String>,
    pub date_range: Option<String>,
    pub priority: i32,
}

impl ProfileItem {
    pub fn item_type_label(&self) -> &'static str {
        match self.item_type {
            ItemType::Summary => "summary",
            ItemType::Education => "education",
            ItemType::Experience => "experience",
            ItemType::Project => "project",
            ItemType::Award => "award",
            ItemType::Skill => "skill",
            ItemType::Certification => "certification",
            ItemType::Note => "note",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobDescription {
    pub id: Uuid,
    pub user_id: Uuid,
    pub source_type: SourceType,
    pub raw_text: String,
    pub normalized_text: String,
    pub language: String,
    pub keywords: Vec<String>,
    pub must_haves: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TailorRequest {
    pub job_id: Uuid,
    pub preset: TailorPreset,
    pub language_mode: LanguageMode,
    pub page_limit: usize,
    pub llm_refine: bool,
}

impl TailorRequest {
    pub fn new(job_id: Uuid, preset: TailorPreset) -> Self {
        Self {
            job_id,
            preset,
            language_mode: LanguageMode::Bilingual,
            page_limit: 1,
            llm_refine: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectionDecision {
    pub profile_item_id: Uuid,
    pub score: f64,
    pub reason_codes: Vec<String>,
    pub locked_by_user: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeSnapshot {
    pub id: Uuid,
    pub user_id: Uuid,
    pub job_id: Uuid,
    pub preset: TailorPreset,
    pub latex_zh: String,
    pub latex_en: String,
    pub json_payload: serde_json::Value,
    pub status: String,
    pub created_at: chrono::DateTime<Utc>,
}

pub fn normalize_text(input: &str) -> String {
    input
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn extract_keywords(text: &str, limit: usize) -> Vec<String> {
    let stopwords: HashSet<&str> = [
        "the", "and", "or", "to", "of", "for", "in", "a", "an", "with", "is", "on", "as", "at",
        "be", "by", "you", "we", "our", "this", "that", "from", "will", "are", "have",
    ]
    .into_iter()
    .collect();
    let mut counts: HashMap<String, usize> = HashMap::new();

    for token in normalize_text(text).split_whitespace() {
        if token.len() < 3 || stopwords.contains(token) {
            continue;
        }
        *counts.entry(token.to_string()).or_insert(0) += 1;
    }

    let mut ordered = counts.into_iter().collect::<Vec<_>>();
    ordered.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ordered.into_iter().take(limit).map(|x| x.0).collect()
}

fn parse_latest_year(range: &Option<String>) -> Option<i32> {
    let Some(value) = range else {
        return None;
    };
    let mut year = None;
    for token in value.split(|c: char| !c.is_ascii_digit()) {
        if token.len() == 4 {
            if let Ok(v) = token.parse::<i32>() {
                if v > 1970 && v < 2100 {
                    year = Some(v);
                }
            }
        }
    }
    year
}

pub fn body_for_lang<'a>(item: &'a ProfileItem, lang: &str) -> &'a str {
    match lang {
        "zh" if !item.body_zh.trim().is_empty() => &item.body_zh,
        "en" if !item.body_en.trim().is_empty() => &item.body_en,
        "zh" => &item.body_en,
        _ => &item.body_zh,
    }
}

pub fn score_profile_items(
    request: &TailorRequest,
    job: &JobDescription,
    profile_items: &[ProfileItem],
) -> Vec<SelectionDecision> {
    let mut corpus = Vec::with_capacity(profile_items.len());
    for item in profile_items {
        corpus.push(normalize_text(&format!(
            "{} {} {} {}",
            item.title,
            item.body_zh,
            item.body_en,
            item.tags.join(" ")
        )));
    }

    let mut doc_freq: HashMap<String, usize> = HashMap::new();
    for doc in &corpus {
        let mut unique: HashSet<&str> = HashSet::new();
        for t in doc.split_whitespace() {
            unique.insert(t);
        }
        for term in unique {
            *doc_freq.entry(term.to_string()).or_insert(0) += 1;
        }
    }

    let mut jd_terms = extract_keywords(&job.normalized_text, 40);
    jd_terms.extend(job.keywords.iter().cloned());
    jd_terms.extend(job.must_haves.iter().cloned());

    let preset_tags: HashSet<&str> = request.preset.tags().iter().copied().collect();
    let now_year = Utc::now().year();

    let mut decisions = Vec::with_capacity(profile_items.len());
    for (idx, item) in profile_items.iter().enumerate() {
        let mut score = 0.0;
        let mut reason_codes = Vec::new();
        let doc = &corpus[idx];

        let mut term_hits = 0usize;
        for term in &jd_terms {
            let tf = doc.split_whitespace().filter(|t| *t == term).count() as f64;
            if tf == 0.0 {
                continue;
            }
            term_hits += 1;
            let df = *doc_freq.get(term).unwrap_or(&1) as f64;
            let idf = ((profile_items.len() as f64 + 1.0) / (df + 1.0)).ln() + 1.0;
            score += tf * idf;
        }
        if term_hits > 0 {
            reason_codes.push("keyword_overlap".to_string());
        }

        let tag_match = item
            .tags
            .iter()
            .filter(|tag| preset_tags.contains(tag.to_lowercase().as_str()))
            .count() as f64;
        if tag_match > 0.0 {
            score += tag_match * 1.7;
            reason_codes.push("preset_tag_match".to_string());
        }

        let mut has_digit = false;
        for ch in item.body_en.chars().chain(item.body_zh.chars()) {
            if ch.is_ascii_digit() {
                has_digit = true;
                break;
            }
        }
        if has_digit {
            score += 0.8;
            reason_codes.push("quantified_impact".to_string());
        }

        score += item.impact_score.max(0.0) * 1.2;
        if item.impact_score > 0.0 {
            reason_codes.push("impact_score".to_string());
        }

        if let Some(year) = parse_latest_year(&item.date_range) {
            let age = (now_year - year).max(0) as f64;
            let recency = (3.5 - age * 0.45).max(0.2);
            score += recency;
            reason_codes.push("recency".to_string());
        }

        score *= request.preset.weight_for_item_type(&item.item_type);

        decisions.push(SelectionDecision {
            profile_item_id: item.id,
            score,
            reason_codes,
            locked_by_user: false,
        });
    }

    decisions.sort_by(|a, b| b.score.total_cmp(&a.score));
    decisions
}

pub fn select_for_one_page(
    ranked: &[SelectionDecision],
    profile_items: &[ProfileItem],
) -> Vec<SelectionDecision> {
    let quotas: HashMap<ItemType, usize> = HashMap::from([
        (ItemType::Summary, 1),
        (ItemType::Education, 2),
        (ItemType::Experience, 4),
        (ItemType::Project, 4),
        (ItemType::Award, 2),
        (ItemType::Skill, 2),
        (ItemType::Certification, 1),
        (ItemType::Note, 1),
    ]);

    let kind_by_id: HashMap<Uuid, ItemType> = profile_items
        .iter()
        .map(|i| (i.id, i.item_type.clone()))
        .collect();

    let mut used: HashMap<ItemType, usize> = HashMap::new();
    let mut selected = Vec::new();

    for decision in ranked {
        if let Some(kind) = kind_by_id.get(&decision.profile_item_id) {
            let allowed = quotas.get(kind).copied().unwrap_or(0);
            let current = used.get(kind).copied().unwrap_or(0);
            if current >= allowed {
                continue;
            }
            used.insert(kind.clone(), current + 1);
            selected.push(decision.clone());
        }
    }

    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(
        id: Uuid,
        item_type: ItemType,
        title: &str,
        body_en: &str,
        tags: &[&str],
    ) -> ProfileItem {
        ProfileItem {
            id,
            user_id: Uuid::new_v4(),
            item_type,
            title: title.to_string(),
            body_zh: String::new(),
            body_en: body_en.to_string(),
            evidence: None,
            impact_score: 1.0,
            tags: tags.iter().map(|x| x.to_string()).collect(),
            date_range: Some("2024-2025".to_string()),
            priority: 1,
        }
    }

    #[test]
    fn keyword_match_is_ranked_higher() {
        let job = JobDescription {
            id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            source_type: SourceType::Text,
            raw_text: "Need backend engineer with Rust and PostgreSQL".to_string(),
            normalized_text: normalize_text("Need backend engineer with Rust and PostgreSQL"),
            language: "en".to_string(),
            keywords: vec!["rust".to_string(), "postgresql".to_string()],
            must_haves: vec![],
        };
        let req = TailorRequest::new(job.id, TailorPreset::BackendEngineer);
        let rust_item = item(
            Uuid::new_v4(),
            ItemType::Experience,
            "Backend API",
            "Built rust service with postgresql",
            &["backend"],
        );
        let other_item = item(
            Uuid::new_v4(),
            ItemType::Experience,
            "Frontend",
            "Built static website",
            &["frontend"],
        );

        let ranked = score_profile_items(&req, &job, &[rust_item.clone(), other_item.clone()]);
        assert_eq!(
            ranked.first().map(|x| x.profile_item_id),
            Some(rust_item.id)
        );
    }

    #[test]
    fn one_page_quota_limits_projects() {
        let mut ranked = Vec::new();
        let mut items = Vec::new();
        for _ in 0..7 {
            let id = Uuid::new_v4();
            ranked.push(SelectionDecision {
                profile_item_id: id,
                score: 10.0,
                reason_codes: vec!["test".to_string()],
                locked_by_user: false,
            });
            items.push(item(id, ItemType::Project, "Proj", "Desc", &["backend"]));
        }

        let selected = select_for_one_page(&ranked, &items);
        assert_eq!(selected.len(), 4);
    }

    #[test]
    fn fallback_language_body_works() {
        let mut it = item(
            Uuid::new_v4(),
            ItemType::Summary,
            "Summary",
            "English body",
            &[],
        );
        it.body_zh = String::new();

        assert_eq!(body_for_lang(&it, "en"), "English body");
        assert_eq!(body_for_lang(&it, "zh"), "English body");
    }
}
