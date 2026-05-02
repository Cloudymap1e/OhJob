import test from 'node:test';
import assert from 'node:assert/strict';

import registry from '../support/ats_registry.json' with { type: 'json' };
import manifest from '../support/live_validation_sources.json' with { type: 'json' };
import {
  buildSyncPayload,
  buildValidationSamples,
  classifyBlocker,
  selectPostingForSample,
} from './live_ats_validation_lib.mjs';

test('live validation manifest covers every supported adapter with three entries', () => {
  const counts = new Map();
  for (const sample of manifest.sources) {
    counts.set(sample.adapter, (counts.get(sample.adapter) || 0) + 1);
  }

  const registryIds = registry.ats.map((entry) => entry.id);
  assert.deepEqual([...counts.keys()].sort(), [...registryIds].sort());
  for (const adapter of registryIds) {
    assert.equal(counts.get(adapter), 3, `expected exactly 3 samples for ${adapter}`);
  }
});

test('buildValidationSamples filters adapters and enforces a per-adapter limit', () => {
  const samples = buildValidationSamples(
    {
      sources: [
        { adapter: 'greenhouse', company: 'A', source_url: 'https://a.example' },
        { adapter: 'greenhouse', company: 'B', source_url: 'https://b.example' },
        { adapter: 'lever', company: 'C', source_url: 'https://c.example' },
      ],
    },
    new Set(['greenhouse']),
    1,
  );

  assert.deepEqual(samples, [{ adapter: 'greenhouse', company: 'A', source_url: 'https://a.example' }]);
});

test('buildSyncPayload uses indeed_searches for Indeed and sources for direct boards', () => {
  assert.deepEqual(
    buildSyncPayload(
      {
        adapter: 'indeed',
        company: 'Indeed Search (Rust Backend Engineer)',
        source_url: 'https://www.indeed.com/jobs?q=rust+backend+engineer&l=Remote',
        indeed_query: 'rust backend engineer',
        indeed_location: 'Remote',
      },
      'manifest',
    ),
    {
      companies: [],
      sources: [],
      indeed_searches: [{ query: 'rust backend engineer', location: 'Remote' }],
    },
  );

  assert.deepEqual(
    buildSyncPayload(
      {
        adapter: 'greenhouse',
        company: 'Ever',
        source_url: 'https://job-boards.greenhouse.io/ever',
      },
      'manifest',
    ),
    {
      companies: [],
      sources: [{ company: 'Ever', url: 'https://job-boards.greenhouse.io/ever' }],
      indeed_searches: [],
    },
  );

  assert.deepEqual(
    buildSyncPayload(
      {
        adapter: 'greenhouse',
        company: 'Ever',
        source_url: 'https://job-boards.greenhouse.io/ever',
        website_hint: 'ever.com',
      },
      'resolver',
    ),
    {
      companies: [{ company: 'Ever', website_hint: 'ever.com' }],
      sources: [],
      indeed_searches: [],
    },
  );
});

test('classifyBlocker recognizes cloudflare and source discovery failures', () => {
  assert.equal(
    classifyBlocker({
      errorMessage: 'indeed search blocked: cloudflare_verification_required',
      pageTitle: 'Just a moment...',
    }),
    'cloudflare_verification_required',
  );

  assert.equal(
    classifyBlocker({ errorMessage: 'no posting apply url discovered' }),
    'no_postings_discovered',
  );

  assert.equal(
    classifyBlocker({ errorMessage: 'no form fields detected' }),
    'no_form_fields_detected',
  );

  assert.equal(
    classifyBlocker({ errorMessage: 'datadome_captcha' }),
    'datadome_captcha',
  );
});


test('selectPostingForSample keeps the current source isolated from previously synced postings', () => {
  const sample = {
    adapter: 'workday',
    company: 'Target',
    source_url: 'https://target.wd5.myworkdayjobs.com/targetcareers',
  };
  const sync = {
    postings: [
      {
        source_url: 'https://jobs.ashbyhq.com/DeepL',
        adapter: 'ashby',
        apply_url: 'https://jobs.ashbyhq.com/DeepL/job-1',
      },
      {
        source_url: 'https://target.wd5.myworkdayjobs.com/targetcareers',
        adapter: 'workday',
        apply_url: 'https://target.wd5.myworkdayjobs.com/targetcareers/job/123',
      },
    ],
  };

  assert.deepEqual(selectPostingForSample(sync, sample), sync.postings[1]);

  const staleAndFresh = {
    postings: [
      {
        source_url: sample.source_url,
        adapter: sample.adapter,
        apply_url: 'https://target.wd5.myworkdayjobs.com/job/old',
        last_seen_at: '2026-04-29T13:00:00Z',
      },
      {
        source_url: sample.source_url,
        adapter: sample.adapter,
        apply_url: 'https://target.wd5.myworkdayjobs.com/job/new',
        last_seen_at: '2026-04-29T14:00:00Z',
      },
    ],
  };
  assert.equal(
    selectPostingForSample(staleAndFresh, sample)?.apply_url,
    'https://target.wd5.myworkdayjobs.com/job/new',
  );

  const icimsSample = {
    adapter: 'icims',
    company: 'Microsoft',
    source_url: 'https://jobs-microsoft.icims.com/jobs/search?ss=1',
  };
  const icimsPostings = {
    postings: [
      {
        source_url: icimsSample.source_url,
        adapter: icimsSample.adapter,
        apply_url: 'https://jobs-microsoft.icims.com/jobs/search?pr=0&in_iframe=1',
        last_seen_at: '2026-04-29T14:00:00Z',
      },
      {
        source_url: icimsSample.source_url,
        adapter: icimsSample.adapter,
        apply_url: 'https://jobs-microsoft.icims.com/jobs/42066/software-engineering/job?in_iframe=1',
        last_seen_at: '2026-04-29T13:59:59Z',
      },
    ],
  };
  assert.equal(
    selectPostingForSample(icimsPostings, icimsSample)?.apply_url,
    'https://jobs-microsoft.icims.com/jobs/42066/software-engineering/job?in_iframe=1',
  );

  const teamtailorSample = {
    adapter: 'teamtailor',
    company: 'Teamtailor',
    source_url: 'https://career.teamtailor.com/jobs',
  };
  const teamtailorPostings = {
    postings: [
      {
        source_url: teamtailorSample.source_url,
        adapter: teamtailorSample.adapter,
        apply_url: 'https://career.teamtailor.com/jobs/show_more?page=2',
        last_seen_at: '2026-04-29T14:00:00Z',
      },
      {
        source_url: teamtailorSample.source_url,
        adapter: teamtailorSample.adapter,
        apply_url: 'https://career.teamtailor.com/jobs/7125215-analytics-engineer',
        last_seen_at: '2026-04-29T13:59:59Z',
      },
    ],
  };
  assert.equal(
    selectPostingForSample(teamtailorPostings, teamtailorSample)?.apply_url,
    'https://career.teamtailor.com/jobs/7125215-analytics-engineer',
  );
  assert.equal(selectPostingForSample({ postings: sync.postings.slice(0, 1) }, sample), undefined);
});
