#!/usr/bin/env bash
# Test the real plan consumer without fetching the private Browser dependency.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cargo metadata --locked --no-deps --format-version 1 > "$dest/metadata.json"
python3 - "$dest" <<'PY'
import json, pathlib, re, sys, tomllib
dest = pathlib.Path(sys.argv[1])
packages = tomllib.loads(pathlib.Path("Cargo.lock").read_text())["package"]
metadata = json.loads((dest / "metadata.json").read_text())
package = next(p for p in metadata["packages"] if p["name"] == "laravel-testing-rs")
browser = next(d for d in package["dependencies"] if d["name"] == "laravel-browser-rs")
locked = next(p for p in packages if p["name"] == browser["name"])
if browser["source"] == "registry+https://github.com/rust-lang/crates.io-index":
    assert locked["source"] == browser["source"]
    assert re.fullmatch(r"[0-9a-f]{64}", locked["checksum"])
else:
    # Until a release has what this crate needs, only one exact commit of its own repository.
    commit = re.fullmatch(r"git\+https://github\.com/jfatr/laravel-browser-rs\?rev=([0-9a-f]{40})", browser["source"])
    assert commit, browser["source"]
    assert locked["source"] == f"{browser['source']}#{commit[1]}"
manifest = '[package]\nname="plan-contract"\nversion="0.0.0"\nedition="2024"\n[dependencies]\n'
for name in ["anyhow", "serde_json"]:
    version = next(p["version"] for p in packages if p["name"] == name)
    manifest += f'{name}="={version}"\n'
(dest / "Cargo.toml").write_text(manifest)
PY
mkdir "$dest/src"
cp src/plan.rs "$dest/src/lib.rs"
cargo test --manifest-path "$dest/Cargo.toml" --lib
