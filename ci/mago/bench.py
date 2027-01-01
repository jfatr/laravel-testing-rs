"""Measure only reading, or only decoding the benchmark's own temporary trees."""
import json
from pathlib import Path
import sys
import tempfile

from share import run

HERE = Path(__file__).resolve().parent


def measure(label, command, folder, **attributes):
    result = run(command, HERE, folder/'trace')
    print(json.dumps(dict(label=label, **attributes,
                          **{k: result[k] for k in ('wall', 'cpu', 'pss')})), flush=True)


def manifest(folder, paths):
    path = folder / 'list'
    path.write_text(''.join(f'{file}\n' for file in paths))
    return path


def bench(folder, autoload, public, generated):
    # Both front ends accepted this set in the differential test.
    files = sorted(p for root in [HERE.parents[1]/'migration/fixtures', public]
                   for p in root.rglob('*.php') if p.is_file()
                   and p.name not in ('bad-syntax-strategy.php', 'SKILL.blade.php'))
    if len(files) != 5411:
        raise ValueError(f'Expected the four pinned clones and fixtures, got {len(files)}')
    listing = manifest(folder, files)
    php = ['php', HERE/'read.php', autoload, listing]
    rust = HERE/'target/release/read'
    for jobs in (1, 4):
        commands = [('nikic', [*php, 'read', str(jobs)]), ('mago', [rust, listing, str(jobs)])]
        for i in range(5):
            for name, cmd in commands[::(-1)**i]:
                measure(name, cmd, folder, jobs=jobs, run=i, files=len(files),
                        size=sum(p.stat().st_size for p in files))
    batch = [generated/f'tests/Feature/Region{i}Test.php' for i in range(1000)]
    manifest(folder, batch)
    cache = folder/'trees'
    cache.mkdir()
    for i in range(5):
        pairs = [['read'], ['encode', 'decode'], ['encode-json', 'decode-json']]
        for mode in (m for pair in pairs[::(-1)**i] for m in pair):
            measure('tree-'+mode, [*php, mode, '1' if mode == 'read' else cache],
                    folder, run=i, jobs=1, files=len(batch),
                    size=sum(p.stat().st_size for p in batch),
                    stored=sum(p.stat().st_size for p in cache.iterdir()) if mode.startswith('decode') else None)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        bench(Path(tmp), *(Path(arg).resolve(strict=True) for arg in sys.argv[1:]))
