#!/usr/bin/env node
import { chromium } from 'playwright';
import registry from '../support/ats_registry.json' with { type: 'json' };

const COMMON_CAREER_PATHS = [
  '',
  '/careers',
  '/jobs',
  '/careers/jobs',
  '/careers/openings',
  '/company/careers',
  '/join-us',
  '/about/careers'
];
const MAX_SEARCH_RESULTS = 8;
const PAGE_TIMEOUT_MS = 15000;

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const browser = await chromium.launch({
    headless: true,
    args: ['--disable-blink-features=AutomationControlled']
  });

  try {
    const context = await browser.newContext({
      locale: 'en-US',
      viewport: { width: 1366, height: 900 },
      userAgent:
        process.env.FETCH_USER_AGENT ||
        'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36'
    });

    const slug = slugifyCompany(args.company);
    const candidates = [];
    if (args.websiteHint) {
      candidates.push(...websiteHintCandidates(args.websiteHint));
    }
    candidates.push(...atsSlugCandidates(slug));

    const seen = new Set();
    for (const candidate of candidates) {
      if (!candidate || seen.has(candidate.url)) continue;
      seen.add(candidate.url);
      const resolved = await verifyCandidate(context, candidate.url, candidate.method, slug);
      if (resolved) {
        process.stdout.write(`${JSON.stringify({ resolved: { company: args.company, ...resolved } })}\n`);
        return;
      }
    }

    for (const query of searchQueries(args.company)) {
      const resultUrls = await searchResultUrls(context, query);
      for (const resultUrl of resultUrls) {
        if (!resultUrl || seen.has(resultUrl)) continue;
        seen.add(resultUrl);
        const resolved = await verifyCandidate(context, resultUrl, 'search_result_verified', slug);
        if (resolved) {
          process.stdout.write(`${JSON.stringify({ resolved: { company: args.company, ...resolved } })}\n`);
          return;
        }
      }
    }

    process.stdout.write(
      `${JSON.stringify({ unresolved: { company: args.company, reason: 'no_verified_source_found' } })}\n`
    );
  } finally {
    await browser.close();
  }
}

function parseArgs(argv) {
  const out = { company: '', websiteHint: '' };
  for (let idx = 0; idx < argv.length; idx += 1) {
    const arg = argv[idx];
    const next = argv[idx + 1];
    if (arg === '--company') {
      out.company = next || '';
      idx += 1;
    } else if (arg === '--website-hint') {
      out.websiteHint = next || '';
      idx += 1;
    }
  }
  if (!out.company.trim()) {
    throw new Error('expected --company');
  }
  return out;
}

function slugifyCompany(company) {
  return String(company)
    .toLowerCase()
    .replace(/\b(inc|llc|ltd|gmbh|corp|co|company|technologies|technology|labs|lab|group|holdings)\b/g, ' ')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .replace(/-{2,}/g, '-');
}

function websiteHintCandidates(websiteHint) {
  const base = normalizeWebsiteHint(websiteHint);
  if (!base) {
    return [];
  }
  return COMMON_CAREER_PATHS.map((path, index) => ({
    url: new URL(path || '/', base).toString(),
    method: index === 0 ? 'website_hint_probe' : 'website_hint_probe'
  }));
}

function normalizeWebsiteHint(input) {
  const raw = String(input || '').trim();
  if (!raw) return undefined;
  const withScheme = /^https?:\/\//i.test(raw) ? raw : `https://${raw}`;
  try {
    return new URL(withScheme).toString();
  } catch {
    return undefined;
  }
}

function atsSlugCandidates(slug) {
  if (!slug) return [];
  return registry.ats.flatMap((entry) =>
    entry.slug_source_templates.map((template) => ({
      url: template.replaceAll('{slug}', slug),
      method: 'ats_slug_guess'
    }))
  );
}

function searchQueries(company) {
  const general = [`${company} careers`, `${company} jobs`];
  const atsSpecific = registry.ats.flatMap((entry) =>
    entry.search_templates.map((template) => template.replaceAll('{company}', company))
  );
  return [...general, ...atsSpecific];
}

