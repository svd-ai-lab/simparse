#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/simparse-ci"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$CACHE/target}"
VENV="$CACHE/venv"
mkdir -p "$CACHE"

step() { printf '\n== %s\n' "$*"; }

step "Python venv (tests/ir/requirements.txt, maturin)"
STAMP="$(cat tests/ir/requirements.txt) maturin"
if [ ! -x "$VENV/bin/python" ] || [ "$(cat "$VENV/.stamp" 2>/dev/null)" != "$STAMP" ]; then
  rm -rf "$VENV"
  if command -v uv >/dev/null 2>&1; then
    uv venv -q --python 3.12 "$VENV" || uv venv -q "$VENV"
    uv pip install -q --python "$VENV/bin/python" -r tests/ir/requirements.txt maturin
  else
    python3 -m venv "$VENV"
    "$VENV/bin/python" -m pip install -q --disable-pip-version-check -r tests/ir/requirements.txt maturin
  fi
  printf '%s' "$STAMP" > "$VENV/.stamp"
fi
PY="$VENV/bin/python"

step "IR contract tests"
"$PY" -m unittest discover -s tests/ir -p 'test_*.py'

step "cargo fmt"
cargo fmt --all -- --check
step "cargo clippy"
cargo clippy --quiet --workspace --all-targets -- -D warnings
step "cargo test"
cargo test --quiet --workspace
cargo test --quiet -p simparse-core --example ir_asset_probe
step "IR runtime check"
cargo build --quiet -p simparse-cli
"$PY" scripts/check_ir_runtime.py --cli "$CARGO_TARGET_DIR/debug/simparse"
step "Python wheel (maturin)"
"$PY" -m maturin build --quiet --manifest-path crates/simparse-py/Cargo.toml --interpreter "$PY" --out "$CACHE/wheels"
echo
echo "simparse ci: ok"
