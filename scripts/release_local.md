# Local release

Python package releases ship as binary wheels built on local hosts. The source is available in the simparse GitHub repository. No CI runs
automatically. Build every wheel from the same commit, and remap the home
directory so build paths do not end up in the binaries.

When dependencies change (`Cargo.lock`), regenerate `THIRD_PARTY_NOTICES` with
[cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.9.2 and commit it.
It covers every crate linked into the extension on all three targets.

```sh
cargo about generate --locked --fail -c scripts/about.toml \
  -m crates/simparse-py/Cargo.toml scripts/about.hbs -o THIRD_PARTY_NOTICES
```

For macOS arm64, run the following on an Apple Silicon Mac.

```sh
export RUSTFLAGS="--remap-path-prefix=$HOME=~"

uvx --from maturin maturin build --release --locked --out dist

```

For Linux x86_64, cross-build on macOS or Linux.

```sh
export RUSTFLAGS="--remap-path-prefix=$HOME=~"
uvx --from maturin --with ziglang maturin build --release --locked --out dist \
  --zig --target x86_64-unknown-linux-gnu --compatibility manylinux2014
```

For Windows x86_64, use the Rust MSVC toolchain and Visual Studio Build Tools.

```powershell
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
uvx --from maturin maturin build --release --locked --out dist
```

Smoke-test each wheel in a fresh venv:

```sh
uv venv /tmp/sp && uv pip install --python /tmp/sp dist/<wheel>
/tmp/sp/bin/python -c "import importlib.metadata as m, simparse; print(m.version('simparse'))"
```

Collect the three wheels in `dist/` on one machine, at the release commit, then
record and later verify their hashes:

```sh
uv run --no-project python scripts/release_artifacts.py create   # prints the manifest sha256
uv run --no-project python scripts/release_artifacts.py verify --expected-sha256 <sha256>
uv publish dist/*.whl
```