async function searchResultUrls(context, query) {
  const page = await context.newPage();
  try {
    const url = `https://duckduckgo.com/html/?q=${encodeURIComponent(query)}`;
    await page.goto(url, { waitUntil: 'domcontentloaded', timeout: PAGE_TIMEOUT_MS });
    await page.waitForLoadState('networkidle', { timeout: 3000 }).catch(() => {});
    return await page.evaluate((limit) => {
      const anchors = Array.from(document.querySelectorAll('a[href]'));
      const urls = [];
      for (const anchor of anchors) {
        const href = anchor.href || '';
        if (!href || href.startsWith('javascript:')) continue;
        if (href.includes('duckduckgo.com/y.js') || href.startsWith('about:')) continue;
        urls.push(href);
        if (urls.length >= limit) break;
      }
      return urls;
    }, MAX_SEARCH_RESULTS);
  } catch {
    return [];
  } finally {
    await page.close();
  }
}

async function verifyCandidate(context, candidateUrl, resolutionMethod, slug) {
  const page = await context.newPage();
  try {
    await page.goto(candidateUrl, { waitUntil: 'domcontentloaded', timeout: PAGE_TIMEOUT_MS });
    await page.waitForLoadState('networkidle', { timeout: 3000 }).catch(() => {});
    const finalUrl = page.url();
    const html = await page.content();

    const direct = directSupportedSource(finalUrl, html, slug);
    if (direct) {
      return { ...direct, resolution_method: resolutionMethod };
    }

    const linkedSource = await linkedSupportedSource(page, finalUrl, slug);
    if (linkedSource) {
      return { ...linkedSource, resolution_method: resolutionMethod };
    }

    return undefined;
  } catch {
    return undefined;
  } finally {
    await page.close();
  }
}

function directSupportedSource(urlText, html, slug) {
  const adapter = detectAdapter(urlText);
  if (adapter && pageHasJobSignal(urlText, html, adapter)) {
    return {
      source_url: normalizeSourceUrl(urlText, adapter, slug),
      adapter
    };
  }

  const greenhouseBoard = greenhouseEmbedBoardUrl(html);
  if (greenhouseBoard) {
    return {
      source_url: greenhouseBoard,
      adapter: 'greenhouse'
    };
  }

  return undefined;
}

async function linkedSupportedSource(page, pageUrl, slug) {
  const links = await page.evaluate(() =>
    Array.from(document.querySelectorAll('a[href]'))
      .map((anchor) => ({ href: anchor.href, text: (anchor.textContent || '').trim() }))
      .filter((item) => item.href)
      .slice(0, 400)
  );

  for (const link of links) {
    const adapter = detectAdapter(link.href);
    if (!adapter) continue;
    if (!looksLikeJobLink(link.href, link.text, adapter)) continue;
    return {
      source_url: normalizeSourceUrl(link.href, adapter, slug),
      adapter
    };
  }

  const currentHost = safeHostname(pageUrl);
  for (const link of links) {
    const hrefHost = safeHostname(link.href);
    if (!hrefHost || hrefHost !== currentHost) continue;
    if (!/career|job|opening|position|join-us/i.test(link.href) && !/career|job|opening|position/i.test(link.text)) {
      continue;
    }
    const nestedAdapter = detectAdapter(link.href);
    if (nestedAdapter) {
      return {
        source_url: normalizeSourceUrl(link.href, nestedAdapter, slug),
        adapter: nestedAdapter
      };
    }
  }

  return undefined;
}

function detectAdapter(urlText) {
  try {
    const url = new URL(urlText);
    const host = url.hostname.toLowerCase();
    const full = `${host}${url.pathname}`.toLowerCase();
    return registry.ats.find((entry) => {
      const hostMatch = entry.host_suffixes.some((suffix) => host === suffix || host.endsWith(`.${suffix}`));
      const pathMatch = entry.path_keywords.some((keyword) => full.includes(keyword.toLowerCase()));
      return hostMatch || pathMatch;
    })?.id;
  } catch {
    return undefined;
  }
}

