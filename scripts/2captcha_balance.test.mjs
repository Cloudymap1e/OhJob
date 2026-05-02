import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { normalizeBalanceResponse, formatBalanceStatus, resolveApiKey } from './2captcha_balance.mjs';

test('normalizeBalanceResponse marks zero balance as zero_credit', () => {
  assert.deepEqual(normalizeBalanceResponse({ errorId: 0, balance: 0 }), {
    ok: true,
    balance: 0,
    status: 'zero_credit',
  });
});

test('normalizeBalanceResponse marks positive balance as available', () => {
  assert.deepEqual(normalizeBalanceResponse({ errorId: 0, balance: 1.25 }), {
    ok: true,
    balance: 1.25,
    status: 'available',
  });
});

test('normalizeBalanceResponse surfaces api errors', () => {
  assert.deepEqual(normalizeBalanceResponse({ errorId: 1, errorCode: 'ERROR_KEY_DOES_NOT_EXIST' }), {
    ok: false,
    status: 'error',
    error: 'ERROR_KEY_DOES_NOT_EXIST',
  });
});

test('formatBalanceStatus renders missing key and zero credit warnings', () => {
  assert.equal(formatBalanceStatus({ ok: false, status: 'missing_key' }), '2captcha: key missing');
  assert.equal(formatBalanceStatus({ ok: true, status: 'zero_credit', balance: 0 }), '2captcha: credit 0');
});

test('resolveApiKey prefers env then local key file fallback', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), '2captcha-key-'));
  const keyPath = path.join(dir, '.2captcha_api_key');
  fs.writeFileSync(keyPath, 'file-key\n', 'utf8');

  assert.equal(resolveApiKey({ TWO_CAPTCHA_API_KEY: 'env-key' }, keyPath), 'env-key');
  assert.equal(resolveApiKey({}, keyPath), 'file-key');
  assert.equal(resolveApiKey({}, path.join(dir, 'missing')), '');
});
