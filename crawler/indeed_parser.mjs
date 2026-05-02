import {
  browserChannelForTurnstile,
  defaultTurnstileSolverScript,
  turnstileAutoSolveEnabled,
} from './turnstile_solver.mjs';

const DEFAULT_MAX_PAGES = 250;
const DEFAULT_TIMEOUT_MS = 30000;
const DEFAULT_USER_AGENT =
  'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36';

export function buildIndeedSearchUrl(query, location) {
  const trimmedQuery = String(query ?? '').trim();
  const trimmedLocation = String(location ?? '').trim();
  if (!trimmedQuery) {
    throw new Error('query is required');
  }
  if (!trimmedLocation) {
    throw new Error('location is required');
  }

  const url = new URL('https://www.indeed.com/jobs');
  url.searchParams.set('q', trimmedQuery);
  url.searchParams.set('l', trimmedLocation);
  url.searchParams.set('sort', 'date');
  return url.toString();
}

export function parseSearchHtml(html, baseUrl) {
  const sourceUrl = String(baseUrl ?? 'https://www.indeed.com/jobs');
  const postings = [];
  const seenKeys = new Set();
  const anchorPattern = /<a\b(?=[^>]*(?:href\s*=|data-jk\s*=))[^>]*>[\s\S]*?<\/a>/gi;

  for (const match of String(html ?? '').matchAll(anchorPattern)) {
    const anchorHtml = match[0];
    const openTag = anchorHtml.slice(0, anchorHtml.indexOf('>') + 1);
    const href = attr(openTag, 'href');
    const dataKey = attr(openTag, 'data-jk');
    const jobKey = dataKey || jobKeyFromHref(href, sourceUrl);
    if (!jobKey || seenKeys.has(jobKey)) {
      continue;
    }

    const applyUrl = href
      ? absoluteUrl(href, sourceUrl)
      : absoluteUrl(`/viewjob?jk=${encodeURIComponent(jobKey)}`, sourceUrl);
    if (!applyUrl) {
      continue;
    }

    const context = followingHtml(String(html ?? ''), match.index ?? 0, anchorHtml.length);
    const title = normalizeText(
      firstTitleAttribute(anchorHtml) || attr(openTag, 'aria-label') || stripTags(anchorHtml)
    );
    const company = normalizeText(
      firstByDataTestId(context, 'company-name') ||
        firstByClass(context, 'companyName') ||
        firstByClass(context, 'company-name')
    );

    if (!title || !company) {
      continue;
    }

    seenKeys.add(jobKey);
    postings.push({
      company,
      title,
      apply_url: applyUrl,
      source_url: sourceUrl
    });
  }

  return {
    postings,
    next_url: findNextUrl(String(html ?? ''), sourceUrl)
  };
}

export function detectIndeedBlocker(html) {
  const haystack = String(html ?? '').toLowerCase();
  if (
    haystack.includes('additional verification required') ||
    haystack.includes('troubleshooting cloudflare errors') ||
    (haystack.includes('just a moment') && haystack.includes('cf-ray'))
  ) {
    return 'cloudflare_verification_required';
  }
  return null;
}

export function crawlerOptionsFromEnv(env = process.env) {
  return {
    stealth: truthy(env.INDEED_STEALTH),
    maxPages: positiveInteger(env.INDEED_PAGE_GUARD || env.INDEED_MAX_PAGES, DEFAULT_MAX_PAGES),
    pageTimeoutMs: positiveInteger(env.INDEED_PAGE_TIMEOUT_MS, DEFAULT_TIMEOUT_MS),
    emptyPageGuard: positiveInteger(env.INDEED_EMPTY_PAGE_GUARD, 3),
    userAgent: env.INDEED_USER_AGENT || env.FETCH_USER_AGENT || DEFAULT_USER_AGENT,
    turnstileAutoSolve: turnstileAutoSolveEnabled(env),
    turnstileSolverScript: defaultTurnstileSolverScript(env),
    turnstileTimeoutMs: positiveInteger(env.INDEED_TURNSTILE_TIMEOUT_MS, 20000),
    browserChannel: browserChannelForTurnstile(env),
  };
}

export function proxyForPage(pageIndex, env = process.env) {
  const proxies = splitProxyUrls(env.INDEED_PROXY_URLS);
  if (proxies.length === 0) {
    return undefined;
  }
  const server = proxies[Math.max(0, pageIndex - 1) % proxies.length];
  const proxy = { server };
  if (env.INDEED_PROXY_USERNAME) {
    proxy.username = env.INDEED_PROXY_USERNAME;
  }
  if (env.INDEED_PROXY_PASSWORD) {
    proxy.password = env.INDEED_PROXY_PASSWORD;
  }
  return proxy;
}

