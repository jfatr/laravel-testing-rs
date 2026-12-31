#!/usr/bin/env bash
# Run a suite in a new Laravel project from nothing, as the README says, and compare it with Pest: `suite init`,
# `suite doctor`, and tests of each kind that a project has. It has data sets that PHP computes, a test without
# translation, a PHPUnit class, tests of a module outside tests/, and a test that fails.
# Usage: bash migration/verify-new-project.sh
# It needs PHP 8.4 or later with pdo_pgsql, initdb and pg_ctl, Composer, cargo and rustfmt. KEEP=1 keeps the folder.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
cleanup() { if [[ -f $work/pg/postmaster.pid ]]; then pg_ctl -D "$work/pg" -m immediate stop >/dev/null || true; fi; if [[ "${KEEP:-0}" == 1 ]]; then echo "Kept $work"; else rm -rf -- "$work"; fi; }
trap cleanup EXIT
fixtures=$PWD/migration/fixtures/assertions
fail() { echo "$1"; cat "$work/log" 2>/dev/null; exit 1; }

cargo build --locked --bin cargo-laravel-test
bin=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
cd "$work"
composer create-project laravel/laravel:^13 app --no-interaction --prefer-dist --quiet
initdb -U suite -D "$work/pg" -A trust --no-locale -E UTF8 >/dev/null
pg_ctl -D "$work/pg" -l "$work/pg.log" -o "-h '' -k $work" -w start >/dev/null
export DB_HOST="$work" DB_PORT=5432 DB_USERNAME=suite DB_CONNECTION=pgsql DB_DATABASE=new_project_testing
createdb -h "$work" -U suite new_project_testing
cd app
sed -i.bak -e 's/name="DB_CONNECTION" value="sqlite"/name="DB_CONNECTION" value="pgsql"/' -e 's/name="DB_DATABASE" value=":memory:"/name="DB_DATABASE" value="new_project_testing"/' phpunit.xml
rm -rf tests/Unit/* tests/Feature/*
composer remove --dev phpunit/phpunit --no-interaction --quiet
composer config allow-plugins.pestphp/pest-plugin true
composer require --dev pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 -W --no-interaction --quiet

# Without Octane, what is missing has a name.
if "$bin" laravel-test suite test > ../log 2>&1; then fail 'It ran without a configuration'; fi
grep -q 'suite init' ../log || fail 'A missing configuration does not name suite init'
"$bin" laravel-test suite init > ../log 2>&1 || true
if "$bin" laravel-test suite doctor > ../log 2>&1; then fail 'The doctor passed a project without Octane'; fi
grep -q 'laravel/octane' ../log || fail 'The doctor does not name laravel/octane'
composer require --dev laravel/octane:^2 --no-interaction --quiet

cat > tests/Pest.php <<'PHP'
<?php
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use function Pest\Laravel\actingAs;
pest()->extend(Tests\TestCase::class)->use(RefreshDatabase::class)->in('Feature', '../modules/*/tests');
function signIn(): User { $user = User::factory()->create(); actingAs($user); return $user; }
PHP
cp "$fixtures/Rule.php" app/
cp "$fixtures"/*Test.php tests/Feature/
cat > tests/Feature/RowsTest.php <<'PHP'
<?php
use App\Models\User;
it('counts from nothing', function () { User::factory()->create(); expect(User::count())->toBe(1); });
it('has the user of a helper', function () { signIn(); $this->assertAuthenticated(); });
it('observes an assertion from the application as an expected exception', function () {
    \App\Rule::check();
})->throws(\PHPUnit\Framework\AssertionFailedError::class, 'application denied the request');
it('reads a file of the application', function (string $file) {
    expect(is_file(base_path($file)))->toBeTrue();
})->with(fn () => collect(glob(dirname(__DIR__, 2).'/config/a*.php'))->mapWithKeys(fn ($file) => [basename($file) => 'config/'.basename($file)])->all());
it('writes in a folder of the application', function (int $n) {
    file_put_contents(resource_path('shared.txt'), $n);
    usleep(20000);
    expect((int) file_get_contents(resource_path('shared.txt')))->toBe($n);
    unlink(resource_path('shared.txt'));
})->with([1, 2, 3, 4]);
it('has a double of the files', function () {
    Illuminate\Support\Facades\File::shouldReceive('get')->once()->with('a')->andReturn('b');
    expect(Illuminate\Support\Facades\File::get('a'))->toBe('b');
});
it('compares the objects of an expected JSON', function () {
    $id = Illuminate\Support\Str::uuid();
    Illuminate\Support\Facades\Route::get('/id', fn () => ['id' => (string) $id, 'of' => ['id' => (string) $id]]);
    $this->getJson('/id')->assertJson(['of' => ['id' => $id]])->assertExactJson(['id' => $id, 'of' => ['id' => $id]]);
});
it('has the environment that it says', function () {
    app()['env'] = 'screenshots';
    expect(app()->environment())->toBe('screenshots');
});
it('has a route with a name of its own', function () {
    Illuminate\Support\Facades\Route::get('/from', fn () => redirect('/to'));
    Illuminate\Support\Facades\Route::get('/to', fn () => 'there')->name('own');
    app('router')->getRoutes()->refreshNameLookups();
    expect(route('own'))->toEndWith('/to');
    $this->followingRedirects()->get('/from')->assertOk()->assertSee('there');
});
it('calls the function that its data set names', function (string $function) { expect($function())->toBeInstanceOf(User::class); })->with(['signIn']);
class Failure extends Exception { public function context(): array { return ['raw' => 'why']; } }
it('reads the context of an exception', function () {
    expect(fn () => throw new Failure)->toThrow(function (Failure $e) { expect($e->context()['raw'])->toBe('why'); });
});
it('counts the mails that its data set says', function (int $mails) {
    Illuminate\Support\Facades\Mail::fake();
    for ($i = 0; $i < $mails; $i++) Illuminate\Support\Facades\Mail::to('a@example.org')->send(new Illuminate\Mail\Mailable);
    Illuminate\Support\Facades\Mail::assertSent(Illuminate\Mail\Mailable::class, $mails);
})->with([1, 2]);
it('checks a view without a request', function () {
    $view = $this->blade('<b>{{ $name }}</b> <i>{{ $other }}</i>', ['name' => 'Ana', 'other' => 'Eva']);
    $view->assertSee('Ana');
    $this->view('welcome')->assertSeeInOrder(['<html', '</html>'], false);
});
// The translator has no form for `extract`.
it('has no translation', function () { extract(['name' => 'Ana']); User::factory()->create(['name' => $name]); expect(User::where('name', 'Ana')->count())->toBe(1); });
it('checks an unused PHPUnit double in whole PHP', function () {
    extract(['method' => 'raw']);
    $mailer = $this->createMock(\Illuminate\Contracts\Mail\Mailer::class);
    $mailer->expects($this->once())->method($method);
    expect(true)->toBeTrue();
});
it('fails and lets the others go on', function () { extract(['two' => 2]); expect($two)->toBe(3); });
PHP
cat > tests/Feature/CoversTest.php <<'PHP'
<?php
covers(App\Models\User::class);
it('covers a class and has no translation', function () { extract(['two' => 2]); expect($two)->toBe(2); });
PHP
cat > tests/Feature/ClassTest.php <<'PHP'
<?php
namespace Tests\Feature;
use App\Models\User;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\TestCase;
class ClassTest extends TestCase
{
    use \Illuminate\Foundation\Testing\RefreshDatabase;
    protected ?User $user = null;
    protected function setUp(): void { parent::setUp(); $this->user = User::factory()->create(); }
    public function test_it_has_its_user(): void { $this->assertDatabaseCount('users', 1); $this->assertModelExists($this->user); }
    public static function pages(): array { return ['home' => ['/', 200], 'none' => ['/none', 404]]; }
    public function test_a_double_of_phpunit(): void
    {
        $mailer = $this->createMock(\Illuminate\Contracts\Mail\Mailer::class);
        $mailer->expects($this->once())->method('raw')->with('hi');
        $mailer->raw('hi', fn () => null);
    }
    #[DataProvider('pages')]
    public function test_a_page(string $page, int $status): void { $this->actingAs($this->user)->get($page)->assertStatus($status); }
}
PHP
mkdir -p modules/shop/tests
cat > modules/shop/tests/ShopTest.php <<'PHP'
<?php
it('is the test of a module', function () { $this->get('/')->assertOk(); });
PHP
mkdir -p modules/tests modules/team/shop/tests tests/Unit
for file in modules/tests/ZeroTest.php modules/team/shop/tests/DeepTest.php tests/Unit/broken.spec.php tests/smoke.php; do
    echo "<?php it('selects $file', function () { expect(1)->toBe(2); });" > "$file"
done
php <<'PHP'
<?php
$xml = file_get_contents('phpunit.xml');
$entries = <<<'XML'
<testsuites>
    <testsuite name="Modules"><directory>modules/**/tests</directory></testsuite>
    <testsuite name="Extra"><directory suffix='.spec.php'>tests/Unit</directory><file>tests/smoke.php</file></testsuite>
