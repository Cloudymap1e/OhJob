import { execFile as execFileCallback } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { promisify } from 'node:util';

const execFile = promisify(execFileCallback);
const DEFAULT_TURNSTILE_TIMEOUT_MS = 20_000;
const CHROME_EXECUTABLE_PATH = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';

export function resolveTwoCaptchaApiKey(env = process.env, readFileSync = fs.readFileSync) {
  const envKey = String(env.TWO_CAPTCHA_API_KEY || '').trim();
  if (envKey) {
    return envKey;
  }

  const home = String(env.HOME || '').trim();
  if (!home) {
    return '';
  }

  try {
    return String(
      readFileSync(
        path.join(home, '.codex', 'skills', '2captcha-any-captcha', '.2captcha_api_key'),
        'utf8',
      ),
    ).trim();
  } catch {
    return '';
  }
}

export function defaultTurnstileSolverScript(env = process.env, existsSync = fs.existsSync) {
  const explicit = String(env.INDEED_TURNSTILE_SOLVER_SCRIPT || '').trim();
  if (explicit) {
    return explicit;
  }

  const home = String(env.HOME || '').trim();
  if (!home) {
    return '';
  }

  const candidate = path.join(
    home,
    '.codex',
    'skills',
    '2captcha-turnstile',
    'scripts',
    'solve-turnstile.cjs',
  );
  return existsSync(candidate) ? candidate : '';
}

export function turnstileAutoSolveEnabled(
  env = process.env,
  existsSync = fs.existsSync,
  readFileSync = fs.readFileSync,
) {
  return Boolean(resolveTwoCaptchaApiKey(env, readFileSync) && defaultTurnstileSolverScript(env, existsSync));
}

export function browserChannelForTurnstile(
  env = process.env,
  platform = process.platform,
  existsSync = fs.existsSync,
) {
  const explicit = String(env.INDEED_BROWSER_CHANNEL || '').trim();
  if (explicit) {
    return explicit;
  }

  const useSystemChrome = String(env.INDEED_USE_SYSTEM_CHROME || '').trim().toLowerCase();
  if (['0', 'false', 'no', 'off'].includes(useSystemChrome)) {
    return '';
  }

  // Cloudflare accepted the 2Captcha-managed Turnstile token in real Chrome during live
  // repro, while the same token stayed blocked under Playwright's bundled Chromium shell.
  // Prefer the installed Chrome channel on macOS when available, but keep env override/fallbacks.
  if (platform === 'darwin' && existsSync(CHROME_EXECUTABLE_PATH)) {
    return 'chrome';
  }

  return '';
}

export function buildTurnstileSolveArgs(scriptPath, params) {
  const args = [scriptPath, '--website-url', params.url, '--website-key', params.sitekey];

  if (params.action) {
    args.push('--action', params.action);
  }
  if (params.data) {
    args.push('--data', params.data);
  }
  if (params.pagedata) {
    args.push('--pagedata', params.pagedata);
  }
  if (params.userAgent) {
    args.push('--userAgent', params.userAgent);
  }

  args.push('--json');
  return args;
}

export function isCloudflareChallengeSnapshot({ title = '', bodyText = '' } = {}) {
  const haystack = `${title} ${bodyText}`.toLowerCase();
  return (
    haystack.includes('additional verification required') ||
    (haystack.includes('just a moment') && haystack.includes('cf-ray'))
  );
}

export async function enableTurnstileCapture(page) {
  await page.addInitScript(() => {
    window.__rwTurnstile = { renders: [], callback: null };
    const hook = () => {
      if (!window.turnstile || window.turnstile.__rwHooked) {
        return false;
      }
      const original = window.turnstile.render;
      window.turnstile.render = (container, params = {}) => {
        window.__rwTurnstile.callback =
          typeof params.callback === 'function' ? params.callback : null;
        window.__rwTurnstile.renders.push({
          sitekey: params.sitekey || null,
          action: params.action || null,
          data: params.cData || null,
          pagedata: params.chlPageData || null,
          hasCallback: typeof params.callback === 'function',
          userAgent: navigator.userAgent,
          url: location.href,
        });
        return original(container, params);
      };
      window.turnstile.__rwHooked = true;
      return true;
    };
    const timer = setInterval(() => {
      try {
        if (hook()) {
          clearInterval(timer);
        }
      } catch {}
    }, 10);
  });
}