export function redactedProxyForLog(proxy) {
  if (!proxy) {
    return undefined;
  }
  return {
    server: redactProxyServer(proxy.server),
    username: proxy.username ? '***' : undefined,
    password: proxy.password ? '***' : undefined
  };
}

function splitProxyUrls(value) {
  return String(value ?? '')
    .split(/[\n,]+/)
    .map((entry) => entry.trim())
    .filter(Boolean);
}

function truthy(value) {
  return ['1', 'true', 'yes', 'on'].includes(String(value ?? '').trim().toLowerCase());
}

function positiveInteger(value, fallback) {
  const parsed = Number.parseInt(String(value ?? ''), 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

function attr(tag, name) {
  const pattern = new RegExp(`${escapeRegex(name)}\\s*=\\s*("([^"]*)"|'([^']*)'|([^\\s>]+))`, 'i');
  const match = pattern.exec(tag ?? '');
  return decodeEntities(match?.[2] ?? match?.[3] ?? match?.[4] ?? '');
}

function jobKeyFromHref(href, baseUrl) {
  if (!href) {
    return '';
  }
  try {
    return new URL(href, baseUrl).searchParams.get('jk') || '';
  } catch {
    const match = /[?&]jk=([^&#]+)/i.exec(href);
    return match ? decodeURIComponent(match[1]) : '';
  }
}

function absoluteUrl(href, baseUrl) {
  try {
    return new URL(href, baseUrl).toString();
  } catch {
    return '';
  }
}

function followingHtml(html, start, length) {
  const before = Math.max(0, start);
  const after = Math.min(html.length, start + length + 4500);
  return html.slice(before, after);
}

function firstTitleAttribute(html) {
  const match = /<[^>]+\btitle\s*=\s*("([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>/i.exec(html ?? '');
  return decodeEntities(match?.[2] ?? match?.[3] ?? match?.[4] ?? '');
}

function firstByDataTestId(html, testId) {
  const pattern = new RegExp(
    `<[^>]+data-testid\\s*=\\s*(?:"${escapeRegex(testId)}"|'${escapeRegex(testId)}')[^>]*>([\\s\\S]*?)<\\/[^>]+>`,
    'i'
  );
  const match = pattern.exec(html ?? '');
  return match ? stripTags(match[1]) : '';
}

function firstByClass(html, className) {
  const pattern = new RegExp(
    `<[^>]+class\\s*=\\s*(?:"[^"]*${escapeRegex(className)}[^"]*"|'[^']*${escapeRegex(className)}[^']*')[^>]*>([\\s\\S]*?)<\\/[^>]+>`,
    'i'
  );
  const match = pattern.exec(html ?? '');
  return match ? stripTags(match[1]) : '';
}

function findNextUrl(html, baseUrl) {
  const taggedNext = /<a\b(?=[^>]*href\s*=)(?=[^>]*(?:data-testid\s*=\s*["']pagination-page-next["']|aria-label\s*=\s*["']Next["']|rel\s*=\s*["']next["']))[^>]*>/i.exec(html);
  if (taggedNext) {
    const href = attr(taggedNext[0], 'href');
    const next = absoluteUrl(href, baseUrl);
    if (next) {
      return next;
    }
  }

  const textNext = /<a\b(?=[^>]*href\s*=)[^>]*>[\s\S]*?\bNext\b[\s\S]*?<\/a>/i.exec(html);
  if (textNext) {
    const href = attr(textNext[0], 'href');
    const next = absoluteUrl(href, baseUrl);
    if (next) {
      return next;
    }
  }

  return null;
}

function stripTags(value) {
  return decodeEntities(
    String(value ?? '')
      .replace(/<script\b[\s\S]*?<\/script>/gi, ' ')
      .replace(/<style\b[\s\S]*?<\/style>/gi, ' ')
      .replace(/<[^>]+>/g, ' ')
  );
}

function normalizeText(value) {
  return stripTags(value).split(/\s+/).filter(Boolean).join(' ').slice(0, 160);
}

function decodeEntities(value) {
  return String(value ?? '')
    .replace(/&#(\d+);/g, (_, code) => String.fromCodePoint(Number.parseInt(code, 10)))
    .replace(/&#x([0-9a-f]+);/gi, (_, code) => String.fromCodePoint(Number.parseInt(code, 16)))
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&nbsp;/g, ' ');
}

function redactProxyServer(server) {
  return String(server ?? '').replace(/:\/\/([^/@:]+):([^/@]+)@/g, '://***:***@');
}

function escapeRegex(value) {
  return String(value).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}
