#!/usr/bin/env bash
# Execute generated Rust against a local DOM using the locked Playwright version.
# The public fixture supplies only the page handle and the async runtime boundary.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
mkdir "$dest/src" "$dest/driver"
ln -s "$(command -v node)" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
test -f "$dest/driver/package/cli.js"
export PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1
cat > "$dest/Panel.php" <<'PHP'
<?php
namespace Tests\Pages;
abstract class Controls {
    public function __construct(protected readonly \Pest\Browser\Api\PendingAwaitablePage $page) {}
    protected static function row(int $index): string {
        return "[data-row=\"$index\"]";
    }
    protected static function action(int $index): string {
        return self::row($index).' >> button';
    }
    protected function handle(): object {
        $current = $this->page->page();
        return $current;
    }
    protected function openRoute(string $path): void {
        $this->handle()->goto(\Tests\Support\BrowserEnv::frontendUrl().$path);
    }
    public function gone(string $query, float $budget=2.0): static {
        $until = microtime(true) + $budget;
        do {
            if (!$this->displayed($query)) {
                return $this;
            }
            $this->page->wait(0.025);
        } while (microtime(true) < $until);
        throw new \RuntimeException(sprintf('%s visible after %.1f seconds', $query, $budget));
    }
    public function displayed(string $query): bool {
        $driver = $this->handle();
        return (bool) $driver->unstrict(fn(): bool => $driver->locator($query)->first()->isVisible());
    }
    protected function ready(string $query, float $budget=2.0): static {
        $until = microtime(true) + $budget;
        while (microtime(true) < $until && !$this->displayed($query)) {
            $this->page->wait(0.025);
        }
        $this->page->assertVisible($query);
        return $this;
    }
    protected function active(string $query, float $budget=1.0): static {
        $driver = $this->handle();
        $until = microtime(true) + $budget;
        do {
            $ok = (bool) $driver->unstrict(fn(): bool => $driver->locator($query)->first()->isEnabled());
            if ($ok) {
                return $this;
            }
            $this->page->wait(0.03);
        } while (microtime(true) < $until);
        throw new \RuntimeException(sprintf('%s disabled after %.1f', $query, $budget));
    }
    protected function choose(string $selector): static {
        $this->ready($selector);
        $this->active($selector, 2.5);
        $this->page->assertEnabled($selector);
        $this->page->click($selector);
        return $this;
    }
}
final class Panel extends Controls {
    private function settled(float $budget=2.0): static {
        $until = microtime(true) + $budget;
        while (microtime(true) < $until) {
            if (($this->displayed('#empty') && $this->displayed('[')) ||
                ($this->displayed('#done') && !$this->displayed('#pending'))) {
                return $this;
            }
            $this->page->wait(0.02);
        }
        throw new \RuntimeException('List pending for '.$budget.' seconds');
    }
    public function details(int $index): static {
        $this->openRoute('/details.html?row='.$index);
        return $this;
    }
    public function select(int $index): static {
        $this->page->assertDisabled('#locked');
        $this->page->wait(0.01);
        $this->choose(self::action($index));
        return $this->settled();
    }
}
PHP
cat > "$dest/FlowTest.php" <<'PHP'
<?php
use Tests\Pages\Panel;
test('real controls',function(): void {
    $screen = visit('/panel');
    $panel = new Panel($screen);
    $panel->select(2);
    expect($screen->text('#state'))->toBe('settled');
    $panel->gone('.busy')->gone('#absent');
    expect($screen->text('#phase'))->toBe('complete');
    $screen->assertVisible('#done')->assertMissing('#waiting');
    expect($screen->text('#done'))->toBe('second');
    $panel->details(2);
    expect($screen->text('#selection'))->toBe('second?row=2');
});
PHP
export LARAVEL_TEST_PAGES="$dest/Panel.php"
php migration/migrate.php "$dest/FlowTest.php" "$dest/page.rs" || { cat "$dest/page.rs.json"; exit 1; }
grep -q 'app.poll_visibility(.*2000, 25)' "$dest/page.rs"
grep -Fq 'app.wait_until_gone(&page, ".busy", 2000, 25)' "$dest/page.rs"
grep -Fq 'app.goto_frontend(&page, "/details.html?row=2")' "$dest/page.rs"
grep -Fq 'app.first_enabled(&page,' "$dest/page.rs"
grep -Fq 'from_millis(2500)' "$dest/page.rs"
grep -Fq 'from_millis(30)' "$dest/page.rs"
grep -Fq '&& !app.first_visible' "$dest/page.rs"
sed 's/->select(2)/->settled()/' "$dest/FlowTest.php" > "$dest/Private.php"
status=0
php migration/migrate.php "$dest/Private.php" "$dest/private.rs" || status=$?
test "$status" = 2 && test ! -f "$dest/private.rs" || exit 1
grep -q 'unsupported page method settled' "$dest/private.rs.json"
sed 's/->first()->isVisible()/->last()->isVisible()/' "$dest/Panel.php" > "$dest/Other.php"
status=0
LARAVEL_TEST_PAGES="$dest/Other.php" php migration/migrate.php "$dest/FlowTest.php" "$dest/rejected.rs" || status=$?
test "$status" = 2 && test ! -f "$dest/rejected.rs" || exit 1
grep -q 'unsupported locator operation' "$dest/rejected.rs.json"
for change in 's/->first()->isEnabled()/->last()->isEnabled()/' 's/if ($ok)/if (!$ok)/' 's/->wait(0.02);/->wait(0.02); extra();/' 's|/details.html|//other.test|' 's/BrowserEnv::/Unknown::/' 's/return $current;/return $other;/' 's/throw new/sideEffect(); throw new/'; do
    sed "$change" "$dest/Panel.php" > "$dest/Other.php"
    status=0
    rm -f "$dest/rejected.rs.json"
    LARAVEL_TEST_PAGES="$dest/Other.php" php migration/migrate.php "$dest/FlowTest.php" "$dest/rejected.rs" || status=$?
    test "$status" = 2 && test ! -f "$dest/rejected.rs" || exit 1
