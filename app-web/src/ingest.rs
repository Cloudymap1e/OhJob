use scraper::Html as HtmlDoc;
use tailor_core::extract_keywords;

pub fn extract_readable_text(html: &str) -> String {
    let doc = HtmlDoc::parse_document(html);
    if let Ok(selector) = scraper::Selector::parse("body") {
        let mut text = String::new();
        for element in doc.select(&selector) {
            text.push_str(&element.text().collect::<Vec<_>>().join(" "));
            text.push(' ');
        }
        let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !clean.is_empty() {
            return clean;
        }
    }

    html.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn extract_must_haves(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let normalized = line.to_lowercase();
        if normalized.contains("must")
            || normalized.contains("required")
            || normalized.contains("必要")
        {
            let keywords = extract_keywords(line, 4);
            out.extend(keywords);
        }
    }
    out.sort();
    out.dedup();
    out
}

pub fn detect_language(text: &str) -> &'static str {
    if text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
        "zh"
    } else {
        "en"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_text_from_html() {
        let html = r#"<html><body><h1>Backend Engineer</h1><p>Rust and PostgreSQL required</p></body></html>"#;
        let text = extract_readable_text(html);
        assert!(text.contains("Backend Engineer"));
        assert!(text.contains("PostgreSQL"));
    }

    #[test]
    fn detects_language() {
        assert_eq!(detect_language("需要熟悉后端开发"), "zh");
        assert_eq!(detect_language("Need backend engineer"), "en");
    }
}