function pageHasJobSignal(urlText, html, adapter) {
  const haystack = `${urlText} ${html}`.toLowerCase();
  if (adapter === 'greenhouse') return /gh_jid=|\/jobs\//.test(haystack);
  if (adapter === 'lever') return /jobs\.lever\.co|posting-name|\/[^/]+\/[a-z0-9-]+/.test(haystack);
  if (adapter === 'ashby') return /ashby|jobboard|jobpostings/.test(haystack);
  if (adapter === 'workday') return /myworkdayjobs|data-automation-id="jobtitle"|\/job\//.test(haystack);
  if (adapter === 'smartrecruiters') return /smartrecruiters|\/jobs\//.test(haystack);
  if (adapter === 'icims') return /icims|\/jobs\//.test(haystack);
  if (adapter === 'jobvite') return /jobvite|\/job\//.test(haystack);
  if (adapter === 'workable') return /workable|\/j\//.test(haystack);
  if (adapter === 'recruitee') return /recruitee|\/o\//.test(haystack);
  if (adapter === 'teamtailor') return /teamtailor|\/jobs\//.test(haystack);
  if (adapter === 'personio') return /personio|recruiting-portal|\/job\//.test(haystack);
  if (adapter === 'indeed') return /indeed|viewjob|jk=/.test(haystack);
  return false;
}

function looksLikeJobLink(urlText, text, adapter) {
  const haystack = `${urlText} ${text}`.toLowerCase();
  if (adapter === 'indeed') return /jk=/.test(haystack);
  return /job|jobs|career|opening|position|role|apply|requisition/.test(haystack);
}

function greenhouseEmbedBoardUrl(html) {
  const scriptMatch = String(html).match(/embed\/job_board\/js\?for=([a-z0-9-]+)/i);
  if (!scriptMatch?.[1]) return undefined;
  return `https://job-boards.greenhouse.io/embed/job_board?for=${scriptMatch[1]}`;
}

function normalizeSourceUrl(urlText, adapter, slug) {
  try {
    const url = new URL(urlText);
    url.hash = '';
    if (adapter === 'greenhouse') {
      const company = url.pathname.split('/').filter(Boolean)[0] || slug;
      return `https://job-boards.greenhouse.io/${company}`;
    }
    if (adapter === 'lever') {
      const company = url.pathname.split('/').filter(Boolean)[0] || slug;
      return `https://jobs.lever.co/${company}`;
    }
    if (adapter === 'ashby') {
      const company = url.pathname.split('/').filter(Boolean)[0] || slug;
      return `https://jobs.ashbyhq.com/${company}`;
    }
    if (adapter === 'workable') {
      const company = url.pathname.split('/').filter(Boolean)[0] || slug;
      return `${url.origin}/${company}`.replace(/\/$/, '');
    }
    if (adapter === 'recruitee') {
      return `${url.origin}/`;
    }
    if (adapter === 'teamtailor') {
      return `${url.origin}/jobs`;
    }
    if (adapter === 'smartrecruiters') {
      const company = url.pathname.split('/').filter(Boolean)[0] || slug;
      return `${url.origin}/${company}`;
    }
    if (adapter === 'jobvite') {
      const company = url.pathname.split('/').filter(Boolean)[0] || slug;
      return `${url.origin}/${company}`;
    }
    if (adapter === 'personio') {
      return `${url.origin}/`;
    }
    if (adapter === 'icims') {
      return `${url.origin}/jobs/search?ss=1`;
    }
    if (adapter === 'workday') {
      const segments = url.pathname.split('/').filter(Boolean);
      const jobIndex = segments.findIndex((segment) => segment.toLowerCase() === 'job');
      if (jobIndex > 0) {
        return `${url.origin}/${segments.slice(0, jobIndex).join('/')}`;
      }
      return `${url.origin}${url.pathname}`;
    }
    return `${url.origin}${url.pathname}`.replace(/\/$/, '');
  } catch {
    return urlText;
  }
}

function safeHostname(urlText) {
  try {
    return new URL(urlText).hostname.toLowerCase();
  } catch {
    return '';
  }
}

main().catch((error) => {
  process.stderr.write(`${error?.message || String(error)}\n`);
  process.exitCode = 1;
});
