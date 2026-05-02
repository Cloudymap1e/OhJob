# OhJob Architecture

## Components
- `app-web`: Axum server, Askama templates, HTMX-driven pages, API endpoints.
- `tailor-core`: ranking, presets, language fallback, one-page budget enforcement.
- `profile-ingest`: YAML + Markdown profile normalization.
- `exporter`: JSON/TEX/PDF export orchestration and tectonic integration.

## Data Flow
1. Import profile content from `seed/profile_master.yaml` and `seed/profile_notes.md`.
2. Resolve company-name inputs into verified careers/ATS source URLs through the shared ATS registry + Playwright company resolver sidecar.
3. Discover postings from official ATS pages and Indeed searches, then normalize/canonicalize posting URLs into the DB.
4. Ingest job descriptions via text/file/url into normalized DB records.
5. Run deterministic ranker and page-budget filter to pick profile items.
6. Optionally refine bullet text via OpenAI-compatible API.
7. Persist run selections and snapshot payload; export as JSON/TEX/PDF.
8. Baseline first version resume (`SWE General`) is generated from `seed/latex/first_swe_general.tex`.

## Storage
- PostgreSQL with auth-ready `user_id` fields across business tables.
- Artifact files stored under `artifacts/exports`.

## ATS Registry
- `support/ats_registry.json` is the single source of truth for supported ATS ids/labels, host matchers, example source URL patterns, and resolver slug/search templates.
- `support/live_validation_sources.json` is the separate source of truth for the opt-in live ATS corpus and expected dry-run hop hints.
- Backend routing, extension adapter detection, postings UI support matrix, and the Playwright company resolver all consume the ATS registry.
