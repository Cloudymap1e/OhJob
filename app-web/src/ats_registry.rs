use std::sync::OnceLock;

use serde::Deserialize;
use url::Url;

#[derive(Debug, Deserialize)]
pub struct AtsRegistry {
    pub ats: Vec<AtsRegistryEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AtsRegistryEntry {
    pub id: String,
    pub label: String,
    pub posting_sync_supported: bool,
    pub form_dry_run_supported: bool,
    #[serde(default)]
    pub host_suffixes: Vec<String>,
    #[serde(default)]
    pub path_keywords: Vec<String>,
    #[serde(default)]
    pub example_source_urls: Vec<String>,
    #[serde(default)]
    pub slug_source_templates: Vec<String>,
    #[serde(default)]
    pub search_templates: Vec<String>,
}


static REGISTRY: OnceLock<AtsRegistry> = OnceLock::new();

pub fn registry() -> &'static AtsRegistry {
    REGISTRY.get_or_init(|| {
        serde_json::from_str(include_str!("../../support/ats_registry.json"))
            .expect("support/ats_registry.json must be valid")
    })
}

pub fn entries() -> &'static [AtsRegistryEntry] {
    &registry().ats
}

pub fn entry_by_id(id: &str) -> Option<&'static AtsRegistryEntry> {
    entries().iter().find(|entry| entry.id == id)
}

pub fn detect_adapter_id(url: &Url) -> Option<&'static str> {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let full = format!("{}{}", host, url.path()).to_ascii_lowercase();

    entries().iter().find_map(|entry| {
        let host_match = entry.host_suffixes.iter().any(|suffix| {
            let suffix = suffix.to_ascii_lowercase();
            host == suffix || host.ends_with(&format!(".{suffix}"))
        });
        let path_match = entry
            .path_keywords
            .iter()
            .any(|keyword| full.contains(&keyword.to_ascii_lowercase()));
        (host_match || path_match).then_some(entry.id.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_expected_wave_one_entries() {
        let ids = entries().iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>();
        for expected in [
            "greenhouse",
            "lever",
            "ashby",
            "indeed",
            "workday",
            "smartrecruiters",
            "icims",
            "jobvite",
            "workable",
            "recruitee",
            "teamtailor",
            "personio",
        ] {
            assert!(ids.contains(&expected), "missing {expected}");
        }
    }
}
