use crate::models::{
    CommonAnswerRecord, FormFieldDescriptor, FormFillDraftResponse, FormFillSkippedField,
    FormFillSuggestion, ProfileContact, SelectedEvidence,
};

const SENSITIVE_TERMS: &[&str] = &[
    "eeo",
    "gender",
    "race",
    "ethnicity",
    "disability",
    "veteran",
    "sponsorship",
    "visa",
    "work authorization",
    "authorized to work",
    "salary",
    "compensation",
    "expected pay",
    "date of birth",
    "birthdate",
];

pub fn draft_form_fill(
    automation_stage: i32,
    fields: &[FormFieldDescriptor],
    profile: &ProfileContact,
    answers: &[CommonAnswerRecord],
) -> FormFillDraftResponse {
    draft_form_fill_with_context(
        automation_stage,
        fields,
        profile,
        answers,
        EvidenceFillContext {
            selected_evidence: &[],
            job_text: "",
            page_title: None,
        },
    )
}

#[derive(Debug, Clone, Copy)]
pub struct EvidenceFillContext<'a> {
    pub selected_evidence: &'a [SelectedEvidence],
    pub job_text: &'a str,
    pub page_title: Option<&'a str>,
}

pub fn draft_form_fill_with_context(
    automation_stage: i32,
    fields: &[FormFieldDescriptor],
    profile: &ProfileContact,
    answers: &[CommonAnswerRecord],
    context: EvidenceFillContext<'_>,
) -> FormFillDraftResponse {
    let safe_stage = automation_stage.clamp(0, 3);
    let mut suggestions = Vec::new();
    let mut skipped = Vec::new();

    for field in fields {
        if is_file_upload_field(field) {
            skipped.push(FormFillSkippedField {
                field_key: field.field_key.clone(),
                reason: "manual_resume_upload_required".to_string(),
                sensitive: false,
            });
            continue;
        }

        let sensitive = is_sensitive_field(field);
        if sensitive {
            if let Some(answer) = explicit_common_answer(field, answers, true) {
                suggestions.push(suggestion(
                    field,
                    &answer.answer,
                    0.95,
                    "explicit_common_answer",
                    safe_stage,
                    "sensitive field filled only from an explicit saved answer",
                    true,
                ));
            } else {
                skipped.push(FormFillSkippedField {
                    field_key: field.field_key.clone(),
                    reason: "sensitive_requires_explicit_answer".to_string(),
                    sensitive: true,
                });
            }
            continue;
        }

        if let Some(answer) = explicit_common_answer(field, answers, false) {
            suggestions.push(suggestion(
                field,
                &answer.answer,
                0.92,
                "common_answer",
                safe_stage,
                "matched reusable saved answer",
                false,
            ));
            continue;
        }

        if let Some((value, confidence, reason)) = profile_answer(field, profile) {
            suggestions.push(suggestion(
                field, &value, confidence, "profile", safe_stage, reason, false,
            ));
            continue;
        }

        if let Some((value, confidence, reason)) = evidence_answer(field, context) {
            suggestions.push(suggestion(
                field,
                &value,
                confidence,
                "selected_resume_evidence",
                safe_stage,
                reason,
                false,
            ));
        } else {
            skipped.push(FormFillSkippedField {
                field_key: field.field_key.clone(),
                reason: "no_confident_mapping".to_string(),
                sensitive: false,
            });
        }
    }

    FormFillDraftResponse {
        automation_stage: safe_stage,
        suggestions,
        skipped,
        policy:
            "stage_1_review_before_fill_default; stage_2_and_3_submit_behaviors_are_not_enabled"
                .to_string(),
    }
}

pub fn is_file_upload_field(field: &FormFieldDescriptor) -> bool {
    normalize_key(&field.input_type) == "file"
        || contains_any(
            &normalized_field_text(field),
            &["resume upload", "cv upload"],
        )
}

pub fn is_sensitive_field(field: &FormFieldDescriptor) -> bool {
    let haystack = normalized_field_text(field);
    SENSITIVE_TERMS.iter().any(|term| haystack.contains(term))
}