done
cat > "$dest/Shared.php" <<'PHP'
<?php
dataset('labels',['first'=>['#locked','Closed'],'second'=>['#waiting','Waiting']]);
beforeEach(function(){ $this->screen = visit('/panel'); });
describe('controls', function(){
    beforeEach(function(){ $this->screen->assertVisible('#locked'); });
    afterEach(function(){ $this->screen->click('#cleanup'); });
    test('shared rows',function(string $selector,string $label){
        expect($this->screen->text($selector))->toBe($label);
    })->with('labels');
    test('body fails',function(){
        expect($this->screen->text('#locked'))->toBe('wrong');
    });
});
PHP
php migration/migrate.php "$dest/Shared.php" "$dest/shared.rs"
source migration/verify-frontend.sh
mkdir "$dest/site"
cat > "$dest/site/details.html" <<'HTML'
<div id="selection"></div>
<script>document.querySelector('#selection').textContent = sessionStorage.choice + location.search;</script>
HTML
echo '<title>Start</title>' > "$dest/site/index.html"
python3 - "$dest" <<'PY'
from pathlib import Path
import sys, tomllib
dest = Path(sys.argv[1])
packages = tomllib.loads(Path('Cargo.lock').read_text())['package']
manifest = '[package]\nname="browser-contract"\nversion="0.0.0"\nedition="2024"\n[profile.dev]\ndebug=0\n[dependencies]\n'
for name, features in [('serde_json',['std']),('playwright-rs',['ring','native-tls']),('tokio',['rt-multi-thread','macros','time','sync'])]:
    version = next(p['version'] for p in packages if p['name']==name)
    manifest += f'{name} = {{ version = "={version}", default-features = false, features = {features} }}\n'
