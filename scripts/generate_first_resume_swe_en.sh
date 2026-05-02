#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
SRC_DIR="$ROOT_DIR/seed/latex"
OUT_DIR="$ROOT_DIR/artifacts/exports"

mkdir -p "$OUT_DIR"

tectonic \
  --keep-logs \
  --keep-intermediates \
  --outdir "$OUT_DIR" \
  "$SRC_DIR/first_swe_general_en.tex"

PDF_PATH="$OUT_DIR/first_swe_general_en.pdf"
if [[ -f "$PDF_PATH" ]]; then
  echo "Generated: $PDF_PATH"
else
  echo "Expected PDF not found: $PDF_PATH" >&2
  exit 1
fi
