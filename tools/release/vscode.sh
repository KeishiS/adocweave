#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
  --integration)
    # A PR must exercise its own package, even if the caller has a VSIX set.
    unset ADOCWEAVE_TEST_VSIX
    ;;
  "") ;;
  *) echo "Usage: bash tools/release/vscode.sh [--integration]" >&2; exit 2 ;;
esac

cargo build --locked -p adocweave --target-dir target
export ADOCWEAVE_TEST_SERVER="$PWD/target/debug/adocweave"
cd editors/vscode

if [[ -z "${ADOCWEAVE_TEST_VSIX:-}" ]]; then
  npm ci --ignore-scripts --no-audit --no-fund
  if [[ "${1:-}" == --integration ]]; then
    npm run package
  else
    npm run package -- --verify-determinism
  fi
fi
npm run build:test

# Keep the profile socket path short. The outer cleanup also runs if the
# editor stops responding before the test runner can remove its profile.
run_host() (
  # Do not let a terminal opened by VS Code redirect its CLI to another instance.
  unset VSCODE_IPC_HOOK_CLI VSCODE_PORTABLE VSCODE_EXTENSIONS
  export TMPDIR
  TMPDIR="$(mktemp -d /tmp/adocweave.XXXXXXXX)"
  trap 'rm -rf -- "$TMPDIR"' EXIT
  if [[ -n "${BROWSER_FONTS:-}" ]]; then export FONTCONFIG_FILE="$BROWSER_FONTS"; fi
  if [[ -n "${NIX_LD:-}" && -n "${VSCODE_LIBRARIES:-}" ]]; then
    export NIX_LD_LIBRARY_PATH="$VSCODE_LIBRARIES${NIX_LD_LIBRARY_PATH:+:$NIX_LD_LIBRARY_PATH}"
  fi
  timeout --signal=INT --kill-after=15s 5m xvfb-run -a npm run "$@"
)

if [[ "${1:-}" == --integration || -n "${ADOCWEAVE_TEST_VSIX:-}" ]]; then
  run_host test:vsix-installation -- --activation-only
else
  run_host test:vsix-installation
  run_host test:acquisition
fi
