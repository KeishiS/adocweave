#!/usr/bin/env bash
set -euo pipefail

cargo build --locked -p adocweave --target-dir target
export ADOCWEAVE_TEST_SERVER="$PWD/target/debug/adocweave"
cd editors/vscode

if [[ -z "${ADOCWEAVE_TEST_VSIX:-}" ]]; then
  npm ci --ignore-scripts --no-audit --no-fund
  npm run package -- --verify-determinism
  export ADOCWEAVE_TEST_VSIX="$PWD/../../target/distrib/adocweave-$(node -p 'require("./package.json").version').vsix"
  xvfb-run -a npm run test:vsix-installation
  npm run build:test
  xvfb-run -a npm run test:acquisition
else
  npm run build:test
fi
xvfb-run -a npm run test:extension
