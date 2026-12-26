#!/usr/bin/env bash
# Writes licenses/DEPENDENCIES.txt again, with the notices of every library in the app. Run it when
# Cargo.lock changes. Needs cargo-about (`cargo install cargo-about`).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
"${CARGO_ABOUT:-cargo-about}" generate --locked --workspace -c about.toml \
  licenses/template.hbs -o licenses/DEPENDENCIES.txt
