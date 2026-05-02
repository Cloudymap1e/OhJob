#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

BASE_URL=${BASE_URL:-http://localhost:3000}

require() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "missing required command: $1" >&2
    exit 1
  }
}

require curl
require jq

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

# Import seed profile first.
YAML_CONTENT=$(cat seed/profile_master.yaml)
NOTES_CONTENT=$(cat seed/profile_notes.md)

curl -sS -X POST "$BASE_URL/profile/import" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $TOKEN" \
  -d "$(jq -nc --arg yaml "$YAML_CONTENT" --arg notes "$NOTES_CONTENT" '{yaml: $yaml, markdown_notes: $notes}')" >/dev/null

create_variant() {
  local preset="$1"
  local jd_text="$2"

  local ingest_response
  ingest_response=$(curl -sS -X POST "$BASE_URL/jobs/ingest" \
    -H "Content-Type: application/json" \
    -H "Authorization: Bearer $TOKEN" \
    -d "$(jq -nc --arg text "$jd_text" '{source_type: "text", text: $text}')")

  local job_id
  job_id=$(echo "$ingest_response" | jq -r '.job.id')

  curl -sS -X POST "$BASE_URL/tailor/generate" \
    -H "Content-Type: application/json" \
    -H "Authorization: Bearer $TOKEN" \
    -d "$(jq -nc --arg job_id "$job_id" --arg preset "$preset" '{job_id: $job_id, preset: $preset, page_limit: 1, llm_refine: false}')"
}

create_variant "software_engineer" "Need software engineer to build scalable APIs and distributed systems in Go or Java."
create_variant "backend_engineer" "Backend engineer needed with Rust, PostgreSQL, Redis, Kafka, and microservices experience."
create_variant "fullstack_engineer" "Fullstack engineer with React, TypeScript, Node.js, and REST API design required."
create_variant "ml_engineer" "ML engineer required with Python, model serving, recommendation systems, and NLP experience."
create_variant "data_engineer" "Data engineer needed for ETL pipelines, PostgreSQL optimization, and distributed processing."
create_variant "infra_devops" "DevOps engineer with Kubernetes, Docker, CI/CD, observability, and cloud infrastructure automation."
create_variant "research_engineer" "Research engineer with algorithm analysis, C++ systems, and publication-style experimentation."
create_variant "technical_pm" "Technical PM needed to coordinate roadmap, stakeholders, and engineering delivery metrics."

echo "Generated 8 core tailored variants. Visit: $BASE_URL/resumes"