fn explicit_common_answer<'a>(
    field: &FormFieldDescriptor,
    answers: &'a [CommonAnswerRecord],
    sensitive_only: bool,
) -> Option<&'a CommonAnswerRecord> {
    let field_key = normalize_key(&field.field_key);
    let label = normalize_key(&field.label);
    let name = normalize_key(&field.name);
    answers.iter().find(|answer| {
        (!sensitive_only || answer.is_sensitive)
            && [
                normalize_key(&answer.key),
                normalize_key(&answer.label),
                normalize_key(&answer.label).replace(' ', "_"),
            ]
            .iter()
            .any(|candidate| {
                !candidate.is_empty()
                    && (candidate == &field_key || candidate == &label || candidate == &name)
            })
    })
}

fn profile_answer(
    field: &FormFieldDescriptor,
    profile: &ProfileContact,
) -> Option<(String, f64, &'static str)> {
    let text = normalized_field_text(field);
    let full_name = profile.full_name.trim();
    let mut parts = full_name.split_whitespace().collect::<Vec<_>>();
    let first_name = parts.first().copied().unwrap_or(full_name);
    let last_name = parts.pop().unwrap_or(full_name);

    if contains_any(&text, &["email", "e-mail"]) {
        return Some((profile.email.clone(), 0.98, "matched email field"));
    }
    if contains_any(&text, &["phone", "mobile", "telephone"]) {
        return profile
            .phone
            .as_ref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| (v.clone(), 0.96, "matched phone field"));
    }
    if contains_any(&text, &["linkedin", "linked in"]) {
        return profile
            .linkedin
            .as_ref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| (v.clone(), 0.95, "matched linkedin field"));
    }
    if contains_any(&text, &["github", "portfolio", "website"]) {
        return profile
            .github
            .as_ref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| (v.clone(), 0.9, "matched profile link field"));
    }
    if contains_any(&text, &["first name", "firstname", "given name"]) {
        return Some((first_name.to_string(), 0.95, "matched first name field"));
    }
    if contains_any(&text, &["last name", "lastname", "family name", "surname"]) {
        return Some((last_name.to_string(), 0.95, "matched last name field"));
    }
    if contains_any(&text, &["full name", "your name", "name"]) {
        return Some((full_name.to_string(), 0.9, "matched name field"));
    }

    None
}

fn evidence_answer(
    field: &FormFieldDescriptor,
    context: EvidenceFillContext<'_>,
) -> Option<(String, f64, &'static str)> {
    let text = normalized_field_text(field);
    let evidence = meaningful_evidence(context.selected_evidence);
    if evidence.is_empty() {
        return None;
    }

    if contains_any(
        &text,
        &[
            "summary",
            "profile summary",
            "professional summary",
            "about you",
            "bio",
            "introduction",
        ],
    ) {
        return Some((
            build_summary_answer(&evidence),
            0.86,
            "matched summary field from selected resume evidence",
        ));
    }

    if contains_any(
        &text,
        &[
            "why",
            "fit",
            "interest",
            "motivation",
            "cover letter",
            "why do you want",
        ],
    ) {
        return Some((
            build_fit_answer(&evidence, context),
            0.84,
            "matched fit/motivation field from selected resume evidence",
        ));
    }

    if contains_any(
        &text,
        &[
            "skill",
            "skills",
            "technology",
            "technologies",
            "tech stack",
            "tools",
        ],
    ) {
        let value = build_skills_answer(&evidence);
        if !value.trim().is_empty() {
            return Some((
                value,
                0.9,
                "matched skills field from selected resume evidence",
            ));
        }
    }

    if contains_any(
        &text,
        &[
            "experience",
            "project",
            "achievement",
            "accomplishment",
            "work history",
        ],
    ) {
        return Some((
            build_experience_answer(&evidence),
            0.85,
            "matched experience field from selected resume evidence",
        ));
    }

    None
}

fn meaningful_evidence(evidence: &[SelectedEvidence]) -> Vec<&SelectedEvidence> {
    evidence
        .iter()
        .filter(|item| !item.body.trim().is_empty())
        .take(6)
        .collect()
}

