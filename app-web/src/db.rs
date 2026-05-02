use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration, Utc};
use profile_ingest::normalize_profile;
use serde_json::Value;
use sqlx::{types::Json, PgPool, Row};
use tailor_core::{
    ItemType, JobDescription, ProfileItem, SelectionDecision, SourceType, TailorPreset,
};
use uuid::Uuid;

use crate::{
    models::{
        ApplicationCreateRequest, ApplicationResponse, AuthUser, CommonAnswerRecord,
        CompanySourceRecord, CoverLetterResponse, DocumentRecord, JobPostingRecord, ListItemsQuery,
        ProfileContact, ResumeDetailResponse, ResumeFilterQuery, ResumeListItem, SelectionRow,
        UpsertCommonAnswerRequest, UpsertDocumentRequest, UpsertProfileItemRequest,
    },
    postings::{
        DiscoveredPosting, STATUS_DISCOVERED, STATUS_GENERATED, STATUS_INGESTED, STATUS_STALE,
    },
};

const OWNER_USER_ID: &str = "6f6448d5-1a9d-406e-9e71-90efd5bcf7fd";

pub fn owner_user_id() -> Uuid {
    Uuid::parse_str(OWNER_USER_ID).expect("invalid owner user id")
}

pub async fn migrate_and_seed(pool: &PgPool) -> Result<Uuid> {
    sqlx::migrate!("../migrations").run(pool).await?;

    let user_id = owner_user_id();
    sqlx::query(
        r#"
        INSERT INTO users (id, email, display_name)
        VALUES ($1, $2, $3)
        ON CONFLICT (id) DO NOTHING
        "#,
    )
    .bind(user_id)
    .bind("owner@local")
    .bind("Local Owner")
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO profiles (id, user_id, full_name, preferred_name, email)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (user_id) DO NOTHING
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind("Alex Morgan")
    .bind("Alex")
    .bind("alex@example.test")
    .execute(pool)
    .await?;

    Ok(user_id)
}

pub async fn create_user(
    pool: &PgPool,
    email: &str,
    display_name: &str,
    password_hash: Option<&str>,
) -> Result<AuthUser> {
    let id = Uuid::new_v4();
    let row = sqlx::query(
        r#"
        INSERT INTO users (id, email, display_name, password_hash, email_verified_at)
        VALUES ($1, $2, $3, $4, NOW())
        RETURNING id, email, display_name
        "#,
    )
    .bind(id)
    .bind(email)
    .bind(display_name)
    .bind(password_hash)
    .fetch_one(pool)
    .await?;

    ensure_profile_for_user(pool, id, display_name, email).await?;

    Ok(AuthUser {
        id: row.try_get("id")?,
        email: row.try_get("email")?,
        display_name: row.try_get("display_name")?,
    })
}

pub async fn ensure_profile_for_user(
    pool: &PgPool,
    user_id: Uuid,
    display_name: &str,
    email: &str,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO profiles (id, user_id, full_name, preferred_name, email)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (user_id) DO NOTHING
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(display_name)
    .bind(display_name)
    .bind(email)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn find_user_by_email(
    pool: &PgPool,
    email: &str,
) -> Result<Option<(AuthUser, Option<String>)>> {
    let row = sqlx::query(
        "SELECT id, email, display_name, password_hash FROM users WHERE lower(email) = lower($1)",
    )
    .bind(email)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|row| {
        let user = AuthUser {
            id: row.try_get("id").unwrap_or_default(),
            email: row.try_get("email").unwrap_or_default(),
            display_name: row.try_get("display_name").unwrap_or_default(),
        };
        let password_hash = row.try_get("password_hash").ok().flatten();
        (user, password_hash)
    }))
}

pub async fn get_user_by_id(pool: &PgPool, user_id: Uuid) -> Result<AuthUser> {
    let row = sqlx::query("SELECT id, email, display_name FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    Ok(AuthUser {
        id: row.try_get("id")?,
        email: row.try_get("email")?,
        display_name: row.try_get("display_name")?,
    })
}