(dest/'Cargo.toml').write_text(manifest)
PY
cat > "$dest/src/main.rs" <<'RUST'
mod laravel_browser {
    pub use playwright_rs;
    pub struct Browse(String);
    impl Browse {
        pub fn normalize_url(s:&str) -> String { s.trim_end_matches('/').to_owned() }
        pub async fn connect(s:&str) -> Self { Self(s.to_owned()) }
        pub fn url(&self) -> &str { &self.0 }
        pub async fn visit(&self, path:&str) -> Page {
            let page = crate::TAB.get().unwrap().clone();
            page.goto(&format!("{}{path}",self.0),None).await.unwrap();
            Page(page)
        }
    }
    pub struct Page(pub playwright_rs::protocol::Page);
    impl Page {
        pub fn playwright(&self) -> &playwright_rs::protocol::Page { &self.0 }
        pub fn url(&self) -> String { self.0.url() }
        pub async fn click(&self, target:&str) {
            self.0.locator(target).click(None).await.unwrap();
        }
        pub async fn text(&self, target:&str) -> String {
            self.0.locator(target).inner_text().await.unwrap()
        }
    }
    pub async fn run<F: std::future::Future + Send + 'static>(future:F) -> F::Output { future.await }
}
static TAB: std::sync::OnceLock<playwright_rs::protocol::Page> = std::sync::OnceLock::new();
#[derive(Default)]
struct TestApp {
    browser: tokio::sync::OnceCell<laravel_browser::Browse>,
    case_id: Option<String>,
    http: std::sync::OnceLock<()>,
    fixture_dir: Option<std::path::PathBuf>,
}
impl TestApp {
    async fn visit(&self, path:&str) -> laravel_browser::Page {
        assert_eq!(path, "/panel");
        let tab = TAB.get().unwrap();
        tab.goto(&std::env::var("PEST_FRONTEND_URL").unwrap(), None).await.unwrap();
        tab.set_content(r#"
          <button id="cleanup" onclick="this.textContent='cleaned'">cleanup</button>
          <button id="locked" disabled>Closed</button>
          <div data-row="1"><button>One</button></div>
          <div data-row="2"><button disabled id="choice" hidden>Two</button></div>
          <div class="busy">Busy</div><div class="busy">Other</div><div id="phase">pending</div>
          <div id="state">initial</div><div id="pending">Loading</div>
          <div id="waiting">Waiting</div><div hidden id="done"></div>
          <script>
            const button = document.querySelector('#choice');
            setTimeout(() => button.hidden = false, 150);
            setTimeout(() => button.disabled = false, 350);
            button.onclick = () => {
                document.querySelector('#waiting').remove();
                const result = document.querySelector('#done');
                result.textContent = 'second';
                result.hidden = false;
                sessionStorage.choice = result.textContent;
                setTimeout(() => {
                    document.querySelector('#pending').remove();
                    document.querySelector('#state').textContent = 'settled';
                }, 100);
                setTimeout(() => {
                    document.querySelector('.busy').hidden = true;
                    document.querySelector('#phase').textContent = 'complete';
                }, 180);
            };
          </script>"#, None).await.unwrap();
        laravel_browser::Page(tab.clone())
    }
}
#[tokio::main]
async fn main() {
    let driver = playwright_rs::protocol::Playwright::launch().await.unwrap();
    let browser = driver.chromium().launch().await.unwrap();
    let context = browser.new_context().await.unwrap();
    let page = context.new_page().await.unwrap();
    assert!(TAB.set(page).is_ok());
    pest_1_real_controls(TestApp::default()).await;
    let cleanup = TAB.get().unwrap().locator("#cleanup");
    pest_1_shared_rows_row_1(TestApp::default()).await;
    assert_eq!(cleanup.inner_text().await.unwrap(), "cleaned");
    pest_1_shared_rows_row_2(TestApp::default()).await;
    assert_eq!(cleanup.inner_text().await.unwrap(), "cleaned");
    let failed = tokio::spawn(pest_2_body_fails(TestApp::default())).await.unwrap_err();
    assert!(failed.is_panic());
    assert_eq!(cleanup.inner_text().await.unwrap(), "cleaned");
    println!("Verified nested hooks and cleanup after assertion failure in Chromium");
    pest_1_frontend_role(TestApp { fixture_dir: Some(env!("CARGO_MANIFEST_DIR").into()), ..TestApp::default() }).await;
    pest_2_frontend_relative(TestApp::default()).await;
    context.close().await.unwrap();
    browser.close().await.unwrap();
    println!("Verified generated Rust page actions in Chromium");
}
RUST
cat src/browser.rs src/frontend.rs >> "$dest/src/main.rs"
sed '/^include!/d; /^#\[laravel_test\]/d' "$dest/page.rs" "$dest/roles.rs" "$dest/shared.rs" >> "$dest/src/main.rs"
python3 - "$dest" <<'PY'
from pathlib import Path
import json, os, re, subprocess, sys
dest = Path(sys.argv[1])
os.environ['BRIDGE_ROOT'] = str(Path.cwd())
os.environ['LARAVEL_TEST_EFFECTS'] = str(dest/'effects.jsonl')
subprocess.run(['cargo','build','--manifest-path',str(dest/'Cargo.toml')],check=True)
with subprocess.Popen(['php','-S','127.0.0.1:0','-t',str(dest/'site'),str(dest/'router.php')],
        stderr=subprocess.PIPE,text=True) as server:
    try:
        banner = server.stderr.readline()
        os.environ['PEST_FRONTEND_URL'] = re.search(r'http://127[.]0[.]0[.]1:[0-9]+',banner)[0] + '/'
        subprocess.run([str(dest/'target/debug/browser-contract')],check=True,timeout=90)
        rows = [json.loads(row) for row in (dest/'effects.jsonl').read_text().splitlines()]
        assert (dest/'browser.ready').is_file() and len(rows)==2
        assert rows[-1]['sent']=={'Welcome':1} and all(row['status']==200 for row in rows)
        print('Verified frontend role adapter and Laravel Mail, Storage, HTTP fakes')
    finally:
        server.terminate()
        print(server.communicate(timeout=10)[1])
PY
