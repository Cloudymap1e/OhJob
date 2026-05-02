#!/usr/bin/env node
import { chromium } from 'playwright-extra';
import StealthPlugin from 'puppeteer-extra-plugin-stealth';
import {
  buildIndeedSearchUrl,
  crawlerOptionsFromEnv,
  detectIndeedBlocker,
  parseSearchHtml,
  proxyForPage
} from './indeed_parser.mjs';
import {
  enableTurnstileCapture,
  solveCloudflareTurnstileOnPage,
} from './turnstile_solver.mjs';

chromium.use(StealthPlugin());

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const sourceUrl = args.sourceUrl || buildIndeedSearchUrl(args.query, args.location);
  const options = crawlerOptionsFromEnv(process.env);
  let activeContext = null;
  let activeProxyKey = '';
  const browser = await chromium.launch({
    ...(options.browserChannel ? { channel: options.browserChannel } : {}),
    headless: true,
    args: ['--disable-blink-features=AutomationControlled']
  });

  try {
    const postings = [];
    const seenPostings = new Set();
    const seenPages = new Set();
    let currentUrl = sourceUrl;
    let pageIndex = 0;
    let emptyPages = 0;

    while (currentUrl && !seenPages.has(currentUrl) && pageIndex < options.maxPages) {
      seenPages.add(currentUrl);
      pageIndex += 1;
      const proxy = proxyForPage(pageIndex, process.env);
      const proxyKey = JSON.stringify(proxy || null);
      if (!activeContext || activeProxyKey !== proxyKey) {
        await activeContext?.close().catch(() => {});
        activeContext = await newContext(browser, options, proxy);
        activeProxyKey = proxyKey;
      }

      const page = await activeContext.newPage();
      try {
        await enableTurnstileCapture(page);
        await page.goto(currentUrl, { waitUntil: 'domcontentloaded', timeout: options.pageTimeoutMs });
        await page.waitForLoadState('networkidle', { timeout: 5000 }).catch(() => {});
        let html = await page.content();
        let blocker = detectIndeedBlocker(html);
        if (blocker === 'cloudflare_verification_required' && options.turnstileAutoSolve) {
          await solveCloudflareTurnstileOnPage(page, {
            env: process.env,
            solverScript: options.turnstileSolverScript,
            timeoutMs: options.turnstileTimeoutMs,
          });
          await page.waitForLoadState('domcontentloaded', { timeout: options.pageTimeoutMs }).catch(() => {});
          await page.waitForLoadState('networkidle', { timeout: 5000 }).catch(() => {});
          html = await page.content();
          blocker = detectIndeedBlocker(html);
        }
        if (blocker) {
          throw new Error(`indeed search blocked: ${blocker}`);
        }
        const parsed = parseSearchHtml(html, currentUrl);

        let newPostings = 0;
        for (const posting of parsed.postings) {
          const key = stablePostingKey(posting.apply_url);
          if (seenPostings.has(key)) {
            continue;
          }
          seenPostings.add(key);
          postings.push(posting);
          newPostings += 1;
        }
        emptyPages = newPostings === 0 ? emptyPages + 1 : 0;
        if (emptyPages >= options.emptyPageGuard) {
          break;
        }
        currentUrl = parsed.next_url;
      } finally {
        await page.close().catch(() => {});
      }
    }

    process.stdout.write(`${JSON.stringify({ postings })}\n`);
  } finally {
    // Reusing one context preserves Cloudflare clearance cookies across result pages.
    await activeContext?.close().catch(() => {});
    await browser.close();
  }
}

async function newContext(browser, options, proxy) {
  const contextOptions = {
    locale: 'en-US',
    userAgent: options.userAgent,
    viewport: { width: 1366, height: 900 }
  };
  if (proxy) {
    contextOptions.proxy = proxy;
  }
  const context = await browser.newContext(contextOptions);
  if (options.stealth) {
    await context.addInitScript(() => {
      Object.defineProperty(navigator, 'webdriver', { get: () => undefined });
      Object.defineProperty(navigator, 'languages', { get: () => ['en-US', 'en'] });
      Object.defineProperty(navigator, 'plugins', { get: () => [1, 2, 3] });
    });
  }
  return context;
}

function stablePostingKey(applyUrl) {
  try {
    const url = new URL(applyUrl);
    return url.searchParams.get('jk') || applyUrl;
  } catch {
    return applyUrl;
  }
}

function parseArgs(argv) {
  const out = {};
  for (let idx = 0; idx < argv.length; idx += 1) {
    const arg = argv[idx];
    const next = argv[idx + 1];
    if (arg === '--query') {
      out.query = next;
      idx += 1;
    } else if (arg === '--location') {
      out.location = next;
      idx += 1;
    } else if (arg === '--source-url') {
      out.sourceUrl = next;
      idx += 1;
    }
  }
  if (!out.sourceUrl && (!out.query || !out.location)) {
    throw new Error('expected --query and --location, or --source-url');
  }
  return out;
}

main().catch((error) => {
  process.stderr.write(`${error?.message || String(error)}\n`);
  process.exitCode = 1;
});
