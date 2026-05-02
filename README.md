# OhJob

OhJob is a Rust-first resume tailoring and job application workflow app. It combines an Axum + Askama + HTMX web app, PostgreSQL persistence, deterministic resume evidence ranking, optional OpenAI-compatible refinement, Tectonic-based PDF export, job posting ingestion, and a Manifest V3 browser extension for review-first application autofill.

The repository is intentionally safe to publish: local personal profile seeds, deployment-machine notes, generated build output, browser captures, and runtime artifacts are excluded.

## Quick Start

1. Copy the example environment file and edit values for your machine:

```bash
cp .env.example .env
```

2. Start PostgreSQL and the app locally:

```bash
docker compose up --build
```

3. Create or log in to a local dev account for helper scripts:

```bash
export OHJOB_EMAIL=owner@local.dev
export OHJOB_PASSWORD=change-me-please
```

4. Import the generic sample profile:

```bash
./scripts/import_seed.sh
```

5. Generate the core tailored variants into the resume library:

```bash
./scripts/bootstrap_variants.sh
```

6. Open:

- Dashboard: `http://localhost:3000/`
- Profile: `http://localhost:3000/profile`
- Resume library: `http://localhost:3000/resumes`
- Postings: `http://localhost:3000/postings`

## API Highlights

- `POST /profile/import`
- `POST /auth/register`, `POST /auth/login`, `POST /auth/logout`, `GET /auth/me`
- `GET /profile/items`
- `POST /profile/items`
- `POST /jobs/ingest`
- `POST /jobs/ingest/batch`
- `POST /tailor/generate`
- `POST /tailor/generate/batch`
- `GET /api/postings`
- `GET /api/postings/support`
- `POST /api/postings/sync`
- `POST /resumes/:id/selection`
- `POST /resumes/:id/export`
- `GET /api/extension/context`
- `POST /api/application-drafts`
- `POST /api/form-fill/draft`
- `POST /api/cover-letters/generate`
- `POST /api/applications`
- `GET /healthz`

## Testing

```bash
cargo test --workspace
```

For integration tests with PostgreSQL endpoint checks, set `TEST_DATABASE_URL` to a reachable PostgreSQL instance.

Optional live ATS dry-run validation writes JSON and screenshots under `artifacts/validation/`:

```bash
export OHJOB_BACKEND_URL=http://localhost:3000
export OHJOB_EMAIL=owner@local.dev
export OHJOB_PASSWORD=change-me-please
node ./scripts/live_ats_validation.mjs
```

## Browser Extension

```bash
cd extension
npm install
npm run typecheck
npm test
npm run build
```

Load the `extension/` directory in `chrome://extensions` after building. The extension stores only the opaque session token in `chrome.storage.local`; the backend stores token hashes. Review-before-fill is the default, and the app never submits applications automatically.

## Job Finder

The Postings page supports ATS/source-page sync plus role/location aggregation. Supported adapters include Greenhouse, Lever, Ashby, Indeed, Workday, SmartRecruiters, iCIMS, Jobvite, Workable, Recruitee, Teamtailor, and Personio. The `/postings` page exposes the same machine-readable registry returned by `GET /api/postings/support`.

Install the Node crawler runtime on any machine that will run posting searches:

```bash
cd crawler
npm install
npx playwright install chromium
```

Useful env vars:

- `INDEED_CRAWLER_BIN=node`
- `INDEED_CRAWLER_SCRIPT=crawler/indeed_crawler.mjs`
- `INDEED_CRAWLER_TIMEOUT_SECONDS=180`
- `CAREERS_RESOLVER_BIN=node`
- `CAREERS_RESOLVER_SCRIPT=crawler/company_resolver.mjs`
- `CAREERS_RESOLVER_TIMEOUT_SECONDS=45`
- `INDEED_PROXY_URLS=http://proxy-a.example:8080,http://proxy-b.example:8080`
- `INDEED_PROXY_USERNAME`, `INDEED_PROXY_PASSWORD`
- `INDEED_STEALTH=true` for experimental browser-fingerprint hardening
- `INDEED_PAGE_GUARD=250` as a conservative pagination guard
