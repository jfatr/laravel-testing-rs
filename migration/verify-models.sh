#!/bin/sh
# Writes an application's models and compiles them.
#   migration/verify-models.sh APP_ROOT
# The environment names the application's database, already migrated.
set -eu
app=$(cd "$1" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
crate=$(mktemp -d)
trap 'rm -rf "$crate"' EXIT
mkdir "$crate/src"
cat > "$crate/Cargo.toml" <<TOML
[package]
name = "models"
version = "0.0.0"
edition = "2024"
[dependencies]
laravel = { package = "laravel-rust", version = "0.5", features = ["database-postgres"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
[workspace]
TOML
printf 'pub mod dates;\npub mod enums;\npub mod fake;\npub mod models;\n' > "$crate/src/lib.rs"
php "$root/migration/models.php" "$app" "$crate/src"
# A file written by hand stays.
cp "$crate/src/dates.rs" "$crate/dates.rs"
echo '// mine' > "$crate/src/dates.rs"
php "$root/migration/models.php" "$app" "$crate/src" > /dev/null
grep -qx '// mine' "$crate/src/dates.rs"
grep -q '"written by hand"' "$crate/src/report.json"
cp "$crate/dates.rs" "$crate/src/dates.rs"
cargo check --quiet --manifest-path "$crate/Cargo.toml"
echo "models: ok"
