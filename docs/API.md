# API Reference (v1)

Most business endpoints require `Authorization: Bearer <token>`.

## Auth
- `POST /auth/register`
- `POST /auth/login`
- `POST /auth/logout`
- `POST /auth/request-code`
- `POST /auth/verify-code`
- `GET /auth/me`

## Profile
- `POST /profile/import`
- `GET /profile/items?type=&lang=&tag=&strength=`
- `POST /profile/items`

## Job Ingestion
- `POST /jobs/ingest`
- `POST /jobs/ingest/batch`

## Posting Aggregation
- `GET /api/postings`
- `GET /api/postings/support`
- `POST /api/postings/sync`

`POST /api/postings/sync` accepts manual ATS/source URLs, company names for careers URL discovery, and Indeed searches:

```json
{
  "sources": [{"company": "Acme", "url": "https://jobs.lever.co/acme"}],
  "companies": [{"company": "OpenAI", "website_hint": "openai.com"}],
  "indeed_searches": [{"query": "rust backend engineer", "location": "Remote"}]
}
```

The response now includes `resolved_sources` and `unresolved_companies` for company-name discovery. `GET /api/postings/support` returns the supported ATS matrix, example source URL shapes, and dry-run coverage flags.

Company resolution runs through the configured Playwright sidecar command (`CAREERS_RESOLVER_BIN` + `CAREERS_RESOLVER_SCRIPT`) before sync. Indeed searches run through the configured Playwright sidecar command (`INDEED_CRAWLER_BIN` + `INDEED_CRAWLER_SCRIPT`) with optional proxy env (`INDEED_PROXY_URLS`, `INDEED_PROXY_USERNAME`, `INDEED_PROXY_PASSWORD`) and experimental stealth mode (`INDEED_STEALTH=true`).

## Tailoring
- `POST /tailor/generate`
- `POST /tailor/generate/batch`

## Resume Library
- `GET /resumes`
- `GET /resumes/:id`
- `POST /resumes/:id/selection`
- `POST /resumes/:id/export`

## System
- `GET /`
- `GET /profile`
- `GET /settings`
- `GET /healthz`

## Extension + Info Pool
- `GET /api/extension/context`
- `GET /api/info-pool/answers`
- `POST /api/info-pool/answers`
- `GET /api/info-pool/documents`
- `POST /api/info-pool/documents`
- `POST /api/application-drafts`
- `POST /api/form-fill/draft`
- `POST /api/cover-letters/generate`
- `POST /api/applications`
