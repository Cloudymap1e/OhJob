#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

BASE_URL=${BASE_URL:-http://localhost:3000}

get_auth_token() {
  local email="${OHJOB_EMAIL:-owner@local.dev}"
  local password="${OHJOB_PASSWORD:-change-me-please}"
  local display_name="${OHJOB_DISPLAY_NAME:-Local Owner}"
  local response token

  response=$(curl -sS -X POST "$BASE_URL/auth/register" \
    -H "Content-Type: application/json" \
    -d "$(jq -nc --arg email "$email" --arg password "$password" --arg display_name "$display_name" '{email: $email, password: $password, display_name: $display_name}')")
  token=$(echo "$response" | jq -r '.token // empty')
  if [[ -n "$token" ]]; then
    echo "$token"
    return 0
  fi

  response=$(curl -sS -X POST "$BASE_URL/auth/login" \
    -H "Content-Type: application/json" \
    -d "$(jq -nc --arg email "$email" --arg password "$password" '{email: $email, password: $password}')")
  token=$(echo "$response" | jq -r '.token // empty')
  if [[ -z "$token" ]]; then
    echo "failed to register or login OhJob script account: $response" >&2
    return 1
  fi
  echo "$token"
}

TOKEN=$(get_auth_token)

YAML_CONTENT=$(cat seed/profile_master.yaml)
NOTES_CONTENT=$(cat seed/profile_notes.md)

curl -sS -X POST "$BASE_URL/profile/import" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $TOKEN" \
  -d "$(jq -nc --arg yaml "$YAML_CONTENT" --arg notes "$NOTES_CONTENT" '{yaml: $yaml, markdown_notes: $notes}')"
