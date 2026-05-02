#!/usr/bin/env node
import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import manifest from '../support/swe_load_test_sources.json' with { type: 'json' };
import { bucketSourcesByAdapter, isSweTitle, summarizeProgress } from './swe_load_test_lib.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');
const artifactsDir = path.join(repoRoot, 'artifacts', 'validation', 'swe-loadtest');
const backendUrl = (process.env.OHJOB_BACKEND_URL || 'http://127.0.0.1:3001').replace(/\/$/, '');
const targetMatches = Number.parseInt(process.env.TARGET_SWE_POSTINGS || '1000', 10) || 1000;
const providerConcurrency = Number.parseInt(process.env.PROVIDER_CONCURRENCY || '4', 10) || 4;
const providerDelayMs = Number.parseInt(process.env.PROVIDER_DELAY_MS || '4000', 10) || 4000;
const adapterFilter = new Set(String(process.env.ATS_FILTER || '').split(',').map((value) => value.trim()).filter(Boolean));
const runId = process.env.RUN_ID || new Date().toISOString().replace(/[:.]/g, '-');
const runDir = path.join(artifactsDir, runId);
const progressJson = path.join(runDir, 'progress.json');
const progressJsonl = path.join(runDir, 'progress.jsonl');
const resultJson = path.join(runDir, 'result.json');
const runEmail = process.env.OHJOB_EMAIL || `swe-loadtest-${runId}@local.dev`;
const runPassword = process.env.OHJOB_PASSWORD || 'change-me-please';

await fs.mkdir(runDir, { recursive: true });
const startedAt = new Date().toISOString();
const sources = (manifest.sources || []).filter((source) => source.enabled !== false).filter((source) => adapterFilter.size === 0 || adapterFilter.has(source.adapter));
const providerBuckets = bucketSourcesByAdapter(sources);
const providerEntries = [...providerBuckets.entries()];
const providerStats = Object.fromEntries(providerEntries.map(([adapter, bucket]) => [adapter, {
  completed: 0,
  total: bucket.length,
  matchedSwe: 0,
  totalPostings: 0,
  errors: 0,
}]));
const seenPostingIds = new Set();
const seenSwePostingIds = new Set();
let processedSources = 0;
let stopRequested = false;

const token = await ensureToken(runEmail, runPassword);
await writeProgress({
  event: 'started',
  run_id: runId,
  started_at: startedAt,
  backend_url: backendUrl,
  target_swe_postings: targetMatches,
  provider_concurrency: providerConcurrency,
  provider_delay_ms: providerDelayMs,
  email: runEmail,
});

const queue = [...providerEntries];
const workers = Array.from({ length: Math.min(providerConcurrency, queue.length) }, () => providerWorker());
await Promise.all(workers);

const finishedAt = new Date().toISOString();
const summary = summarizeProgress({
  target: targetMatches,
  matchedSwe: seenSwePostingIds.size,
  totalPostings: seenPostingIds.size,
  processedSources,
  totalSources: sources.length,
  providerStats,
});
const result = {
  ...summary,
  run_id: runId,
  started_at: startedAt,
  finished_at: finishedAt,
  backend_url: backendUrl,
  email: runEmail,
  reached_target: seenSwePostingIds.size >= targetMatches,
};
await fs.writeFile(resultJson, JSON.stringify(result, null, 2) + '\n');
await writeProgress({ event: 'finished', ...result });

async function providerWorker() {
  while (!stopRequested) {
    const next = queue.shift();
    if (!next) {
      return;
    }
    const [adapter, bucket] = next;
    for (const source of bucket) {
      if (stopRequested) {
        return;
      }
      const started = Date.now();
      try {
        await apiFetch('/api/postings/sync', token, {
          method: 'POST',
          body: JSON.stringify({
            companies: [],
            sources: [{ company: source.company, url: source.source_url }],
            indeed_searches: [],
          }),
        });
        const postings = await apiFetch('/api/postings', token, { method: 'GET' });
        let sourceMatchedSwe = 0;
        let sourceTotalPostings = 0;
        for (const posting of postings) {
          if (posting.source_url !== source.source_url) {
            continue;
          }
          sourceTotalPostings += 1;
          seenPostingIds.add(posting.id);
          if (isSweTitle(posting.title) && !seenSwePostingIds.has(posting.id)) {
            seenSwePostingIds.add(posting.id);
            sourceMatchedSwe += 1;
          }
        }
        providerStats[adapter].completed += 1;
        providerStats[adapter].matchedSwe += sourceMatchedSwe;
        providerStats[adapter].totalPostings = Math.max(providerStats[adapter].totalPostings, sourceTotalPostings);
        processedSources += 1;
        await writeProgress({
          event: 'source_complete',
          adapter,
          company: source.company,
          source_url: source.source_url,
          elapsed_ms: Date.now() - started,
          source_total_postings: sourceTotalPostings,
          source_new_swe_matches: sourceMatchedSwe,
          summary: summarizeProgress({
            target: targetMatches,
            matchedSwe: seenSwePostingIds.size,
            totalPostings: seenPostingIds.size,
            processedSources,
            totalSources: sources.length,
            providerStats,
          }),
        });
        if (seenSwePostingIds.size >= targetMatches) {
          stopRequested = true;
          return;
        }
      } catch (error) {
        providerStats[adapter].completed += 1;
        providerStats[adapter].errors += 1;
        processedSources += 1;
        await writeProgress({
          event: 'source_error',
          adapter,
          company: source.company,
          source_url: source.source_url,
          elapsed_ms: Date.now() - started,
          error: error instanceof Error ? error.message : String(error),
          summary: summarizeProgress({
            target: targetMatches,
            matchedSwe: seenSwePostingIds.size,
            totalPostings: seenPostingIds.size,
            processedSources,
            totalSources: sources.length,
            providerStats,
          }),
        });
      }
      await delay(providerDelayMs);
    }
  }
}

async function ensureToken(email, password) {
  try {
    const login = await fetch(`${backendUrl}/auth/login`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ email, password }),
    });
    if (login.ok) {
      return (await login.json()).token;
    }
  } catch {}

  const register = await fetch(`${backendUrl}/auth/register`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ email, password, display_name: email.split('@')[0] || email }),
  });
  if (!register.ok) {
    const text = await register.text();
    throw new Error(text || 'failed to register swe load test account');
  }
  return (await register.json()).token;
}

async function apiFetch(apiPath, token, init) {
  const response = await fetch(`${backendUrl}${apiPath}`, {
    ...init,
    headers: {
      authorization: `Bearer ${token}`,
      ...(init?.method && init.method !== 'GET' ? { 'content-type': 'application/json' } : {}),
      ...(init?.headers || {}),
    },
  });
  if (!response.ok) {
    const text = await response.text();
    throw new Error(text || `${apiPath} failed with ${response.status}`);
  }
  return response.json();
}

async function writeProgress(event) {
  const line = JSON.stringify({ at: new Date().toISOString(), ...event });
  await fs.appendFile(progressJsonl, line + '\n');
  if (event.summary) {
    await fs.writeFile(progressJson, JSON.stringify({ run_id: runId, ...event.summary }, null, 2) + '\n');
  } else {
    const fallbackSummary = summarizeProgress({
      target: targetMatches,
      matchedSwe: seenSwePostingIds.size,
      totalPostings: seenPostingIds.size,
      processedSources,
      totalSources: sources.length,
      providerStats,
    });
    await fs.writeFile(progressJson, JSON.stringify({ run_id: runId, ...fallbackSummary }, null, 2) + '\n');
  }
}

function delay(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
