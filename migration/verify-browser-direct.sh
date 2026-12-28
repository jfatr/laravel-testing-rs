#!/usr/bin/env bash
# Sourced by verify-browser.sh with LARAVEL_TEST_BROWSER_ENGINE=direct. The stub of that script stands for
# the whole library and holds a tab of Playwright, so here the same generated cases run on the library
# itself, each on an isolated server of the same pages. They end as they do there.
# model.rs stays with the stub: its case takes the fakes that the one before left there, and it is on
# Playwright either way.
suite="browser_contract_$$"
roles=tests/support/browser_roles.rs
test ! -e "tests/$suite.rs" && test ! -e "$roles"
trap 'rm -rf -- "$dest"; rm -f -- "tests/$suite.rs" "$roles"' EXIT
cp "$dest/$roles" "$roles"
{
    echo 'include!("support/application.rs");'
    # The role adapter names the crate from here.
    echo 'use ::laravel_browser;'
    sed '/^include!("support/d' "$dest/page.rs" "$dest/roles.rs" "$dest/mixed.rs" "$dest/shared.rs"
} > "tests/$suite.rs"
# The panel of the stub, and a note of each cleanup, which the server has before the click ends. Every case
# has a context of its own here, without the choice that the first one leaves in the stub's only tab.
mkdir "$dest/site/panel"
python3 - "$dest" <<'PY'
from pathlib import Path
import sys
dest = Path(sys.argv[1])
script = Path('migration/verify-browser.sh').read_text()
panel = script.split('tab.set_content(r#"')[1].split('"#, None)')[0]
cleaned = "this.textContent='cleaned'"
assert cleaned in panel
(dest/'site/panel/index.html').write_text(panel.replace(cleaned, cleaned + ";const note=new XMLHttpRequest();note.open('GET','/cleaned',false);note.send()"))
details = dest/'site/details.html'
details.write_text(details.read_text().replace('sessionStorage.choice', "(sessionStorage.choice ?? 'second')"))
router = dest/'router.php'
router.write_text(router.read_text().replace("if ($path==='/account') {", """if ($path==='/cleaned') {
    file_put_contents(__DIR__.'/cleaned',"cleaned\n",FILE_APPEND);
    return;
}
if ($path==='/account') {""", 1))
(dest/'config.toml').write_text(f'[testing]\nbackend="php"\nworkers=1\n[php]\npath="{dest}/site"\nrouter="{dest}/router.php"\n')
PY
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
# The frontend is the server of each case, so they take turns on its port.
status=0
BRIDGE_ROOT="$PWD" LARAVEL_TEST_CONFIG="$dest/config.toml" PEST_PHP_PORT="$port" PEST_FRONTEND_URL="http://127.0.0.1:$port/" \
    cargo test --locked --test "$suite" -- --test-threads=1 ::php > "$dest/log" 2>&1 || status=$?
cat "$dest/log"
test "$status" != 0
python3 - "$dest" <<'PY'
from pathlib import Path
import re, sys
dest = Path(sys.argv[1])
log = (dest/'log').read_text()
ended = dict(re.findall(r'^test (\w+)::php .*?(ok|FAILED)$', log, re.M | re.S))
failed = {name for name, end in ended.items() if end == 'FAILED'}
if len(ended) != 11 or failed != {'pest_2_body_fails', 'pest_3_keyboard_fails'}:
    raise SystemExit(f'unexpected ends: {ended}')
# Two rows and two failures: all of them clean up.
if (dest/'cleaned').read_text().count('cleaned') != 4:
    raise SystemExit('a cleanup is missing')
print('Verified the generated page actions on the direct engine, and cleanup after failed assertions')
PY
