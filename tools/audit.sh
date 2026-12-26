#!/usr/bin/env bash
# Registry and advisory data change independently of the source tree.
set -euo pipefail
cargo deny --all-features check advisories
cargo deny --manifest-path editors/zed/Cargo.toml check advisories
npm audit --omit=dev --prefix editors/vscode
npm audit --omit=dev --prefix packages/slides-helper
node tools/audit-assets.mjs