fn build_summary_answer(evidence: &[&SelectedEvidence]) -> String {
    let skills = evidence_tags(evidence, 6);
    let highlights = evidence
        .iter()
        .take(3)
        .map(|item| concise_evidence_phrase(item))
        .collect::<Vec<_>>()
        .join("; ");
    if skills.is_empty() {
        format!("I bring relevant engineering experience, including {highlights}.")
    } else {
        format!(
            "I bring experience across {}. Selected evidence includes {highlights}.",
            skills.join(", ")
        )
    }
}

fn build_fit_answer(evidence: &[&SelectedEvidence], context: EvidenceFillContext<'_>) -> String {
    let title = context
        .page_title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("this role");
    let jd_focus = extract_job_focus(context.job_text);
    let highlights = evidence
        .iter()
        .take(3)
        .map(|item| concise_evidence_phrase(item))
        .collect::<Vec<_>>()
        .join("; ");

    if jd_focus.is_empty() {
        format!(
            "I am interested in {title} because my selected experience is directly relevant: {highlights}."
        )
    } else {
        format!(
            "I am interested in {title} because it emphasizes {jd_focus}, which matches my selected experience: {highlights}."
        )
    }
}

fn build_skills_answer(evidence: &[&SelectedEvidence]) -> String {
    evidence_tags(evidence, 12).join(", ")
}