XML;
file_put_contents('phpunit.xml', str_replace('<testsuites>', $entries, $xml));
PHP

rm -f laravel-testing.toml
"$bin" laravel-test suite init > ../log 2>&1 || fail 'suite init failed'
"$bin" laravel-test suite doctor > ../log 2>&1 || fail 'suite doctor found something'

# Both run the same cases with the same results.
compare() {
    vendor/bin/pest --log-junit ../pest.xml > ../pest.log 2>&1 || true
    if "$bin" laravel-test suite test > ../log 2>&1; then fail 'A test that fails passed'; fi
    php ../compare.php ../pest.xml ../log || fail "Pest and Rust differ on $1"
}
cat > ../compare.php <<'PHP'
<?php
// Every case of Pest, with its result, is a line of the log.
$log = file_get_contents($argv[2]);
$cases = 0;
foreach (simplexml_load_file($argv[1])->xpath('//testcase') as $case) {
    ++$cases;
    $result = isset($case->failure) || isset($case->error) ? 'FAIL' : (isset($case->skipped) ? 'SKIP' : 'PASS');
    // Of a PHPUnit class, Pest writes the name of the class, and the words of the method.
    $file = explode('::', (string) $case['file'])[0];
    if (!str_ends_with($file, '.php')) $file = lcfirst(strtr((string) $case['class'], '\\', '/')).'.php';
    $name = preg_quote((string) $case['name'], '~');
    if (!preg_match("~^$result +[\d.]+ s  ".preg_quote(str_replace(getcwd().'/', '', $file), '~').": .*$name\$~mi", $log)) { echo "$result $file: $case[name]\n"; exit(1); }
}
if (!preg_match('~^\*\*Rust suite\*\* (\d+) passed, (\d+) skipped, (\d+) failed~m', $log, $found) || $found[1] + $found[2] + $found[3] !== $cases || $cases !== 69) { echo "$cases cases in Pest\n"; exit(1); }
if (!str_contains($log, 'scheduled to run whole in PHP')) { echo "Nothing ran whole\n"; exit(1); }
PHP
compare PostgreSQL
grep -qF 'wrong exception type: PHPUnit\Framework\AssertionFailedError, expected DomainException: application denied the request' ../log || fail 'toThrow() does not say the exception that came'
grep -qF 'wrong exception message: no such año, expected yes' ../log || fail 'toThrow() does not say the message that came'
echo 'Verified a new project on PostgreSQL against Pest'
