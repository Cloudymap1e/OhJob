#!/usr/bin/env sh
set -eu
cat <<'JSON'
{
  "postings": [
    {
      "company": "Acme Systems",
      "title": "Rust Backend Engineer",
      "apply_url": "https://www.indeed.com/rc/clk?jk=abc123&from=serp&vjs=3",
      "source_url": "https://www.indeed.com/jobs?q=rust+backend+engineer&l=Remote&sort=date"
    },
    {
      "company": "Acme Systems Duplicate",
      "title": "Rust Backend Engineer Duplicate",
      "apply_url": "https://www.indeed.com/viewjob?jk=abc123&utm_source=duplicate",
      "source_url": "https://www.indeed.com/jobs?q=rust+backend+engineer&l=Remote&sort=date"
    },
    {
      "company": "Globex",
      "title": "Senior Platform Engineer",
      "apply_url": "https://www.indeed.com/viewjob?jk=def456",
      "source_url": "https://www.indeed.com/jobs?q=rust+backend+engineer&l=Remote&sort=date"
    }
  ]
}
JSON
