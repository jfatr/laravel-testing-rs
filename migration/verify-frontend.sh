#!/usr/bin/env bash
# Sourced by verify-browser.sh, sharing the Chromium driver and temporary crate.
mkdir -p "$dest/tests/support"
export LARAVEL_TEST_PROJECT_NAMES="$PWD/migration/fixtures/project-names.json"
cat > "$dest/RoleTest.php" <<'PHP'
<?php
use Illuminate\Support\Facades\{Http, Mail as Outbox, Storage};
test('frontend role', function(): void {
    Outbox::fake();
    Storage::fake('assets');
    Http::fake();
    $tab = visit($this->frontendSignInEntrypoint());
    $owner = $this->browsingAsMember($tab, 'owner@example.test', ['reports']);
    expect($tab->text('#status'))->toBe('owner reports');
});
test('frontend relative', function(): void {
    $tab = visit($this->frontendUrl(\Tests\Pages\Panel::DETAILS));
    $tab->assertVisible('#selection');
});
test('frontend variable path', function(): void {
    $label='chosen';
    $path='details.html?label='.$label;
    $tab=visit($this->frontendUrl($path));
    expect($tab->text('#selection'))->toBe('second?label=chosen');
});
PHP
translator="$PWD/migration/migrate.php"
(
    cd "$dest"
    status=0
    php "$translator" RoleTest.php absent.rs || status=$?
    test "$status" = 2
    python3 - <<'PY'
import json
from pathlib import Path
cases = json.loads(Path("absent.rs.json").read_text())["cases"]
assert cases[0]["reason"].endswith("missing tests/support/browser_roles.rs")
assert cases[1]["status"] == "generated"
PY
    cat > tests/support/browser_roles.rs <<'RUST'
pub async fn sign_in(_: &crate::TestApp, page: &crate::laravel_browser::Page, role: &str,
    email: Option<&str>, modules: &[&str]) -> Result<(), String> {
    assert_eq!(role, "browsingAsMember");
    assert_eq!(email, Some("owner@example.test"));
    assert!(matches!(modules, ["reports"] | ["reports", "exports"]));
    page.click("#choose-owner").await;
    assert_eq!(page.text("#status").await, "owner reports");
    Ok(())
}
RUST
    cat > ModelTest.php <<'PHP'
<?php
test('frontend model', function () {
    $screen = visit($this->frontendSignInEntrypoint());
    $modules = ['reports'];
    $address = 'owner@example.test';
    $owner = $this->browsingAsMember(page: $screen, modules: [...$modules, 'exports'], email: $address);
    expect($owner->fresh()->name)->toBe('owner@example.test');
    $owner->forceDelete();
    $this->parkBrowserPage($screen);
});
PHP
    LARAVEL_TEST_ROLE_MODELS=1 php "$translator" ModelTest.php model.rs
    php "$translator" RoleTest.php roles.rs
    for change in 's/assets/..\/other/' 's/Http::fake();/Http::fake([]);/' 's/($tab, /($other, /' 's/AsMember/Unknown/' 's/Outbox::fake();/Other::fake();/' 's/expect($tab/Http::fake(); expect($tab/' 's/expect($tab/expect($owner/'; do
        sed "$change" RoleTest.php > Bad.php
        rm -f bad.rs bad.rs.json
        status=0
        php "$translator" Bad.php bad.rs || status=$?
        test "$status" = 2 && ! grep -q 'fn pest_1_' bad.rs || exit 1
    done
)
cat > "$dest/router.php" <<'PHP'
<?php
use Illuminate\Support\Facades\{Facade,Mail,Http,Storage};
$path = parse_url($_SERVER['REQUEST_URI'],PHP_URL_PATH);
if ($path==='/account') {
    $db = new PDO('sqlite:'.dirname(getenv('LARAVEL_TEST_EFFECTS')).'/accounts.sqlite');
    $name = $db->query('SELECT name FROM accounts')->fetchColumn();
    $db->exec("UPDATE accounts SET name='seen'");
    echo '<div id="name">'.htmlspecialchars($name).'</div>';
    return;
}
if (!in_array($path,['/api/auth/csrf','/selected'],true)) return false;
require getenv('BRIDGE_ROOT').'/php/vendor/autoload.php';
$app = new Illuminate\Foundation\Application(__DIR__);
$app->instance('env','testing');
$app->instance('config',new Illuminate\Config\Repository(['mail'=>['default'=>'array'],'queue'=>['default'=>'sync']]));
$app->register(Illuminate\Mail\MailServiceProvider::class);
$app->register(Illuminate\Queue\QueueServiceProvider::class);
Facade::setFacadeApplication($app);
TestingBridge\Bridge::install($app);
class Welcome extends Illuminate\Mail\Mailable {}
if ($path==='/api/auth/csrf') {
    if (!Http::get('https://fixture.invalid/status')->ok()) throw new RuntimeException('HTTP fake');
    Storage::disk('assets')->put('report','reports');
    echo '<form method="post" action="/selected"><button id="choose-owner" name="role" value="owner">Owner</button></form>';
} elseif (($_POST['role']??'')==='owner') {
    Mail::to('owner@example.test')->send(new Welcome());
    echo '<div id="status">owner '.Storage::disk('assets')->get('report').'</div>';
}
PHP
