use app_web::ingest::{detect_language, extract_must_haves, extract_readable_text};

#[test]
fn parses_valid_fixture() {
    let html = std::fs::read_to_string("tests/fixtures/jd_valid.html").expect("fixture exists");
    let text = extract_readable_text(&html);
    assert!(text.contains("Backend Engineer"));
    let musts = extract_must_haves(&text);
    assert!(musts.iter().any(|k| k == "rust"));
}

#[test]
fn handles_malformed_fixture() {
    let html = std::fs::read_to_string("tests/fixtures/jd_malformed.html").expect("fixture exists");
    let text = extract_readable_text(&html);
    assert!(text.contains("ML Engineer"));
}

#[test]
fn detects_language_for_fixture() {
    assert_eq!(detect_language("必须熟悉后端开发"), "zh");
    assert_eq!(detect_language("Must be able to build APIs"), "en");
}
