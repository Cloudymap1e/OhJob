import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  browserChannelForTurnstile,
  buildTurnstileSolveArgs,
  defaultTurnstileSolverScript,
  isCloudflareChallengeSnapshot,
  resolveTwoCaptchaApiKey,
  turnstileAutoSolveEnabled,
} from '../turnstile_solver.mjs';

test('resolveTwoCaptchaApiKey prefers env and falls back to local skill key file', () => {
  assert.equal(resolveTwoCaptchaApiKey({ TWO_CAPTCHA_API_KEY: 'env-key' }, () => {
    throw new Error('should not read file when env key exists');
  }), 'env-key');

  assert.equal(
    resolveTwoCaptchaApiKey(
      { HOME: '/Users/tester' },
      (path, encoding) => {
        assert.equal(path, '/Users/tester/.codex/skills/2captcha-any-captcha/.2captcha_api_key');
        assert.equal(encoding, 'utf8');
        return ' file-key\n';
      },
    ),
    'file-key',
  );

  assert.equal(resolveTwoCaptchaApiKey({ HOME: '/Users/tester' }, () => { throw new Error('missing'); }), '');
});

test('turnstile auto-solve requires both key and solver script', () => {
  const exists = (value) => value === '/Users/tester/.codex/skills/2captcha-turnstile/scripts/solve-turnstile.cjs';
  const read = () => 'local-key';
  assert.equal(turnstileAutoSolveEnabled({ HOME: '/Users/tester' }, exists, read), true);
  assert.equal(turnstileAutoSolveEnabled({ HOME: '/Users/tester' }, () => false, read), false);
  assert.equal(turnstileAutoSolveEnabled({ HOME: '/Users/tester' }, exists, () => ''), false);
});

test('defaultTurnstileSolverScript honors env override and darwin chrome defaults', () => {
  assert.equal(
    defaultTurnstileSolverScript({ INDEED_TURNSTILE_SOLVER_SCRIPT: '/tmp/solver.cjs' }, () => false),
    '/tmp/solver.cjs',
  );
  assert.equal(
    defaultTurnstileSolverScript({ HOME: '/Users/tester' }, (value) => value === '/Users/tester/.codex/skills/2captcha-turnstile/scripts/solve-turnstile.cjs'),
    '/Users/tester/.codex/skills/2captcha-turnstile/scripts/solve-turnstile.cjs',
  );
  assert.equal(defaultTurnstileSolverScript({ HOME: '/Users/tester' }, () => false), '');

  assert.equal(
    browserChannelForTurnstile({}, 'darwin', (value) => value === '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'),
    'chrome',
  );
  assert.equal(browserChannelForTurnstile({ INDEED_BROWSER_CHANNEL: 'msedge' }, 'darwin', () => true), 'msedge');
  assert.equal(browserChannelForTurnstile({ INDEED_USE_SYSTEM_CHROME: 'false' }, 'darwin', () => true), '');
  assert.equal(browserChannelForTurnstile({}, 'linux', () => true), '');
});

test('buildTurnstileSolveArgs includes managed challenge fields and json flag', () => {
  const args = buildTurnstileSolveArgs('/solver.cjs', {
    url: 'https://www.indeed.com/jobs?q=rust',
    sitekey: '0x4AAAA',
    action: 'interactive',
    data: 'ray123',
    pagedata: 'pagedata123',
    userAgent: 'UA',
  });

  assert.deepEqual(args, [
    '/solver.cjs',
    '--website-url', 'https://www.indeed.com/jobs?q=rust',
    '--website-key', '0x4AAAA',
    '--action', 'interactive',
    '--data', 'ray123',
    '--pagedata', 'pagedata123',
    '--userAgent', 'UA',
    '--json',
  ]);
});

test('isCloudflareChallengeSnapshot recognizes blocker copy', () => {
  assert.equal(
    isCloudflareChallengeSnapshot({ title: 'Just a moment...', bodyText: 'Additional Verification Required and cf-ray details' }),
    true,
  );
  assert.equal(
    isCloudflareChallengeSnapshot({ title: 'Indeed Jobs', bodyText: 'rust backend engineer jobs in Remote' }),
    false,
  );
});
