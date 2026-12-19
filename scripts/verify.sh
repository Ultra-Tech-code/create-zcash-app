#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

if [[ "$(uname -s)" == "Darwin" && -z "${DEVELOPER_DIR:-}" && -d "/Library/Developer/CommandLineTools" ]]; then
  export DEVELOPER_DIR="/Library/Developer/CommandLineTools"
fi

echo "=== [1/9] Checking Log Provenance & Integrity against MANIFEST ==="
./scripts/check_logs_provenance.sh

echo "=== [2/9] Running Cargo Tests ==="
cargo test --manifest-path packages/core/Cargo.toml

echo "=== [3/9] Running Cargo Clippy ==="
cargo clippy --manifest-path packages/core/Cargo.toml --all-targets -- -D warnings

echo "=== [4/9] Running SDK Tests ==="
# The SDK loads the napi addon, and the .node binary is gitignored, so a clean checkout has no
# native binding. CI builds it before testing; verify.sh must do the same or it only passes on a
# tree that was already built.
pnpm --filter @zcash-app/core build
pnpm --filter @zcash-app/sdk test

echo "=== [5/9] Running zcash-dev CLI Tests ==="
# zcash-dev imports @zcash-app/sdk, whose types live in dist/ (gitignored). Building the SDK
# first is what makes this step work from a clean checkout, not just from a used one.
# dev tests (keys-and-cli.test.mjs) import create-zcash-app's dist/ (gitignored), so build it first.
pnpm --filter @zcash-app/sdk build
pnpm --filter zcash-dev build
pnpm --filter create-zcash-app build
pnpm --filter zcash-dev test

echo "=== [6/9] Running Dashboard & Example Tests ==="
# Test dashboard node sync percentage calculation, secret redaction, status calculation, and checkout invariants
pnpm --filter @zcash-app/dashboard test
pnpm --filter example-checkout test

echo "=== [7/9] Running Release Audit ==="
pnpm --filter @zcash-app/dashboard build
node scripts/release-audit.mjs

echo "=== [8/9] Running Documentation Drift & Link Check ==="
# Verify that generated reference docs match the codebase, no CLI commands/flags in prose drift,
# and all internal links are valid. If mdbook is installed, verify the book builds cleanly.
pnpm docs:check
if command -v mdbook >/dev/null 2>&1; then
  mdbook build docs
  node scripts/docs-verify-mermaid.mjs
fi

echo "=== [9/9] Running Gitleaks Scan ==="
gitleaks git

echo "=== VERIFY SUCCESS: All 9 checks passed cleanly! ==="
