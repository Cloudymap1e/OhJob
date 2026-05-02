CREATE TABLE IF NOT EXISTS company_sources (
  id UUID PRIMARY KEY,
  user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  company TEXT NOT NULL,
  source_url TEXT NOT NULL,
  canonical_source_url TEXT NOT NULL,
  adapter TEXT NOT NULL,
  last_synced_at TIMESTAMPTZ,
  last_success_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
  UNIQUE (user_id, canonical_source_url)
);

CREATE TABLE IF NOT EXISTS job_postings (
  id UUID PRIMARY KEY,
  user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  source_id UUID REFERENCES company_sources(id) ON DELETE SET NULL,
  job_id UUID REFERENCES job_descriptions(id) ON DELETE SET NULL,
  company TEXT NOT NULL,
  title TEXT NOT NULL,
  source_url TEXT NOT NULL,
  apply_url TEXT NOT NULL,
  canonical_apply_url TEXT NOT NULL,
  adapter TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'discovered',
  last_seen_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
  created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
  UNIQUE (user_id, canonical_apply_url)
);

CREATE INDEX IF NOT EXISTS idx_company_sources_user_updated ON company_sources(user_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_job_postings_user_updated ON job_postings(user_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_job_postings_user_status ON job_postings(user_id, status);
CREATE INDEX IF NOT EXISTS idx_job_postings_source_seen ON job_postings(source_id, last_seen_at DESC);
