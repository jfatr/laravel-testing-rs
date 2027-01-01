"""Reproduce the scope estimate from the main checkout, in physical PHP lines."""
from pathlib import Path

BASE = Path(__file__).resolve().parents[2]/'migration'


def paths(folder, names):
    return [BASE/folder/(name+'.php') for name in names.split()]


groups = {
    'entry and lowering': paths('', 'source pest compiler unit cases project-functions project-module data-steps'),
    'unit': paths('unit', '''
        architecture case-aliases catalogues classes closures control datasets fakes helpers
        inactive json-datasets native-steps native objects packages page-objects page-rewrites
        page-rules page project-methods project readable references sources testing-api tidy
    '''),
    'browser': [p for p in BASE.glob('browser-*.php') if p.stem not in ['browser-test', 'browser-audit']],
    'mixed': paths('', 'models runner/factories'),
    'runtime sample': paths('unit', 'adapter manual test-context octane-bootstrap octane-task'),
    'discovery': paths('runner', 'contexts datasets'),
}
for group, files in groups.items():
    print(group, len(files), sum(len(p.read_bytes().splitlines()) for p in files))
