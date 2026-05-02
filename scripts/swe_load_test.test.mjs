import test from 'node:test';
import assert from 'node:assert/strict';

import {
  bucketSourcesByAdapter,
  isSweTitle,
  summarizeProgress,
} from './swe_load_test_lib.mjs';

test('buckets sources by adapter preserving source order', () => {
  const buckets = bucketSourcesByAdapter([
    { adapter: 'greenhouse', company: 'A' },
    { adapter: 'lever', company: 'B' },
    { adapter: 'greenhouse', company: 'C' },
  ]);

  assert.deepEqual([...buckets.keys()], ['greenhouse', 'lever']);
  assert.deepEqual(buckets.get('greenhouse').map((entry) => entry.company), ['A', 'C']);
});

test('isSweTitle matches common software engineering titles and skips non-swe roles', () => {
  assert.equal(isSweTitle('Senior Software Engineer'), true);
  assert.equal(isSweTitle('Backend Platform Engineer'), true);
  assert.equal(isSweTitle('Site Reliability Engineer'), true);
  assert.equal(isSweTitle('Product Manager'), false);
  assert.equal(isSweTitle('Customer Support Specialist'), false);
});

test('summarizeProgress reports matched postings and provider status', () => {
  const summary = summarizeProgress({
    target: 1000,
    matchedSwe: 42,
    totalPostings: 120,
    processedSources: 5,
    totalSources: 10,
    providerStats: {
      greenhouse: { completed: 2, total: 3, matchedSwe: 12 },
      lever: { completed: 3, total: 7, matchedSwe: 30 },
    },
  });

  assert.equal(summary.target, 1000);
  assert.equal(summary.matched_swe, 42);
  assert.equal(summary.providers.greenhouse.completed, 2);
  assert.equal(summary.providers.lever.matched_swe, 30);
});
