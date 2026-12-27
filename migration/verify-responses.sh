#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export AUTOLOAD_PATH="${1:?Supply Composer autoload with Laravel, PHPUnit and Laravel JSON API Testing}"
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
use Illuminate\Http\Response;
use LaravelJsonApi\Testing\TestResponse;
require getenv('AUTOLOAD_PATH');
return new class {
    public function jsonApi() { return new \LaravelJsonApi\Testing\TestBuilder(new class('testQuery') extends \PHPUnit\Framework\TestCase {}); }
    public function resource($builder) {
        return (new ReflectionProperty($builder,'expectedResourceType'))->getValue($builder);
    }
    public function document(string $body,int $status=200): TestResponse {
        return new TestResponse(new Response($body,$status,['Content-Type'=>'application/vnd.api+json']),'posts');
    }
};
PHP
cat > "$dest/example.php" <<'PHP'
<?php
test('builder after a query',function () {
    $request = $this->jsonApi()->query(['page'=>['number'=>1]]);
    $configured = $request->expects('posts');
    expect($configured)->toBe($request);
    expect($this->resource($configured))->toBe('posts');
});
test('accepted with empty body',function () {
    $expected = 202;
    $this->document('',202)->assertStatus($expected === 202 ? 202 : 500)->assertNoContent(202);
});
test('single resource',function () {
    $response = $this->document('{"data":{"type":"posts","id":"7"}}')->assertFetchedOne(['type'=>'posts','id'=>'7']);
    $response->assertJson(fn($json)=>$json->where('data.type','posts')->has('data.id')->etc());
    expect($response->assertOk()->json('data'))->toHaveKeys(['type','id'])->not->toHaveKeys(['links','meta']);
});
test('collection',function () {
    $this->document('{"data":[{"type":"posts","id":"2"}]}')->assertFetchedMany([['type'=>'posts','id'=>'2']])
        ->assertJsonCount(1,'data')->assertJsonFragment(['id'=>'2']);
});
test('errors',function () {
    $this->document('{"errors":[{"status":"422","title":"Invalid"}]}',422)
        ->assertHasError(422,['title'=>'Invalid'])->assertJsonCount(1);
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite example
"$dest/example/run"
sed -e "s/expects('posts')/expects('comments')/" -e "s/assertNoContent(202)/assertNoContent(204)/" -e "s/'id'=>'7'/'id'=>'8'/" -e "s/Count(1,'data')/Count(2,'data')/" -e "s/'title'=>'Invalid'/'title'=>'Other'/" "$dest/example.php" > "$dest/bad.php"
compile_suite bad
if "$dest/bad/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q '0 passed; 5 failed' "$dest/log"
grep -q 'assertJsonCount at PHP line' "$dest/log"
