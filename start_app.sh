#!/usr/bin/env bash
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$PROJECT_ROOT"

echo "hc is a command-line app. Running the local CLI help:"
if [[ "$#" -eq 0 ]]; then
  exec cargo run -- --help
fi

exec cargo run -- "$@"