pub async fn create_session(
    pool: &PgPool,
    user_id: Uuid,
    token_hash: &str,
    user_agent: Option<&str>,
    ttl_hours: i64,
) -> Result<DateTime<Utc>> {
    let expires_at = Utc::now() + Duration::hours(ttl_hours.max(1));
    sqlx::query(
        r#"
        INSERT INTO auth_sessions (id, user_id, token_hash, user_agent, expires_at)
        VALUES ($1, $2, $3, $4, $5)
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(token_hash)
    .bind(user_agent)
    .bind(expires_at)
    .execute(pool)
    .await?;
    Ok(expires_at)
}

pub async fn user_for_active_session(pool: &PgPool, token_hash: &str) -> Result<Option<AuthUser>> {
    let row = sqlx::query(
        r#"
        SELECT u.id, u.email, u.display_name
        FROM auth_sessions s
        JOIN users u ON u.id = s.user_id
        WHERE s.token_hash = $1
          AND s.revoked_at IS NULL
          AND s.expires_at > NOW()
        "#,
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|row| AuthUser {
        id: row.try_get("id").unwrap_or_default(),
        email: row.try_get("email").unwrap_or_default(),
        display_name: row.try_get("display_name").unwrap_or_default(),
    }))
}

pub async fn revoke_session(pool: &PgPool, token_hash: &str) -> Result<()> {
    sqlx::query("UPDATE auth_sessions SET revoked_at = NOW() WHERE token_hash = $1")
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn create_otp_code(
    pool: &PgPool,
    email: &str,
    code_hash: &str,
    ttl_minutes: i64,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO auth_otp_codes (id, email, code_hash, expires_at)
        VALUES ($1, lower($2), $3, $4)
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(email)
    .bind(code_hash)
    .bind(Utc::now() + Duration::minutes(ttl_minutes.max(1)))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn consume_otp_code(pool: &PgPool, email: &str, code_hash: &str) -> Result<bool> {
    let row = sqlx::query(
        r#"
        UPDATE auth_otp_codes
        SET consumed_at = NOW()
        WHERE id = (
            SELECT id FROM auth_otp_codes
            WHERE email = lower($1)
              AND code_hash = $2
              AND consumed_at IS NULL
              AND expires_at > NOW()
            ORDER BY created_at DESC
            LIMIT 1
        )
        RETURNING id
        "#,
    )
    .bind(email)
    .bind(code_hash)
    .fetch_optional(pool)
    .await?;
    Ok(row.is_some())
}

pub async fn import_profile(
    pool: &PgPool,
    user_id: Uuid,
    yaml: &str,
    notes_md: &str,
) -> Result<usize> {
    let ingested = normalize_profile(yaml, notes_md, user_id)?;

    sqlx::query(
        r#"
        UPDATE profiles
        SET full_name = $1,
            preferred_name = $2,
            email = $3,
            phone = $4,
            linkedin = $5,
            github = $6,
            updated_at = NOW()
        WHERE user_id = $7
        "#,
    )
    .bind(&ingested.profile.full_name)
    .bind(&ingested.profile.preferred_name)
    .bind(&ingested.profile.email)
    .bind(&ingested.profile.phone)
    .bind(&ingested.profile.linkedin)
    .bind(&ingested.profile.github)
    .bind(user_id)
    .execute(pool)
    .await?;

    sqlx::query("DELETE FROM profile_items WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await?;

    for item in &ingested.items {
        insert_profile_item(pool, item).await?;
    }
    if let Some(notes_item) = &ingested.notes_item {
        insert_profile_item(pool, notes_item).await?;
    }

    Ok(ingested.items.len() + usize::from(ingested.notes_item.is_some()))
}

pub async fn list_profile_items(
    pool: &PgPool,
    user_id: Uuid,
    query: &ListItemsQuery,
) -> Result<Vec<ProfileItem>> {
    let mut sql = "SELECT id, user_id, item_type, title, body_zh, body_en, evidence, impact_score, tags, date_range, priority FROM profile_items WHERE user_id = $1".to_string();
    if query.item_type.is_some() {
        sql.push_str(" AND item_type = $2");
    }
    sql.push_str(" ORDER BY priority ASC, updated_at DESC");

    let mut q = sqlx::query(&sql).bind(user_id);
    if let Some(item_type) = &query.item_type {
        q = q.bind(item_type);
    }

    let rows = q.fetch_all(pool).await?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let tags: Json<Vec<String>> = row.try_get("tags")?;
        let impact_score: f64 = row
            .try_get::<Option<f64>, _>("impact_score")?
            .unwrap_or(0.0);
        let item = ProfileItem {
            id: row.try_get("id")?,
            user_id: row.try_get("user_id")?,
            item_type: parse_item_type(row.try_get::<String, _>("item_type")?.as_str())?,
            title: row.try_get("title")?,
            body_zh: row.try_get("body_zh")?,
            body_en: row.try_get("body_en")?,
            evidence: row.try_get("evidence")?,
            impact_score,
            tags: tags.0,
            date_range: row.try_get("date_range")?,
            priority: row.try_get::<Option<i32>, _>("priority")?.unwrap_or(5),
        };
        items.push(item);
    }

    if let Some(tag) = &query.tag {
        items.retain(|x| x.tags.iter().any(|t| t.contains(tag)));
    }
    if let Some(strength) = query.strength {
        items.retain(|x| x.impact_score >= strength);
    }
    if let Some(lang) = &query.lang {
        if lang == "en" {
            items.retain(|x| !x.body_en.trim().is_empty() || !x.body_zh.trim().is_empty());
        }
        if lang == "zh" {
            items.retain(|x| !x.body_zh.trim().is_empty() || !x.body_en.trim().is_empty());
        }
    }

    Ok(items)
}

pub async fn upsert_profile_item(
    pool: &PgPool,
    user_id: Uuid,
    request: &UpsertProfileItemRequest,
) -> Result<ProfileItem> {
    let id = request.id.unwrap_or_else(Uuid::new_v4);

    sqlx::query(
        r#"
        INSERT INTO profile_items (
            id, user_id, item_type, title, body_zh, body_en, evidence, impact_score, tags, date_range, priority
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
        ON CONFLICT (id)
        DO UPDATE SET
            item_type = EXCLUDED.item_type,
            title = EXCLUDED.title,
            body_zh = EXCLUDED.body_zh,
            body_en = EXCLUDED.body_en,
            evidence = EXCLUDED.evidence,
            impact_score = EXCLUDED.impact_score,
            tags = EXCLUDED.tags,
            date_range = EXCLUDED.date_range,
            priority = EXCLUDED.priority,
            updated_at = NOW()
        "#,
    )
    .bind(id)
    .bind(user_id)
    .bind(item_type_to_db(&request.item_type))
    .bind(&request.title)
    .bind(&request.body_zh)
    .bind(&request.body_en)
    .bind(&request.evidence)
    .bind(request.impact_score)
    .bind(Json(request.tags.clone()))
    .bind(&request.date_range)
    .bind(request.priority)
    .execute(pool)
    .await?;

    Ok(ProfileItem {
        id,
        user_id,
        item_type: request.item_type.clone(),
        title: request.title.clone(),
        body_zh: request.body_zh.clone(),
        body_en: request.body_en.clone(),
        evidence: request.evidence.clone(),
        impact_score: request.impact_score,
        tags: request.tags.clone(),
        date_range: request.date_range.clone(),
        priority: request.priority,
    })
}

async fn insert_profile_item(pool: &PgPool, item: &ProfileItem) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO profile_items (
            id, user_id, item_type, title, body_zh, body_en, evidence, impact_score, tags, date_range, priority
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
        "#,
    )
    .bind(item.id)
    .bind(item.user_id)
    .bind(item_type_to_db(&item.item_type))
    .bind(&item.title)
    .bind(&item.body_zh)
    .bind(&item.body_en)
    .bind(&item.evidence)
    .bind(item.impact_score)
    .bind(Json(item.tags.clone()))
    .bind(&item.date_range)
    .bind(item.priority)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn insert_job_description(pool: &PgPool, job: &JobDescription) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO job_descriptions (
            id, user_id, source_type, raw_text, normalized_text, language, keywords, must_haves
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
        "#,
    )
    .bind(job.id)
    .bind(job.user_id)
    .bind(source_type_to_db(&job.source_type))
    .bind(&job.raw_text)
    .bind(&job.normalized_text)
    .bind(&job.language)
    .bind(Json(job.keywords.clone()))
    .bind(Json(job.must_haves.clone()))
    .execute(pool)
    .await?;

    sqlx::query("DELETE FROM job_keywords WHERE job_id = $1")
        .bind(job.id)
        .execute(pool)
        .await?;
    for keyword in &job.keywords {
        sqlx::query("INSERT INTO job_keywords (id, job_id, keyword) VALUES ($1,$2,$3)")
            .bind(Uuid::new_v4())
            .bind(job.id)
            .bind(keyword)
            .execute(pool)
            .await?;
    }

    Ok(())
}

pub async fn get_job_description(
    pool: &PgPool,
    user_id: Uuid,
    job_id: Uuid,
) -> Result<JobDescription> {
    let row = sqlx::query(
        "SELECT id, user_id, source_type, raw_text, normalized_text, language, keywords, must_haves FROM job_descriptions WHERE id = $1 AND user_id = $2",
    )
    .bind(job_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?;

    Ok(JobDescription {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        source_type: parse_source_type(row.try_get::<String, _>("source_type")?.as_str())?,
        raw_text: row.try_get("raw_text")?,
        normalized_text: row.try_get("normalized_text")?,
        language: row.try_get("language")?,
        keywords: row.try_get::<Json<Vec<String>>, _>("keywords")?.0,
        must_haves: row.try_get::<Json<Vec<String>>, _>("must_haves")?.0,
    })
}

pub async fn upsert_company_source(
    pool: &PgPool,
    user_id: Uuid,
    company: &str,
    source_url: &str,
    canonical_source_url: &str,
    adapter: &str,
) -> Result<CompanySourceRecord> {
    let row = sqlx::query(
        r#"
        INSERT INTO company_sources (
            id, user_id, company, source_url, canonical_source_url, adapter
        ) VALUES ($1,$2,$3,$4,$5,$6)
        ON CONFLICT (user_id, canonical_source_url)
        DO UPDATE SET
            company = EXCLUDED.company,
            source_url = EXCLUDED.source_url,
            adapter = EXCLUDED.adapter,
            updated_at = NOW()
        RETURNING
            id, company, source_url, canonical_source_url, adapter,
            last_synced_at, last_success_at, created_at, updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(company.trim())
    .bind(source_url.trim())
    .bind(canonical_source_url)
    .bind(adapter)
    .fetch_one(pool)
    .await?;

    company_source_from_row(row)
}

pub async fn mark_company_source_sync_success(
    pool: &PgPool,
    user_id: Uuid,
    source_id: Uuid,
) -> Result<CompanySourceRecord> {
    let row = sqlx::query(
        r#"
        UPDATE company_sources
        SET last_synced_at = NOW(), last_success_at = NOW(), updated_at = NOW()
        WHERE id = $1 AND user_id = $2
        RETURNING
            id, company, source_url, canonical_source_url, adapter,
            last_synced_at, last_success_at, created_at, updated_at
        "#,
    )
    .bind(source_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?;

    company_source_from_row(row)
}

pub async fn upsert_job_posting(
    pool: &PgPool,
    user_id: Uuid,
    source_id: Uuid,
    posting: &DiscoveredPosting,
) -> Result<JobPostingRecord> {
    let row = sqlx::query(
        r#"
        INSERT INTO job_postings (
            id, user_id, source_id, company, title, source_url, apply_url,
            canonical_apply_url, adapter, status, last_seen_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,NOW())
        ON CONFLICT (user_id, canonical_apply_url)
        DO UPDATE SET
            source_id = EXCLUDED.source_id,
            company = EXCLUDED.company,
            title = EXCLUDED.title,
            source_url = EXCLUDED.source_url,
            apply_url = EXCLUDED.apply_url,
            adapter = EXCLUDED.adapter,
            status = CASE
                WHEN job_postings.status = $11 THEN $10
                ELSE job_postings.status
            END,
            last_seen_at = NOW(),
            updated_at = NOW()
        RETURNING
            id, company, title, source_url, apply_url, adapter, status,
            job_id, last_seen_at, created_at, updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(source_id)
    .bind(posting.company.trim())
    .bind(posting.title.trim())
    .bind(posting.source_url.trim())
    .bind(posting.apply_url.trim())
    .bind(&posting.canonical_apply_url)
    .bind(posting.adapter.as_str())
    .bind(STATUS_DISCOVERED)
    .bind(STATUS_STALE)
    .fetch_one(pool)
    .await?;

    job_posting_from_row(row)
}

pub async fn mark_missing_postings_stale(
    pool: &PgPool,
    user_id: Uuid,
    source_id: Uuid,
    seen_canonical_urls: &[String],
) -> Result<u64> {
    if seen_canonical_urls.is_empty() {
        return Ok(0);
    }

    let result = sqlx::query(
        r#"
        UPDATE job_postings
        SET status = $4, updated_at = NOW()
        WHERE user_id = $1
          AND source_id = $2
          AND NOT (canonical_apply_url = ANY($3))
        "#,
    )
    .bind(user_id)
    .bind(source_id)
    .bind(seen_canonical_urls.to_vec())
    .bind(STATUS_STALE)
    .execute(pool)
    .await?;

    Ok(result.rows_affected())
}

pub async fn list_job_postings(pool: &PgPool, user_id: Uuid) -> Result<Vec<JobPostingRecord>> {
    let rows = sqlx::query(
        r#"
        SELECT
            id, company, title, source_url, apply_url, adapter, status,
            job_id, last_seen_at, created_at, updated_at
        FROM job_postings
        WHERE user_id = $1
        ORDER BY updated_at DESC, created_at DESC
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(job_posting_from_row).collect()
}

pub async fn get_job_posting(
    pool: &PgPool,
    user_id: Uuid,
    posting_id: Uuid,
) -> Result<JobPostingRecord> {
    let row = sqlx::query(
        r#"
        SELECT
            id, company, title, source_url, apply_url, adapter, status,
            job_id, last_seen_at, created_at, updated_at
        FROM job_postings
        WHERE id = $1 AND user_id = $2
        "#,
    )
    .bind(posting_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| anyhow!("posting not found"))?;

    job_posting_from_row(row)
}

pub async fn update_job_posting_job(
    pool: &PgPool,
    user_id: Uuid,
    posting_id: Uuid,
    job_id: Uuid,
    status: &str,
) -> Result<JobPostingRecord> {
    let row = sqlx::query(
        r#"
        UPDATE job_postings
        SET
            job_id = $3,
            status = CASE
                WHEN status = $5 AND $4 = $6 THEN status
                ELSE $4
            END,
            updated_at = NOW()
        WHERE id = $1 AND user_id = $2
        RETURNING
            id, company, title, source_url, apply_url, adapter, status,
            job_id, last_seen_at, created_at, updated_at
        "#,
    )
    .bind(posting_id)
    .bind(user_id)
    .bind(job_id)
    .bind(status)
    .bind(STATUS_GENERATED)
    .bind(STATUS_INGESTED)
    .fetch_one(pool)
    .await?;

    job_posting_from_row(row)
}

fn company_source_from_row(row: sqlx::postgres::PgRow) -> Result<CompanySourceRecord> {
    Ok(CompanySourceRecord {
        id: row.try_get("id")?,
        company: row.try_get("company")?,
        source_url: row.try_get("source_url")?,
        canonical_source_url: row.try_get("canonical_source_url")?,
        adapter: row.try_get("adapter")?,
        last_synced_at: row.try_get("last_synced_at")?,
        last_success_at: row.try_get("last_success_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn job_posting_from_row(row: sqlx::postgres::PgRow) -> Result<JobPostingRecord> {
    Ok(JobPostingRecord {
        id: row.try_get("id")?,
        company: row.try_get("company")?,
        title: row.try_get("title")?,
        source_url: row.try_get("source_url")?,
        apply_url: row.try_get("apply_url")?,
        adapter: row.try_get("adapter")?,
        status: row.try_get("status")?,
        job_id: row.try_get("job_id")?,
        last_seen_at: row.try_get("last_seen_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub async fn profile_item_count(pool: &PgPool, user_id: Uuid) -> Result<i64> {
    let row = sqlx::query("SELECT COUNT(*) AS count FROM profile_items WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    Ok(row.try_get::<i64, _>("count")?)
}

pub async fn recent_resumes(
    pool: &PgPool,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<ResumeListItem>> {
    let rows = sqlx::query(
        "SELECT id, preset, status, created_at FROM resume_snapshots WHERE user_id = $1 ORDER BY created_at DESC LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(ResumeListItem {
            id: row.try_get("id")?,
            preset: row.try_get("preset")?,
            status: row.try_get("status")?,
            created_at: row.try_get::<DateTime<Utc>, _>("created_at")?,
        });
    }
    Ok(out)
}

pub async fn create_tailor_run(
    pool: &PgPool,
    user_id: Uuid,
    job_id: Uuid,
    preset: TailorPreset,
) -> Result<Uuid> {
    let run_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO tailor_runs (id, user_id, job_id, preset, status) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(run_id)
    .bind(user_id)
    .bind(job_id)
    .bind(preset.display_name())
    .bind("completed")
    .execute(pool)
    .await?;
    Ok(run_id)
}

pub async fn insert_run_selections(
    pool: &PgPool,
    run_id: Uuid,
    selections: &[SelectionDecision],
) -> Result<()> {
    for s in selections {
        sqlx::query(
            "INSERT INTO run_selections (id, run_id, profile_item_id, score, reason_codes, locked_by_user) VALUES ($1,$2,$3,$4,$5,$6)",
        )
        .bind(Uuid::new_v4())
        .bind(run_id)
        .bind(s.profile_item_id)
        .bind(s.score)
        .bind(Json(s.reason_codes.clone()))
        .bind(s.locked_by_user)
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub async fn insert_resume_snapshot(pool: &PgPool, input: SnapshotInsert<'_>) -> Result<Uuid> {
    let snapshot_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO resume_snapshots (
            id, user_id, job_id, run_id, preset, latex_zh, latex_en, json_payload, status
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
        "#,
    )
    .bind(snapshot_id)
    .bind(input.user_id)
    .bind(input.job_id)
    .bind(input.run_id)
    .bind(input.preset.display_name())
    .bind(input.latex_zh)
    .bind(input.latex_en)
    .bind(Json(input.payload.clone()))
    .bind("ready")
    .execute(pool)
    .await?;

    Ok(snapshot_id)
}

pub struct SnapshotInsert<'a> {
    pub user_id: Uuid,
    pub job_id: Uuid,
    pub run_id: Uuid,
    pub preset: TailorPreset,
    pub latex_zh: &'a str,
    pub latex_en: &'a str,
    pub payload: &'a Value,
}

pub async fn list_resumes(
    pool: &PgPool,
    user_id: Uuid,
    query: &ResumeFilterQuery,
) -> Result<Vec<ResumeListItem>> {
    let rows = sqlx::query(
        "SELECT id, preset, status, created_at FROM resume_snapshots WHERE user_id = $1 ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(ResumeListItem {
            id: row.try_get("id")?,
            preset: row.try_get("preset")?,
            status: row.try_get("status")?,
            created_at: row.try_get::<DateTime<Utc>, _>("created_at")?,
        });
    }

    if let Some(preset) = &query.preset {
        out.retain(|x| x.preset.to_lowercase().contains(&preset.to_lowercase()));
    }

    if query.keyword.is_some() || query.language.is_some() || query.company.is_some() {
        // Placeholder for richer full-text metadata filters.
    }

    Ok(out)
}

pub async fn get_resume_detail(
    pool: &PgPool,
    user_id: Uuid,
    snapshot_id: Uuid,
) -> Result<ResumeDetailResponse> {
    let row = sqlx::query(
        "SELECT id, run_id, preset, status, created_at, latex_zh, latex_en, json_payload FROM resume_snapshots WHERE id = $1 AND user_id = $2",
    )
    .bind(snapshot_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?;

    let run_id: Uuid = row.try_get("run_id")?;
    let payload: Json<Value> = row.try_get("json_payload")?;

    let sel_rows = sqlx::query(
        "SELECT profile_item_id, score, reason_codes, locked_by_user FROM run_selections WHERE run_id = $1 ORDER BY score DESC",
    )
    .bind(run_id)
    .fetch_all(pool)
    .await?;

    let selections = sel_rows
        .into_iter()
        .map(|r| SelectionRow {
            profile_item_id: r.try_get("profile_item_id").unwrap_or_default(),
            score: r.try_get("score").unwrap_or(0.0),
            reason_codes: r
                .try_get::<Json<Vec<String>>, _>("reason_codes")
                .map(|j| j.0)
                .unwrap_or_default(),
            locked_by_user: r.try_get("locked_by_user").unwrap_or(false),
        })
        .collect();

    Ok(ResumeDetailResponse {
        snapshot: ResumeListItem {
            id: row.try_get("id")?,
            preset: row.try_get("preset")?,
            status: row.try_get("status")?,
            created_at: row.try_get("created_at")?,
        },
        latex_zh: row.try_get("latex_zh")?,
        latex_en: row.try_get("latex_en")?,
        payload: payload.0,
        selections,
    })
}

pub async fn update_selection_lock(
    pool: &PgPool,
    user_id: Uuid,
    snapshot_id: Uuid,
    profile_item_id: Uuid,
    locked_by_user: bool,
) -> Result<()> {
    let run_id_row =
        sqlx::query("SELECT run_id FROM resume_snapshots WHERE id = $1 AND user_id = $2")
            .bind(snapshot_id)
            .bind(user_id)
            .fetch_one(pool)
            .await?;
    let run_id: Uuid = run_id_row.try_get("run_id")?;

    sqlx::query(
        "UPDATE run_selections SET locked_by_user = $1, updated_at = NOW() WHERE run_id = $2 AND profile_item_id = $3",
    )
    .bind(locked_by_user)
    .bind(run_id)
    .bind(profile_item_id)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn get_snapshot_payload(
    pool: &PgPool,
    user_id: Uuid,
    snapshot_id: Uuid,
) -> Result<Value> {
    let row =
        sqlx::query("SELECT json_payload FROM resume_snapshots WHERE id = $1 AND user_id = $2")
            .bind(snapshot_id)
            .bind(user_id)
            .fetch_one(pool)
            .await?;
    let payload: Json<Value> = row.try_get("json_payload")?;
    Ok(payload.0)
}

pub async fn get_snapshot_latex_en(
    pool: &PgPool,
    user_id: Uuid,
    snapshot_id: Uuid,
) -> Result<String> {
    let row = sqlx::query("SELECT latex_en FROM resume_snapshots WHERE id = $1 AND user_id = $2")
        .bind(snapshot_id)
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    Ok(row.try_get("latex_en")?)
}

pub async fn insert_export_artifact(
    pool: &PgPool,
    user_id: Uuid,
    snapshot_id: Uuid,
    format: &str,
    path: &str,
    size_bytes: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO exports (id, user_id, snapshot_id, format, path, checksum, size_bytes) VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(snapshot_id)
    .bind(format)
    .bind(path)
    .bind("")
    .bind(size_bytes)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_profile_items_for_user(pool: &PgPool, user_id: Uuid) -> Result<Vec<ProfileItem>> {
    list_profile_items(
        pool,
        user_id,
        &ListItemsQuery {
            item_type: None,
            lang: None,
            tag: None,
            strength: None,
        },
    )
    .await
}

pub async fn get_profile_contact(pool: &PgPool, user_id: Uuid) -> Result<ProfileContact> {
    let row = sqlx::query(
        "SELECT full_name, preferred_name, email, phone, linkedin, github FROM profiles WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(ProfileContact {
        full_name: row.try_get("full_name")?,
        preferred_name: row.try_get("preferred_name")?,
        email: row.try_get("email")?,
        phone: row.try_get("phone")?,
        linkedin: row.try_get("linkedin")?,
        github: row.try_get("github")?,
    })
}

pub async fn list_common_answers(pool: &PgPool, user_id: Uuid) -> Result<Vec<CommonAnswerRecord>> {
    let rows = sqlx::query(
        r#"
        SELECT id, answer_key, label, answer, is_sensitive, tags, updated_at
        FROM common_answers
        WHERE user_id = $1
        ORDER BY updated_at DESC
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|row| {
            let tags: Json<Vec<String>> = row.try_get("tags")?;
            Ok(CommonAnswerRecord {
                id: row.try_get("id")?,
                key: row.try_get("answer_key")?,
                label: row.try_get("label")?,
                answer: row.try_get("answer")?,
                is_sensitive: row.try_get("is_sensitive")?,
                tags: tags.0,
                updated_at: row.try_get("updated_at")?,
            })
        })
        .collect()
}

pub async fn upsert_common_answer(
    pool: &PgPool,
    user_id: Uuid,
    request: &UpsertCommonAnswerRequest,
) -> Result<CommonAnswerRecord> {
    let id = request.id.unwrap_or_else(Uuid::new_v4);
    let key = normalize_storage_key(&request.key);
    let row = sqlx::query(
        r#"
        INSERT INTO common_answers (id, user_id, answer_key, label, answer, is_sensitive, tags)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        ON CONFLICT (user_id, answer_key)
        DO UPDATE SET
            label = EXCLUDED.label,
            answer = EXCLUDED.answer,
            is_sensitive = EXCLUDED.is_sensitive,
            tags = EXCLUDED.tags,
            updated_at = NOW()
        RETURNING id, answer_key, label, answer, is_sensitive, tags, updated_at
        "#,
    )
    .bind(id)
    .bind(user_id)
    .bind(&key)
    .bind(request.label.trim())
    .bind(request.answer.trim())
    .bind(request.is_sensitive)
    .bind(Json(request.tags.clone()))
    .fetch_one(pool)
    .await?;

    let tags: Json<Vec<String>> = row.try_get("tags")?;
    Ok(CommonAnswerRecord {
        id: row.try_get("id")?,
        key: row.try_get("answer_key")?,
        label: row.try_get("label")?,
        answer: row.try_get("answer")?,
        is_sensitive: row.try_get("is_sensitive")?,
        tags: tags.0,
        updated_at: row.try_get("updated_at")?,
    })
}

pub async fn list_documents(pool: &PgPool, user_id: Uuid) -> Result<Vec<DocumentRecord>> {
    let rows = sqlx::query(
        r#"
        SELECT id, kind, name, url, path, mime_type, size_bytes, updated_at
        FROM documents
        WHERE user_id = $1
        ORDER BY updated_at DESC
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|row| {
            Ok(DocumentRecord {
                id: row.try_get("id")?,
                kind: row.try_get("kind")?,
                name: row.try_get("name")?,
                url: row.try_get("url")?,
                path: row.try_get("path")?,
                mime_type: row.try_get("mime_type")?,
                size_bytes: row.try_get("size_bytes")?,
                updated_at: row.try_get("updated_at")?,
            })
        })
        .collect()
}

pub async fn upsert_document(
    pool: &PgPool,
    user_id: Uuid,
    request: &UpsertDocumentRequest,
) -> Result<DocumentRecord> {
    let id = request.id.unwrap_or_else(Uuid::new_v4);
    let row = sqlx::query(
        r#"
        INSERT INTO documents (id, user_id, kind, name, url, path, mime_type, size_bytes)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        ON CONFLICT (id)
        DO UPDATE SET
            kind = EXCLUDED.kind,
            name = EXCLUDED.name,
            url = EXCLUDED.url,
            path = EXCLUDED.path,
            mime_type = EXCLUDED.mime_type,
            size_bytes = EXCLUDED.size_bytes,
            updated_at = NOW()
        WHERE documents.user_id = EXCLUDED.user_id
        RETURNING id, kind, name, url, path, mime_type, size_bytes, updated_at
        "#,
    )
    .bind(id)
    .bind(user_id)
    .bind(request.kind.trim())
    .bind(request.name.trim())
    .bind(&request.url)
    .bind(&request.path)
    .bind(&request.mime_type)
    .bind(request.size_bytes)
    .fetch_one(pool)
    .await?;

    Ok(DocumentRecord {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        name: row.try_get("name")?,
        url: row.try_get("url")?,
        path: row.try_get("path")?,
        mime_type: row.try_get("mime_type")?,
        size_bytes: row.try_get("size_bytes")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub async fn insert_cover_letter(
    pool: &PgPool,
    user_id: Uuid,
    job_id: Option<Uuid>,
    company: &str,
    role: &str,
    body: &str,
) -> Result<CoverLetterResponse> {
    let row = sqlx::query(
        r#"
        INSERT INTO cover_letters (id, user_id, job_id, company, role, body, status)
        VALUES ($1, $2, $3, $4, $5, $6, 'ready')
        RETURNING id, company, role, body, status, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(job_id)
    .bind(company)
    .bind(role)
    .bind(body)
    .fetch_one(pool)
    .await?;

    Ok(CoverLetterResponse {
        id: row.try_get("id")?,
        company: row.try_get("company")?,
        role: row.try_get("role")?,
        body: row.try_get("body")?,
        status: row.try_get("status")?,
        created_at: row.try_get("created_at")?,
    })
}

pub async fn insert_application(
    pool: &PgPool,
    user_id: Uuid,
    request: &ApplicationCreateRequest,
) -> Result<ApplicationResponse> {
    let row = sqlx::query(
        r#"
        INSERT INTO applications (
            id, user_id, job_id, snapshot_id, cover_letter_id, company, role, job_url, status, notes
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
        RETURNING id, company, role, job_url, status, notes, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(request.job_id)
    .bind(request.snapshot_id)
    .bind(request.cover_letter_id)
    .bind(request.company.trim())
    .bind(request.role.trim())
    .bind(&request.job_url)
    .bind(request.status.trim())
    .bind(&request.notes)
    .fetch_one(pool)
    .await?;

    Ok(ApplicationResponse {
        id: row.try_get("id")?,
        company: row.try_get("company")?,
        role: row.try_get("role")?,
        job_url: row.try_get("job_url")?,
        status: row.try_get("status")?,
        notes: row.try_get("notes")?,
        created_at: row.try_get("created_at")?,
    })
}

pub async fn insert_form_fill_event(
    pool: &PgPool,
    user_id: Uuid,
    page_url: &str,
    adapter: &str,
    automation_stage: i32,
    request_payload: &Value,
    draft_payload: &Value,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO form_fill_events (
            id, user_id, page_url, adapter, automation_stage, request_payload, draft_payload
        ) VALUES ($1,$2,$3,$4,$5,$6,$7)
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(page_url)
    .bind(adapter)
    .bind(automation_stage)
    .bind(Json(request_payload.clone()))
    .bind(Json(draft_payload.clone()))
    .execute(pool)
    .await?;
    Ok(())
}

fn normalize_storage_key(value: &str) -> String {
    value
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

fn item_type_to_db(item_type: &ItemType) -> &'static str {
    match item_type {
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

fn parse_item_type(value: &str) -> Result<ItemType> {
    match value {
        "summary" => Ok(ItemType::Summary),
        "education" => Ok(ItemType::Education),
        "experience" => Ok(ItemType::Experience),
        "project" => Ok(ItemType::Project),
        "award" => Ok(ItemType::Award),
        "skill" => Ok(ItemType::Skill),
        "certification" => Ok(ItemType::Certification),
        "note" => Ok(ItemType::Note),
        _ => Err(anyhow!("unknown item type: {value}")),
    }
}

fn source_type_to_db(source_type: &SourceType) -> &'static str {
    match source_type {
        SourceType::Text => "text",
        SourceType::File => "file",
        SourceType::Url => "url",
    }
}

fn parse_source_type(value: &str) -> Result<SourceType> {
    match value {
        "text" => Ok(SourceType::Text),
        "file" => Ok(SourceType::File),
        "url" => Ok(SourceType::Url),
        _ => Err(anyhow!("unknown source type: {value}")),
    }
}
