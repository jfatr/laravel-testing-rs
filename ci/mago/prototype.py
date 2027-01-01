"""Benchmark the real factories.php step on a fixed, generated application only."""
from hashlib import sha256
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from bench import HERE
from share import run


def generate(facts, autoload, folder):
    script = folder/'generate.py'
    source = (facts/'migration/bench-facts.py').read_text()
    # Limit unrelated application work. Keep all five Pest cases per file.
    original = '(3, 2, 1, 1, 6)'
    assert source.count(original) == 1
    script.write_text(source.replace(original, '(3, 2, 1, 1, 1000)'))
    app = folder/'app'
    subprocess.run([sys.executable, script, autoload, app, '--small'], check=True)
    return app


def prepare(facts, folder):
    # Copy only to the disposable directory. Keep Laravel's work and the #63
    # cache in place. Unhandled inputs continue down the original PHP path.
    target = folder/'migration'
    (target/'runner').mkdir(parents=True)
    for name in ['tenant-tables.php', 'relation-type.php']:
        shutil.copy(facts/'migration'/name, target/name)
    source = (facts/'migration/runner/factories.php').read_text()
    entry = "return $kept->of('said', $file, static function () use ($file, $parser): ?array {"
    assert source.count(entry) == 1
    start = source.index(entry) + len(entry)
    end = source.index('\n    });', start)
    body = source[start:end]
    verify = target/'runner/verify.php'
    # New closure per cache miss, so store decoded records outside the closure.
    load = """
        $rows = $GLOBALS['benchRows'] ??= json_decode(
            file_get_contents($GLOBALS['argv'][3]), true, flags: JSON_THROW_ON_ERROR
        );
"""
    check = load + """
        $expected = (static function () use ($file, $parser) {
""" + body + """
        })();
        if (isset($rows[$file])) {
            if ($rows[$file] !== $expected) throw new LogicException("Different facts for ".$file);
            file_put_contents($GLOBALS['argv'][4], $file."\\n", FILE_APPEND);
        }
        return $expected;"""
    verify.write_text(source[:start]+check+source[end:])
    use = load + """
        if (isset($rows[$file])) return $rows[$file];
"""
    proto = target/'runner/prototype.php'
    proto.write_text(source[:start]+use+source[start:])
    return verify, proto


def outputs(out):
    files = [out/'factories.rs', *sorted((out/'seeders').rglob('*'))]
    return {str(p.relative_to(out)): sha256(p.read_bytes()).hexdigest() for p in files if p.is_file()}


def benchmark(main, facts, autoload, folder):
    app = generate(facts, autoload, folder)
    tests = app/'tests/Feature'
    file = tests/'Region1Test.php'
    original = file.read_bytes()
    verify, proto = prepare(facts, folder)
    php = ['php', '-d', 'memory_limit=4G']
    extract = [HERE/'target/release/facts', tests]
    # Run an untimed differential gate on BOTH snapshots, including the
    # intermediate records. Never use speculative records on arbitrary PHP.
    snapshots = [original, original + b'\n// bench edit\n']
    expected = []
    # Generated Rust embeds the absolute seeder path. Keep it identical
    # across oracles and runs without modifying a single output byte.
    out = folder/'result'
    for i, contents in enumerate(snapshots):
        file.write_bytes(contents)
        out.mkdir()
        data = out/'facts.json'
        data.write_bytes(subprocess.check_output(extract))
        records = json.loads(data.read_bytes())
        assert len(records) == 950 and str(file) in records
        subprocess.run([*php, verify, app, out/'factories.rs', data, out/'checked'],
                       stdout=subprocess.DEVNULL, check=True)
        assert set((out/'checked').read_text().splitlines()) == set(records)
        expected.append(outputs(out))
        shutil.rmtree(out)

    orders = [('main', '63', 'prototype'), ('63', 'prototype', 'main'),
              ('prototype', 'main', '63')]
    for i, order in enumerate(orders + [order[::-1] for order in orders]):
        for key in order:
            out.mkdir()
            step = (main if key == 'main' else facts)/'migration/runner/factories.php'
            for edit, contents in enumerate(snapshots):
                file.write_bytes(contents)
                command = [*php, step, app, out/'factories.rs']
                if key == 'prototype':
                    # Include scan, parsing, JSON, file I/O, PHP startup, cache and generation.
                    command = ['sh', '-ec', '"$1" "$2" > "$3"; exec php -d memory_limit=4G "$4" "$5" "$6" "$3"',
                               'prototype', *extract, out/'facts.json', proto, app, out/'factories.rs']
                metrics = run(command, out, out/'trace')
                hashes = outputs(out)
                if key != 'main' and hashes != expected[edit]:
                    raise RuntimeError('output differs from #63')
                print(json.dumps(dict(rev=key, run=i, edit=edit, hashes=hashes,
                                      matches63=hashes == expected[edit],
                                      transfer=(out/'facts.json').stat().st_size if key == 'prototype' else 0,
                                      **{k: metrics[k] for k in ('wall', 'cpu', 'pss')})), flush=True)
            shutil.rmtree(out)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        benchmark(*(Path(p).resolve(strict=True) for p in sys.argv[1:]), Path(tmp))
