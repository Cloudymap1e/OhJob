#!/usr/bin/env node
import fs from 'node:fs/promises';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import manifest from '../support/live_validation_sources.json' with { type: 'json' };
import {
  buildSyncPayload,
  buildValidationSamples,
  classifyBlocker,
  selectPostingForSample,
} from './live_ats_validation_lib.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');
const contentBundle = path.join(repoRoot, 'extension', 'dist', 'content.js');
const outputDir = path.join(repoRoot, 'artifacts', 'validation');
const backendUrl = (process.env.OHJOB_BACKEND_URL || 'http://localhost:3000').replace(/\/$/, '');
const require = createRequire(import.meta.url);
const playwrightEntry = require.resolve('playwright', {
  paths: [path.join(repoRoot, 'extension', 'node_modules'), path.join(repoRoot, 'crawler', 'node_modules')]
});
const { chromium } = require(playwrightEntry);
const email = process.env.OHJOB_EMAIL || '';
const password = process.env.OHJOB_PASSWORD || '';
const sampleLimit = Number.parseInt(process.env.SAMPLE_LIMIT || '3', 10) || 3;
const adapterFilter = new Set(String(process.env.ATS_FILTER || '').split(',').map((value) => value.trim()).filter(Boolean));
const validationMode = String(process.env.VALIDATION_SOURCE_MODE || 'manifest').trim().toLowerCase();

if (!email || !password) {
  console.error('OHJOB_EMAIL and OHJOB_PASSWORD are required for live ATS validation.');
  process.exit(1);
}
if (!['manifest', 'resolver'].includes(validationMode)) {
  console.error(`unsupported VALIDATION_SOURCE_MODE: ${validationMode}`);
  process.exit(1);
}

await fs.mkdir(outputDir, { recursive: true });
await fs.access(contentBundle);

const token = await ensureToken();
const browser = await chromium.launch({ headless: true, args: ['--disable-blink-features=AutomationControlled'] });
const context = await browser.newContext({
  locale: 'en-US',
  viewport: { width: 1366, height: 900 },
  userAgent:
    process.env.FETCH_USER_AGENT ||
    'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36'
});

