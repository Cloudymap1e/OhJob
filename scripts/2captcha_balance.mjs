#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';

const DEFAULT_KEY_PATH = process.env.TWO_CAPTCHA_API_KEY_FILE || '';

export function resolveApiKey(env = process.env, keyPath = env.TWO_CAPTCHA_API_KEY_FILE || DEFAULT_KEY_PATH) {
  const envKey = String(env.TWO_CAPTCHA_API_KEY || '').trim();
  if (envKey) {
    return envKey;
  }
  if (!keyPath) {
    return '';
  }
  try {
    return fs.readFileSync(keyPath, 'utf8').trim();
  } catch {
    return '';
  }
}

export function normalizeBalanceResponse(payload) {
  if (!payload || typeof payload !== 'object') {
    return { ok: false, status: 'error', error: 'invalid_response' };
  }
  if (payload.errorId && payload.errorId !== 0) {
    return {
      ok: false,
      status: 'error',
      error: payload.errorCode || payload.errorDescription || 'unknown_error',
    };
  }
  const numericBalance = Number(payload.balance ?? 0);
  if (!Number.isFinite(numericBalance)) {
    return { ok: false, status: 'error', error: 'invalid_balance' };
  }
  return {
    ok: true,
    balance: numericBalance,
    status: numericBalance <= 0 ? 'zero_credit' : 'available',
  };
}

export function formatBalanceStatus(result) {
  if (!result?.ok) {
    if (result?.status === 'missing_key') {
      return '2captcha: key missing';
    }
    return `2captcha: ${result?.error || result?.status || 'error'}`;
  }
  if (result.status === 'zero_credit') {
    return '2captcha: credit 0';
  }
  return `2captcha: credit ${result.balance}`;
}

async function fetchBalance(apiKey) {
  const response = await fetch('https://api.2captcha.com/getBalance', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ clientKey: apiKey }),
  });
  const text = await response.text();
  let payload;
  try {
    payload = JSON.parse(text);
  } catch {
    throw new Error(`invalid_json ${text}`);
  }
  if (!response.ok) {
    throw new Error(`http_${response.status}`);
  }
  return normalizeBalanceResponse(payload);
}

async function main() {
  const apiKey = resolveApiKey();
  const jsonMode = process.argv.includes('--json');
  const result = apiKey ? await fetchBalance(apiKey) : { ok: false, status: 'missing_key' };
  if (jsonMode) {
    process.stdout.write(`${JSON.stringify(result, null, 2)}\n`);
  } else {
    process.stdout.write(`${formatBalanceStatus(result)}\n`);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    process.stderr.write(`${error?.message || String(error)}\n`);
    process.exit(1);
  });
}

function fileURLToPath(url) {
  return new URL(url).pathname;
}
