#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export AUTOLOAD_PATH="${1:?Supply Composer autoload with Laravel MCP and PHPUnit}"
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
use Laravel\Mcp\Server\Testing\TestResponse;
use Laravel\Mcp\Server\Tool;
use Laravel\Mcp\Transport\JsonRpcResponse;
require getenv('AUTOLOAD_PATH');
return new class {
    public function result(bool $error): TestResponse {
        $tool = new class extends Tool {};
        return new TestResponse($tool, JsonRpcResponse::result(1,[
            'isError'=>$error,
            'content'=>[['type'=>'text','text'=>$error ? 'missing entry' : 'saved']],
        ]));
    }
};
PHP
cat > "$dest/example.php" <<'PHP'
<?php
test('error details',function () {
    $this->result(true)->assertHasErrors(['missing'])->assertSee('entry')->assertDontSee('saved');
});
test('successful tool',function () {
    $this->result(false)->assertOk()->assertHasNoErrors()->assertSee(['saved']);
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite example
"$dest/example/run"
sed -e "s/'missing'/'absent'/" -e 's/result(false)/result(true)/' "$dest/example.php" > "$dest/wrong.php"
compile_suite wrong
if "$dest/wrong/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 2 failed' "$dest/errors"
