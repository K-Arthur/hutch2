#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

echo "== receipt =="
echo "commit: $(git rev-parse --short HEAD)"
echo "rust: $(rustc --version)"
echo "cargo: $(cargo --version)"
echo "python: $(python3 --version)"

echo "== format =="
cargo fmt --all -- --check

echo "== lint =="
cargo clippy --workspace --all-targets -- -D warnings

echo "== typecheck =="
cargo check --workspace --all-targets

echo "== unit tests =="
cargo test --workspace

echo "== size limits =="
python3 scripts/check_limits.py

echo "== dependency manifest =="
python3 scripts/check_deps.py

echo "== contract versions =="
python3 scripts/check_versions.py

echo "== performance harness =="
python3 scripts/perf/check_harness.py

echo "ALL CHECKS PASSED"