const report = [];
const samples = buildValidationSamples(manifest, adapterFilter, sampleLimit);
try {
  for (const sample of samples) {
    const sampleReport = {
      adapter: sample.adapter,
      company: sample.company,
      source_url: sample.source_url || null,
      canonical_source_url: sample.source_url || null,
      website_hint: sample.website_hint || null,
      validation_mode: validationMode,
      expected_apply_hop: sample.expected_apply_hop || null,
      resolved_sources: 0,
      postings: 0,
      apply_url: null,
      page_title: null,
      detected_fields: 0,
      applied_fields: 0,
      submit_count_before_fill: 0,
      submit_count_after_fill: 0,
      submitted: false,
      ok: false,
      blocker_class: null,
      error: null
    };

    try {
      const sync = await apiFetch('/api/postings/sync', token, {
        method: 'POST',
        body: JSON.stringify(buildSyncPayload(sample, validationMode))
      });
      sampleReport.resolved_sources = sync.resolved_sources?.length || 0;
      const posting = selectPostingForSample(sync, sample);
      sampleReport.postings = posting ? 1 : 0;
      sampleReport.canonical_source_url = sync.resolved_sources?.[0]?.canonical_source_url || sampleReport.canonical_source_url;
      sampleReport.source_url = sync.resolved_sources?.[0]?.source_url || sampleReport.source_url;
      const applyUrl = posting?.apply_url;
      sampleReport.apply_url = applyUrl || null;
      if (!applyUrl) {
        throw new Error('no posting apply url discovered');
      }

      const page = await context.newPage();
      try {
        await page.addInitScript(() => {
          window.__resumeWorkListeners = [];
          window.__submitted = false;
          window.__submitCount = 0;
          document.addEventListener(
            'submit',
            (event) => {
              window.__submitted = true;
              window.__submitCount += 1;
              event.preventDefault();
            },
            true,
          );
          const originalSubmit = HTMLFormElement.prototype.submit;
          HTMLFormElement.prototype.submit = function () {
            window.__submitted = true;
            window.__submitCount += 1;
            return originalSubmit.apply(this, arguments);
          };
          window.chrome = {
            runtime: {
              onMessage: {
                addListener(listener) {
                  window.__resumeWorkListeners.push(listener);
                }
              }
            }
          };
        });
        await page.addInitScript({ path: contentBundle });

        await page.goto(applyUrl, { waitUntil: 'domcontentloaded', timeout: 30000 });
        await page.waitForLoadState('networkidle', { timeout: 5000 }).catch(() => {});
        await waitForFormHydration(page, sample.adapter);

        let detected = await sendContentMessage(page, { type: 'DETECT_FIELDS' });
        sampleReport.page_title = await page.title().catch(() => null);
        sampleReport.detected_fields = detected.detected?.fields?.length || 0;
        if (!sampleReport.detected_fields) {
          const followUpUrl =
            (await findApplyStepUrl(page, sample.expected_apply_hop)) ||
            buildDirectHopUrl(page.url(), sample.expected_apply_hop, sample.adapter);
          if (followUpUrl) {
            sampleReport.apply_url = followUpUrl;
            await page.goto(followUpUrl, { waitUntil: 'domcontentloaded', timeout: 30000 });
            await page.waitForLoadState('networkidle', { timeout: 5000 }).catch(() => {});
            await waitForFormHydration(page, sample.adapter);
            sampleReport.page_title = await page.title().catch(() => sampleReport.page_title);
            detected = await sendContentMessage(page, { type: 'DETECT_FIELDS' });
            sampleReport.detected_fields = detected.detected?.fields?.length || 0;
          }
        }
        if (!sampleReport.detected_fields) {
          const revealed = await revealInlineApplyStep(page, sample.adapter);
          if (revealed) {
            await page.waitForLoadState('networkidle', { timeout: 5000 }).catch(() => {});
            sampleReport.page_title = await page.title().catch(() => sampleReport.page_title);
            detected = await sendContentMessage(page, { type: 'DETECT_FIELDS' });
            sampleReport.detected_fields = detected.detected?.fields?.length || 0;
          }
        }
        if (!sampleReport.detected_fields) {
          const blocker = await detectPageBlocker(page);
          if (blocker) {
            throw new Error(blocker);
          }
          throw new Error('no form fields detected');
        }

        const draft = await apiFetch('/api/application-drafts', token, {
          method: 'POST',
          body: JSON.stringify({
            page_url: detected.detected.page_url,
            page_title: detected.detected.page_title,
            page_text: detected.detected.page_text,
            adapter: detected.detected.adapter,
            automation_stage: 1,
            use_ai_fallback: false,
            fields: detected.detected.fields
          })
        });

        sampleReport.submit_count_before_fill = await page.evaluate(() => Number(window.__submitCount || 0));
        const applied = await sendContentMessage(page, { type: 'APPLY_DRAFT', draft: draft.form_fill });
        sampleReport.applied_fields = applied.applied || 0;
        sampleReport.submit_count_after_fill = await page.evaluate(() => Number(window.__submitCount || 0));
        sampleReport.submitted = sampleReport.submit_count_after_fill > sampleReport.submit_count_before_fill;
        sampleReport.ok = !sampleReport.submitted;
        await page.screenshot({ path: path.join(outputDir, `${sample.adapter}-${slug(sample.company)}.png`), fullPage: true });
      } finally {
        await page.close();
      }
    } catch (error) {
      sampleReport.error = error instanceof Error ? error.message : String(error);
      sampleReport.blocker_class = classifyBlocker({
        errorMessage: sampleReport.error,
        pageTitle: sampleReport.page_title || ''
      });
    }

    report.push(sampleReport);
    console.log(`${sampleReport.adapter} :: ${sampleReport.company} :: ${sampleReport.ok ? 'ok' : sampleReport.error}`);
  }
} finally {
  await context.close();
  await browser.close();
}

await fs.writeFile(path.join(outputDir, 'live-ats-validation.json'), JSON.stringify(report, null, 2));

async function ensureToken() {
  try {
    const login = await fetch(`${backendUrl}/auth/login`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ email, password })
    });
    if (login.ok) {
      return (await login.json()).token;
    }
  } catch {}

  const register = await fetch(`${backendUrl}/auth/register`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ email, password, display_name: email.split('@')[0] || email })
  });
  if (!register.ok) {
    const text = await register.text();
    throw new Error(text || 'failed to register validation account');
  }
  return (await register.json()).token;
}

