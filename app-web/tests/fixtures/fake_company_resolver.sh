#!/usr/bin/env sh
set -eu
company=""
website_hint=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --company)
      company="$2"
      shift 2
      ;;
    --website-hint)
      website_hint="$2"
      shift 2
      ;;
    *)
      shift
      ;;
  esac
done

if printf '%s' "$website_hint" | grep -Eq '^https?://'; then
  cat <<JSON
{"resolved":{"company":"$company","source_url":"$website_hint","adapter":"generic","resolution_method":"website_hint_probe"}}
JSON
  exit 0
fi

case "$company" in
  "OpenAI")
    cat <<'JSON'
{"resolved":{"company":"OpenAI","source_url":"https://jobs.lever.co/openai","adapter":"lever","resolution_method":"ats_slug_guess"}}
JSON
    ;;
  "Anthropic")
    cat <<'JSON'
{"resolved":{"company":"Anthropic","source_url":"https://jobs.ashbyhq.com/anthropic","adapter":"ashby","resolution_method":"website_hint_probe"}}
JSON
    ;;
  *)
    cat <<JSON
{"unresolved":{"company":"$company","reason":"no_verified_source_for_${website_hint:-unknown}"}}
JSON
    ;;
esac
