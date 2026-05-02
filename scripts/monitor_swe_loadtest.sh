#!/usr/bin/env bash
set -euo pipefail

BASE="${OHJOB_VALIDATION_DIR:-artifacts/validation/swe-loadtest}"
LATEST="$(ls -1t "$BASE"/*.json 2>/dev/null | head -1 || true)"
if [[ -z "$LATEST" ]]; then
  echo "no swe load-test JSON found under $BASE"
  exit 0
fi

node - "$LATEST" <<'NODE'
const fs = require('fs');
const file = process.argv[2];
const data = JSON.parse(fs.readFileSync(file, 'utf8'));
console.log(JSON.stringify({ file, summary: data.summary ?? null }, null, 2));
NODE

if [[ -x "scripts/2captcha_balance.mjs" ]]; then
  node scripts/2captcha_balance.mjs 2>/dev/null || true
fi
