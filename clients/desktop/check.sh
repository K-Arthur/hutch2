#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

echo "== design tokens =="
python3 clients/desktop/tools/check_tokens.py

echo "== contrast =="
python3 clients/desktop/tools/check_contrast.py

echo "== icons =="
python3 clients/desktop/tools/check_icons.py

echo "DESIGN CHECKS PASSED"
