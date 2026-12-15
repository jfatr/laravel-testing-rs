#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
use App\Account;
beforeEach(function () {
    $this->account = Account::factory()->create(name: 'first');
    $this->actingAs($this->account);
});
afterEach(function () { $this->resetUser(); });
describe('nested', function () {
    beforeEach(function () {
        $this->account->name = 'second';
    });
    it('keeps object identity', function () {
        expect($this->user())->toBe($this->account)
            ->and($this->user()->name)->toBe('second');
    });
});
it('has independent state', function () {
    expect($this->user()->name)->toBe('first');
});
PHP
cat > "$dest/service.php" <<'PHP'
<?php
namespace App;
final class Account {
    public function __construct(public string $name = '') {}
    public static function factory(): self { return new self; }
    public function create(string $name): self { return new self($name); }
}
return new class {
    public Account $account;
    private ?Account $current = null;
    public function user(): Account { return $this->current; }
    public function actingAs(Account $account): void { $this->current = $account; }
    public function resetUser(): void {
        file_put_contents(getenv('CLEANUP_LOG'),$this->user()->name."\n",FILE_APPEND|LOCK_EX);
        $this->current = null;
    }
};
PHP
export UNIT_BOOTSTRAP="$dest/service.php" CLEANUP_LOG="$dest/cleanup"
php migration/unit.php "$dest/ExampleTest.php" "$dest/out"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
printf 'first\nsecond\n' > "$dest/expected"
sort "$CLEANUP_LOG" | cmp - "$dest/expected"
: > "$CLEANUP_LOG"
sed "s/toBe('second')/toBe('wrong')/" "$dest/ExampleTest.php" > "$dest/BadTest.php"
php migration/unit.php "$dest/BadTest.php" "$dest/bad"
rustc --edition 2021 --test -D warnings "$dest/bad/tests.rs" -o "$dest/bad/run"
if "$dest/bad/run" > "$dest/log"; then exit 1; fi
grep -q '1 passed; 1 failed' "$dest/log"
sort "$CLEANUP_LOG" | cmp - "$dest/expected"
echo 'Verified cleanup on success and failure.'
