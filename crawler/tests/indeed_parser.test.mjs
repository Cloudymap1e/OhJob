import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import {
  buildIndeedSearchUrl,
  crawlerOptionsFromEnv,
  detectIndeedBlocker,
  parseSearchHtml,
  proxyForPage,
  redactedProxyForLog
} from '../indeed_parser.mjs';

test('extracts Indeed postings and next page from a saved search fixture', async () => {
  const html = await readFile(new URL('./fixtures/indeed_search.html', import.meta.url), 'utf8');
  const parsed = parseSearchHtml(html, 'https://www.indeed.com/jobs?q=rust&l=Remote&sort=date');

  assert.equal(parsed.postings.length, 2);
  assert.deepEqual(parsed.postings[0], {
    company: 'Acme Systems',
    title: 'Rust Backend Engineer',
    apply_url: 'https://www.indeed.com/rc/clk?jk=abc123&from=serp&vjs=3',
    source_url: 'https://www.indeed.com/jobs?q=rust&l=Remote&sort=date'
  });
  assert.equal(parsed.postings[1].company, 'Globex');
  assert.equal(parsed.postings[1].title, 'Senior Platform Engineer');
  assert.equal(parsed.next_url, 'https://www.indeed.com/jobs?q=rust&l=Remote&start=10');
});

test('builds a date-sorted Indeed search URL from role and location', () => {
  assert.equal(
    buildIndeedSearchUrl('rust backend engineer', 'Remote'),
    'https://www.indeed.com/jobs?q=rust+backend+engineer&l=Remote&sort=date'
  );
});

test('detects Cloudflare verification pages as hard blockers', () => {
  const html = '<title>Just a moment...</title><p>Additional Verification Required</p><p>cf-ray</p>';
  assert.equal(detectIndeedBlocker(html), 'cloudflare_verification_required');
});

test('parses proxy rotation and stealth config without leaking credentials in log shape', () => {
  const env = {
    INDEED_PROXY_URLS: 'http://first.example:8080, http://second.example:8080',
    INDEED_PROXY_USERNAME: 'robot',
    INDEED_PROXY_PASSWORD: 'secret-password',
    INDEED_STEALTH: 'true',
    INDEED_PAGE_GUARD: '42',
    INDEED_TURNSTILE_TIMEOUT_MS: '34567',
    TWO_CAPTCHA_API_KEY: 'configured-key',
    INDEED_TURNSTILE_SOLVER_SCRIPT: '/tmp/solver.cjs',
    INDEED_BROWSER_CHANNEL: 'chrome'
  };

  const options = crawlerOptionsFromEnv(env);
  const firstProxy = proxyForPage(1, env);
  const secondProxy = proxyForPage(2, env);
  const redacted = redactedProxyForLog(firstProxy);

  assert.equal(options.stealth, true);
  assert.equal(options.maxPages, 42);
  assert.equal(options.turnstileAutoSolve, true);
  assert.equal(options.turnstileSolverScript, '/tmp/solver.cjs');
  assert.equal(options.turnstileTimeoutMs, 34567);
  assert.equal(options.browserChannel, 'chrome');
  assert.equal(firstProxy.server, 'http://first.example:8080');
  assert.equal(secondProxy.server, 'http://second.example:8080');
  assert.equal(redacted.username, '***');
  assert.equal(redacted.password, '***');
  assert.doesNotMatch(JSON.stringify(redacted), /secret-password|robot/);

  const credentialProxy = proxyForPage(1, {
    INDEED_PROXY_URLS: 'http://robot:secret-password@first.example:8080'
  });
  assert.doesNotMatch(JSON.stringify(redactedProxyForLog(credentialProxy)), /secret-password|robot/);
});
