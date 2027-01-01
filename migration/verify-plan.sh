#!/usr/bin/env bash
# Test the real plan consumer without fetching the private Browser dependency.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cargo metadata --locked --no-deps --format-version 1 > "$dest/metadata.json"
python3 - "$dest" <<'PY'
import json, pathlib, sys, tomllib
dest = pathlib.Path(sys.argv[1])
packages = tomllib.loads(pathlib.Path("Cargo.lock").read_text())["package"]
metadata = json.loads((dest / "metadata.json").read_text())
package = next(p for p in metadata["packages"] if p["name"] == "laravel-testing-rs")
browser = next(d for d in package["dependencies"] if d["name"] == "laravel-browser-rs")
locked = next(p for p in packages if p["name"] == browser["name"])
assert locked["source"] == browser["source"] == "registry+https://github.com/rust-lang/crates.io-index"
assert len(locked["checksum"]) == 64
manifest = '[package]\nname="plan-contract"\nversion="0.0.0"\nedition="2024"\n[dependencies]\n'
for name in ["anyhow", "serde_json"]:
    version = next(p["version"] for p in packages if p["name"] == name)
    manifest += f'{name}="={version}"\n'
(dest / "Cargo.toml").write_text(manifest)
PY
mkdir "$dest/src"
{ cat src/plan.rs; echo "#[allow(dead_code)] mod process;"; } > "$dest/src/lib.rs"
cp src/process.rs "$dest/src/"
cargo test --manifest-path "$dest/Cargo.toml" --lib