export async function capturedTurnstileParams(page) {
  return page.evaluate(() => {
    const captured = window.__rwTurnstile?.renders?.[0];
    if (captured?.sitekey) {
      return captured;
    }

    const widget = document.querySelector('[data-sitekey], .cf-turnstile');
    if (!widget) {
      return null;
    }

    return {
      sitekey: widget.getAttribute('data-sitekey') || null,
      action: widget.getAttribute('data-action') || null,
      data: widget.getAttribute('data-cdata') || null,
      pagedata: widget.getAttribute('data-pagedata') || null,
      hasCallback: false,
      userAgent: navigator.userAgent,
      url: location.href,
    };
  });
}

export async function solveTurnstile(params, options = {}) {
  const env = options.env || process.env;
  const solverScript =
    options.solverScript || defaultTurnstileSolverScript(env, fs.existsSync);
  const apiKey = resolveTwoCaptchaApiKey(env, fs.readFileSync);

  if (!solverScript) {
    throw new Error('turnstile solver script is unavailable');
  }
  if (!apiKey) {
    throw new Error('TWO_CAPTCHA_API_KEY is unavailable');
  }

  const args = buildTurnstileSolveArgs(solverScript, params);
  const { stdout } = await execFile('node', args, {
    env: {
      ...env,
      TWO_CAPTCHA_API_KEY: apiKey,
    },
    maxBuffer: 10 * 1024 * 1024,
  });
  const solved = JSON.parse(stdout);
  if (!solved?.token) {
    throw new Error(`turnstile solver returned no token: ${stdout}`);
  }
  return solved;
}

export async function applyTurnstileToken(page, token) {
  await page.evaluate((solvedToken) => {
    if (window.__rwTurnstile?.callback) {
      try {
        window.__rwTurnstile.callback(solvedToken);
      } catch {}
    }

    for (const selector of [
      'input[name="cf-turnstile-response"]',
      'textarea[name="cf-turnstile-response"]',
      'textarea[name="g-recaptcha-response"]',
    ]) {
      const element = document.querySelector(selector);
      if (!element) {
        continue;
      }
      element.value = solvedToken;
      element.dispatchEvent(new Event('input', { bubbles: true }));
      element.dispatchEvent(new Event('change', { bubbles: true }));
    }
  }, token);
}

export async function waitForChallengeClear(
  page,
  timeoutMs = DEFAULT_TURNSTILE_TIMEOUT_MS,
) {
  try {
    await page.waitForFunction(
      () => {
        const title = document.title || '';
        const bodyText = document.body?.innerText || '';
        return !/Additional Verification Required|Just a moment|cf-ray/i.test(
          `${title} ${bodyText}`,
        );
      },
      { timeout: timeoutMs },
    );
    return true;
  } catch {
    return false;
  }
}

export async function solveCloudflareTurnstileOnPage(page, options = {}) {
  const params = await capturedTurnstileParams(page);
  if (!params?.sitekey) {
    throw new Error('cloudflare challenge detected but no turnstile params were captured');
  }

  const solved = await solveTurnstile(params, options);
  await applyTurnstileToken(page, solved.token);

  const cleared = await waitForChallengeClear(
    page,
    options.timeoutMs || DEFAULT_TURNSTILE_TIMEOUT_MS,
  );
  if (!cleared) {
    throw new Error('cloudflare turnstile solve did not clear challenge');
  }

  return solved;
}
