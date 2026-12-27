"""Paired trials with identical workloads and alternating order."""
import json,statistics
from pathlib import Path
from isolation import run
rows=[]
for i in range(3):
    for limit in ([10000,40] if i%2==0 else [40,10000]):
        rows.append(dict(round=i+1,**run(4,limit,400,40)))
for limit in [10000,40]:
    print(limit,{key:statistics.median(r[key] for r in rows if r['max_requests']==limit)
                 for key in ['http_s','browser_s','boots']})
Path('results').mkdir(exist_ok=True)
Path('results/recycle.json').write_text(json.dumps(rows,indent=2))
