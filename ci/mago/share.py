"""Measure the translation stages in disposable application checkouts (Linux)."""
import argparse
import contextlib
import json
import os
from pathlib import Path
import resource
import subprocess
import tempfile
import time


@contextlib.contextmanager
def instrument(vendor):
    """Time the original methods, including exceptions and co-visitors."""
    with contextlib.ExitStack() as stack:
        for cls, method, guard in [
            ('ParserAbstract', 'parse', 'true'),
            ('NodeTraverser', 'traverse', 'array_filter($this->visitors, '
             'static fn($v) => $v instanceof NodeVisitor\\NameResolver)'),
        ]:
            path = vendor / 'nikic/php-parser/lib/PhpParser' / (cls + '.php')
            original = path.read_text()
            start = original.index('{', original.index('public function ' + method + '(')) + 1
            end = original.index('\n    }', start)
            before = """
        $measure = getenv('AST_LOG') && GUARD;
        if ($measure) {
            $cpu = getrusage();
            $start = hrtime(true);
        }
        try {
""".replace('GUARD', guard)
            after = """
        } finally {
            if ($measure) {
                $finish = hrtime(true);
                $used = getrusage();
                $us = 0;
                foreach (['ru_utime.', 'ru_stime.'] as $key) {
                    $us += ($used[$key.'tv_sec'] - $cpu[$key.'tv_sec']) * 1000000
                         + $used[$key.'tv_usec'] - $cpu[$key.'tv_usec'];
                }
                static $stream;
                $stream ??= fopen(getenv('AST_LOG'), 'ab');
                fwrite($stream, "$start $finish $us METHOD\\n");
            }
        }
""".replace('METHOD', method)
            stack.callback(path.write_text, original)
            path.write_text(original[:start] + before + original[start:end] + after + original[end:])
        yield


def pss(pid):
    # Some kernels omit /proc/PID/task/TID/children. Build a fresh PPID
    # index of process leaders instead, including forks from worker threads.
    children = {}
    for entry in os.listdir('/proc'):
        if not entry.isdecimal():
            continue
        try:
            with open(f'/proc/{entry}/stat', 'rb') as stat:
                parent = stat.read().rsplit(b')', 1)[1].split()[1]
        except (ProcessLookupError, FileNotFoundError):
            continue
        children.setdefault(int(parent), []).append(int(entry))
    total = 0
    pending = [pid]
    while pending:
        process = pending.pop()
        pending.extend(children.get(process, []))
        try:
            with open(f'/proc/{process}/smaps_rollup') as memory:
                for line in memory:
                    if line.startswith('Pss:'):
                        total += int(line.split()[1])
                        break
        except (ProcessLookupError, FileNotFoundError):
            pass
    return total


def cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def run(cmd, cwd, log):
    log.write_text('')
    samples = []
    baseline = cpu()
    start = time.monotonic()
    with subprocess.Popen(cmd, cwd=cwd, env=dict(os.environ, AST_LOG=str(log)),
                          stdout=subprocess.DEVNULL) as child:
        while child.poll() is None:
            stamp = time.monotonic_ns()
            memory = pss(child.pid)
            samples.append(((stamp + time.monotonic_ns()) // 2, memory))
            time.sleep(.005)
        if child.returncode:
            raise subprocess.CalledProcessError(child.returncode, cmd)
    wall = time.monotonic() - start
    used = cpu() - baseline
    intervals = sorted((int(a), int(b), int(c), kind)
                       for a, b, c, kind in map(str.split, log.read_text().splitlines()))
    peak = elapsed = micros = last = i = 0
    for a, b, c, kind in intervals:
        elapsed += max(0, b - max(last, a))
        last = max(last, b)
        micros += c
        while i < len(samples) and samples[i][0] <= b:
            if samples[i][0] >= a:
                peak = max(peak, samples[i][1])
            i += 1
    first = intervals[0][0] if intervals else float('inf')
    before = max((v for t, v in samples if t < first), default=0)
    return dict(before=before/1024, wall=wall, cpu=used, pss=max(v for _, v in samples)/1024,
                read=elapsed/1e9, processor=micros/1e6, during=peak/1024,
                parses=sum(k == 'parse' for *_, k in intervals), calls=len(intervals))


def series(app, edit, repo, binary, out):
    tests = out / 'translated'
    tests.mkdir()
    (out / '.laravel-test').mkdir()
    (out / 'laravel-testing.toml').write_text(
        f'root = {json.dumps(str(app))}\ntests = "translated"\n'
        'contexts = "translated/contexts.php"\ndatabase = "bench_testing"\nworkers = 1\n')
    path = app / edit
    original = path.read_bytes()
    try:
        for changed in (False, True):
            if changed:
                path.write_bytes(original + b'\n// bench edit\n')
            for stage, cmd in [
                ('tests', [binary, 'laravel-test', 'suite', 'translate', '--jobs', '1',
                           *([edit] if changed else [])]),
                ('models', ['php', '-d', 'memory_limit=4G', repo/'migration/models.php',
                            app, out/'models']),
                ('facts', ['php', '-d', 'memory_limit=4G', repo/'migration/runner/factories.php',
                           app, out/'factories.rs']),
            ]:
                result = run(cmd, out, out/'log')
                print(json.dumps(dict(stage=stage, changed=changed, **result)), flush=True)
            rows = json.loads((tests/'manifest.json').read_text())
            assert rows and rows[edit]['cases'], edit
            assert (out/'factories.rs').stat().st_size > 0
            if not changed:
                for args in [['init', '-q'], ['add', 'translated'], ['commit', '-qm', 'Translation']]:
                    subprocess.run(['git', '-c', 'user.name=jfatr', '-c',
                                    'user.email=127845258+jfatr@users.noreply.github.com', *args],
                                   cwd=out, check=True)
    finally:
        path.write_bytes(original)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['app', 'vendor', 'repo', 'binary']:
        parser.add_argument(name, type=lambda s: Path(s).resolve(strict=True))
    parser.add_argument('edit')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder, instrument(args.vendor):
        series(args.app, args.edit, args.repo, args.binary, Path(folder))
