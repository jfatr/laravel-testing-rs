"""Price the isolated prototype, then relink each reader with warm dependencies."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

from bench import HERE
from share import run


def prepare(folder, full):
    src = folder/'src'
    src.mkdir()
    manifest = (HERE/'Cargo.toml').read_text()
    if full:
        shutil.copytree(HERE/'src', src, dirs_exist_ok=True)
        shutil.copy(HERE/'Cargo.lock', folder)
    else:
        # Same toolchain and JSON library, with no Mago crates.
        manifest = '\n'.join(line for line in manifest.splitlines() if not line.startswith('mago-'))
        (src/'main.rs').write_text('fn main(){println!("{}",serde_json::json!(std::env::args().count()));}\n')
        shutil.copy(HERE/'Cargo.lock', folder)
    (folder/'Cargo.toml').write_text(manifest)
    graph = json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--format-version', '1', '--offline',
         '--filter-platform', 'x86_64-unknown-linux-gnu'], cwd=folder))
    return len(graph['resolve']['nodes']) - 1


def build(folder, full, series):
    deps = prepare(folder, full)
    sources = {'mago-study': 'main.rs', 'read': 'bin/read.rs', 'facts': 'bin/facts.rs'}
    args = ['cargo', 'build', '--locked', '--offline', '--release', '--quiet', '-j4']
    bins = ['facts', 'read', 'mago-study'] if full else ['mago-study']
    for name in ['clean', *bins]:
        binary = bins[0] if name == 'clean' else name
        command = [*args, '--bin', binary]
        if name != 'clean':
            if binary != bins[0]:
                subprocess.run(command, cwd=folder, check=True)
            path = folder/'src'/sources[binary]
            path.write_text(path.read_text()+'\n// Local edit\n')
        stats = run(command, folder, folder/'trace')
        sizes = {binary: (folder/'target/release'/binary).stat().st_size}
        print(json.dumps(dict(graph='study' if full else 'control', series=series, build=name,
                              packages=deps, sizes=sizes,
                              **{k: stats[k] for k in ('wall', 'cpu', 'pss')})), flush=True)


if __name__ == '__main__':
    for i in range(3):
        for enabled in ([False, True] if i % 2 == 0 else [True, False]):
            with tempfile.TemporaryDirectory() as tmp:
                build(Path(tmp), enabled, i)