async function apiFetch(apiPath, token, init) {
  const response = await fetch(`${backendUrl}${apiPath}`, {
    ...init,
    headers: {
      'content-type': 'application/json',
      authorization: `Bearer ${token}`,
      ...(init?.headers || {})
    }
  });
  if (!response.ok) {
    const text = await response.text();
    throw new Error(text || `${apiPath} failed with ${response.status}`);
  }
  return response.json();
}

async function sendContentMessage(page, message) {
  return page.evaluate((payload) => {
    const listeners = window.__resumeWorkListeners;
    if (!listeners || typeof listeners[0] !== 'function') {
      throw new Error('content listener missing');
    }
    return new Promise((resolve) => {
      listeners[0](payload, {}, (value) => resolve(value));
    });
  }, message);
}

async function findApplyStepUrl(page, expectedHop) {
  return page.evaluate((expectedHopValue) => {
    const isVisible = (element) => {
      const style = window.getComputedStyle(element);
      return (
        style.display !== 'none' &&
        style.visibility !== 'hidden' &&
        (element.offsetParent !== null || element.getClientRects().length > 0)
      );
    };

    const candidates = Array.from(
      document.querySelectorAll('a[href], button[data-href], [role="button"][data-href]')
    )
      .filter(isVisible)
      .map((element) => {
        const text = (element.textContent || '').trim().toLowerCase();
        const href =
          element.getAttribute('href') ||
          element.getAttribute('data-href') ||
          element.getAttribute('data-url') ||
          '';
        return { text, href };
      })
      .filter(({ href, text }) => {
        if (expectedHopValue) {
          return href.toLowerCase().includes(String(expectedHopValue).toLowerCase());
        }
        return (
          /apply|application|interested|get in touch/.test(text) ||
          /\/apply\b|\/application\b|oneclick-ui|my\.greenhouse\.io/.test(href)
        );
      });

    const firstHref = candidates.find((candidate) => candidate.href)?.href || '';
    if (!firstHref) {
      return null;
    }
    try {
      return new URL(firstHref, location.href).toString();
    } catch {
      return null;
    }
  }, expectedHop || null);
}

async function detectPageBlocker(page) {
  return page.evaluate(() => {
    const title = (document.title || '').toLowerCase();
    if (title.includes('just a moment')) {
      return 'cloudflare_verification_required';
    }
    const captchaFrame = Array.from(document.querySelectorAll('iframe')).find((frame) => {
      const src = frame.getAttribute('src') || '';
      const titleText = frame.getAttribute('title') || '';
      return /captcha-delivery\.com/i.test(src) || /datadome captcha/i.test(titleText);
    });
    if (captchaFrame) {
      return 'datadome_captcha';
    }
    return null;
  });
}

function buildDirectHopUrl(currentUrl, expectedHop, adapter) {
  try {
    const url = new URL(currentUrl);
    if (expectedHop && String(expectedHop).startsWith('/')) {
      if (!url.pathname.toLowerCase().endsWith(String(expectedHop).toLowerCase())) {
        const nextPath = `${url.pathname.replace(/\/$/, '')}${expectedHop}`;
        return new URL(`${nextPath}${url.search}`, url.origin).toString();
      }
    }
    if (adapter === 'recruitee' && /\/o\//i.test(url.pathname) && !/\/c\/new\/?$/i.test(url.pathname)) {
      return new URL(`${url.pathname.replace(/\/$/, '')}/c/new${url.search}`, url.origin).toString();
    }
    return null;
  } catch {
    return null;
  }
}

async function revealInlineApplyStep(page, adapter) {
  if (adapter === 'teamtailor') {
    const button = page
      .locator('button[data-action*="form-overlay#showFormOverlay"], button:has-text("Apply for this job")')
      .first();
    if ((await button.count()) > 0) {
      await button.click();
      return true;
    }
  }
  return false;
}

async function waitForFormHydration(page, adapter) {
  if (adapter === 'ashby') {
    await page.waitForLoadState('networkidle', { timeout: 15000 }).catch(() => {});
    await page.waitForTimeout(3000);
  }
}

function slug(value) {
  return String(value)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}
