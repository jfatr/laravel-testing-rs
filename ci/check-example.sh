#!/usr/bin/env bash
# The in-repository suite includes shared runtimes relative to tests/.
set -euo pipefail
suite=${1:?expected a generated suite under tests/}
[[ "$suite" =~ ^tests/(ci_migration|migration_control)_[0-9]+\.rs$ ]]
# The standalone output must contain the same runtime and operations.
dest=$(mktemp -d)
trap 'for file in "$dest/example.rs" "$dest/example.rs.json"; do if [[ -f "$file" ]]; then unlink "$file"; fi; done; rmdir "$dest"' EXIT
php migration/migrate.php baseline/tests/ParityTest.php "$dest/example.rs" >/dev/null
cmp "$dest/example.rs.json" "$suite.json"
php -r '
$body=file_get_contents($argv[1]);
foreach (["unit/runtime.rs","browser-runtime.rs","browser-ops.rs"] as $file) {
    $include="include!(\"../migration/$file\");\n";
    $body=str_replace($include,file_get_contents("migration/$file"),$body,$count);
    if ($count!==1) throw new RuntimeException("Missing shared runtime: $file");
}
if ($body!==file_get_contents($argv[2])) throw new RuntimeException("Standalone migration differs");
' "$suite" "$dest/example.rs"
rustfmt --edition 2024 "$suite"
cmp "$suite" tests/migrated.rs
cmp "$suite.json" tests/migrated.rs.json