fn build_experience_answer(evidence: &[&SelectedEvidence]) -> String {
    evidence
        .iter()
        .take(4)
        .map(|item| format!("{}: {}", item.title, trim_to_words(&item.body, 28)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn evidence_tags(evidence: &[&SelectedEvidence], limit: usize) -> Vec<String> {
    let mut tags = Vec::new();
    for item in evidence {
        for tag in &item.tags {
            let normalized = tag.trim();
            if normalized.is_empty()
                || normalized.eq_ignore_ascii_case("skill")
                || tags.iter().any(|existing: &String| existing == normalized)
            {
                continue;
            }
            tags.push(normalized.to_string());
            if tags.len() >= limit {
                return tags;
            }
        }
    }
    tags
}

fn concise_evidence_phrase(item: &SelectedEvidence) -> String {
    format!("{} ({})", item.title, trim_to_words(&item.body, 18))
}

fn extract_job_focus(job_text: &str) -> String {
    let normalized = normalize_key(job_text);
    let focus_terms = [
        "rust",
        "backend",
        "distributed",
        "api",
        "postgresql",
        "redis",
        "react",
        "typescript",
        "machine learning",
        "ml",
        "data",
        "infrastructure",
        "devops",
    ];
    focus_terms
        .iter()
        .filter(|term| normalized.contains(**term))
        .take(4)
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

fn trim_to_words(value: &str, max_words: usize) -> String {
    let words = value.split_whitespace().collect::<Vec<_>>();
    if words.len() <= max_words {
        return value.trim().to_string();
    }
    format!("{}…", words[..max_words].join(" "))
}

fn suggestion(
    field: &FormFieldDescriptor,
    value: &str,
    confidence: f64,
    source: &str,
    automation_stage: i32,
    reason: &str,
    sensitive: bool,
) -> FormFillSuggestion {
    FormFillSuggestion {
        field_key: field.field_key.clone(),
        value: value.to_string(),
        confidence,
        source: source.to_string(),
        requires_review: automation_stage <= 1,
        reason: reason.to_string(),
        sensitive,
    }
}

fn normalized_field_text(field: &FormFieldDescriptor) -> String {
    normalize_key(&format!(
        "{} {} {} {} {}",
        field.field_key,
        field.label,
        field.name,
        field.input_type,
        field.autocomplete.clone().unwrap_or_default()
    ))
}

fn normalize_key(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn contains_any(text: &str, terms: &[&str]) -> bool {
    terms.iter().any(|term| text.contains(term))
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use uuid::Uuid;

    use super::*;

    fn profile() -> ProfileContact {
        ProfileContact {
            full_name: "Alex Morgan".to_string(),
            preferred_name: Some("Alex".to_string()),
            email: "ryan@example.com".to_string(),
            phone: Some("+1 555 0100".to_string()),
            linkedin: Some("https://linkedin.example/ryan".to_string()),
            github: Some("https://github.example/ryan".to_string()),
        }
    }

    fn field(key: &str, label: &str) -> FormFieldDescriptor {
        FormFieldDescriptor {
            field_key: key.to_string(),
            label: label.to_string(),
            name: key.to_string(),
            input_type: "text".to_string(),
            autocomplete: None,
            options: vec![],
            current_value: None,
        }
    }

    #[test]
    fn maps_basic_contact_fields() {
        let draft = draft_form_fill(1, &[field("email", "Email")], &profile(), &[]);
        assert_eq!(draft.suggestions.len(), 1);
        assert_eq!(draft.suggestions[0].value, "ryan@example.com");
        assert!(draft.suggestions[0].requires_review);
    }

    #[test]
    fn skips_sensitive_without_explicit_answer() {
        let draft = draft_form_fill(
            1,
            &[field("visa", "Need visa sponsorship?")],
            &profile(),
            &[],
        );
        assert!(draft.suggestions.is_empty());
        assert_eq!(
            draft.skipped[0].reason,
            "sensitive_requires_explicit_answer"
        );
    }

    #[test]
    fn fills_sensitive_only_from_explicit_answer() {
        let answers = vec![CommonAnswerRecord {
            id: Uuid::new_v4(),
            key: "visa".to_string(),
            label: "Need visa sponsorship?".to_string(),
            answer: "No".to_string(),
            is_sensitive: true,
            tags: vec![],
            updated_at: Utc::now(),
        }];
        let draft = draft_form_fill(
            1,
            &[field("visa", "Need visa sponsorship?")],
            &profile(),
            &answers,
        );
        assert_eq!(draft.suggestions[0].value, "No");
        assert!(draft.suggestions[0].sensitive);
    }

    #[test]
    fn selected_evidence_drives_summary_skills_and_fit_fields() {
        let evidence = vec![
            SelectedEvidence {
                profile_item_id: Uuid::new_v4(),
                item_type: "project".to_string(),
                title: "Distributed Key-Value Storage".to_string(),
                body: "Implemented dynamic sharding, load balancing, and Raft-based fault tolerance in Go.".to_string(),
                tags: vec!["distributed".to_string(), "go".to_string(), "backend".to_string()],
                score: 9.1,
                reason_codes: vec!["keyword_overlap".to_string()],
            },
            SelectedEvidence {
                profile_item_id: Uuid::new_v4(),
                item_type: "experience".to_string(),
                title: "Software Engineer Intern".to_string(),
                body: "Developed SaaS backend services with Spring Boot, Redis, MySQL, and Kafka.".to_string(),
                tags: vec!["backend".to_string(), "redis".to_string(), "java".to_string()],
                score: 8.4,
                reason_codes: vec!["preset_tag_match".to_string()],
            },
        ];
        let fields = [
            field("summary", "Professional summary"),
            field("skills", "Relevant skills"),
            field("why_fit", "Why are you a strong fit for this role?"),
        ];

        let draft = draft_form_fill_with_context(
            1,
            &fields,
            &profile(),
            &[],
            EvidenceFillContext {
                selected_evidence: &evidence,
                job_text: "Backend role focused on distributed systems and Redis.",
                page_title: Some("Backend Engineer"),
            },
        );

        assert_eq!(draft.suggestions.len(), 3);
        assert!(draft.suggestions[0]
            .value
            .contains("Distributed Key-Value Storage"));
        assert!(draft.suggestions[1].value.contains("distributed"));
        assert!(draft.suggestions[2].value.contains("Backend Engineer"));
    }

    #[test]
    fn file_upload_fields_are_manual_resume_uploads() {
        let mut upload = field("resume", "Resume upload");
        upload.input_type = "file".to_string();
        let draft = draft_form_fill(1, &[upload], &profile(), &[]);

        assert!(draft.suggestions.is_empty());
        assert_eq!(draft.skipped[0].reason, "manual_resume_upload_required");
        assert!(!draft.skipped[0].sensitive);
    }
}
