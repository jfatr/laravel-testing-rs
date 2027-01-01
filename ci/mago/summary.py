"""Summarize complete series from share.py, one JSONL file per series."""
import json
from pathlib import Path
from statistics import median
import sys


def total(rows):
    result = {key: sum(r[key] for r in rows) for key in
              ('wall', 'cpu', 'read', 'processor', 'parses')}
    for key in ('pss', 'before', 'during'):
        result[key] = max(r[key] for r in rows)
    # Even a free reader cannot take away a peak already reached before it ran.
    result['limit'] = result['pss'] - result['before']
    result['wall_pct'] = 100 * result['read'] / result['wall']
    result['cpu_pct'] = 100 * result['processor'] / result['cpu']
    return result


def summarize(series):
    for changed in (False, True):
        for stage in ('all', 'tests', 'models', 'facts'):
            values = []
            for run in series:
                rows = [r for r in run if r['changed'] == changed]
                assert [r['stage'] for r in rows] == ['tests', 'models', 'facts']
                values.append(total([r for r in rows if stage in ('all', r['stage'])]))
            result = {key: round(median(row[key] for row in values), 3) for key in values[0]}
            print('edit' if changed else 'first', stage, json.dumps(result))


if __name__ == '__main__':
    summarize([[json.loads(line) for line in Path(p).read_text().splitlines()] for p in sys.argv[1:]])
