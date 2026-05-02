use anyhow::{Context, Result};
use chrono::{Datelike, Utc};
use serde::{Deserialize, Serialize};
use tailor_core::{ItemType, ProfileItem};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileMaster {
    pub full_name: String,
    pub preferred_name: Option<String>,
    pub email: String,
    pub phone: Option<String>,
    pub linkedin: Option<String>,
    pub github: Option<String>,
    #[serde(default)]
    pub items: Vec<ProfileSeedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileSeedItem {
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

#[derive(Debug, Clone)]
pub struct IngestResult {
    pub profile: ProfileMaster,
    pub items: Vec<ProfileItem>,
    pub notes_item: Option<ProfileItem>,
}

pub fn parse_profile_yaml(yaml: &str) -> Result<ProfileMaster> {
    serde_yaml::from_str::<ProfileMaster>(yaml).context("failed to parse profile yaml")
}

pub fn parse_notes_markdown(markdown: &str, user_id: Uuid) -> Option<ProfileItem> {
    let cleaned = markdown.trim();
    if cleaned.is_empty() {
        return None;
    }

    Some(ProfileItem {
        id: Uuid::new_v4(),
        user_id,
        item_type: ItemType::Note,
        title: "Long-form profile notes".to_string(),
        body_zh: cleaned.to_string(),
        body_en: cleaned.to_string(),
        evidence: None,
        impact_score: 0.1,
        tags: vec!["notes".to_string(), "supplemental".to_string()],
        date_range: Some(Utc::now().year().to_string()),
        priority: 1,
    })
}

pub fn normalize_profile(yaml: &str, markdown_notes: &str, user_id: Uuid) -> Result<IngestResult> {
    let parsed = parse_profile_yaml(yaml)?;
    let mut items = Vec::with_capacity(parsed.items.len());

    for entry in &parsed.items {
        items.push(ProfileItem {
            id: Uuid::new_v4(),
            user_id,
            item_type: entry.item_type.clone(),
            title: entry.title.clone(),
            body_zh: entry.body_zh.clone(),
            body_en: entry.body_en.clone(),
            evidence: entry.evidence.clone(),
            impact_score: entry.impact_score,
            tags: entry.tags.clone(),
            date_range: entry.date_range.clone(),
            priority: entry.priority,
        });
    }

    Ok(IngestResult {
        profile: parsed,
        notes_item: parse_notes_markdown(markdown_notes, user_id),
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes_profile() {
        let yaml = r#"
full_name: Alex Morgan
email: alex@example.test
items:
  - item_type: education
    title: UBC
    body_en: Computer Science BSc
    tags: [education, cs]
"#;

        let result = normalize_profile(yaml, "# Notes\n\nLong notes", Uuid::new_v4()).unwrap();
        assert_eq!(result.profile.full_name, "Alex Morgan");
        assert_eq!(result.items.len(), 1);
        assert!(result.notes_item.is_some());
    }
}
