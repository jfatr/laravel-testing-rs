from pathlib import Path
import json, statistics
root=Path(__file__).resolve().parent
ref=next(p['source']['reference'] for p in json.loads((root/'composer.lock').read_text())['packages'] if p['name']=='stancl/tenancy')
data=[]
for i in range(1,4):
    rows=json.loads((root/f'results/round-{i}.json').read_text())
    assert len(rows)==4
    for r in rows:
        assert r['stancl']=='dev-master' and r['stancl_ref']==ref
        assert r['verified_rows']=={'a':[r['flows']+2+r['browser_cases'],0],'b':[r['flows']+1,0]}
    data.extend(rows)
print('| Motor | Workers | Flujos HTTP | Segundos | Casos Chromium | Segundos |')
print('|---|---:|---:|---:|---:|---:|')
for db in ('pgsql','mysql'):
    for n,total,browsers in [(1,20,3),(4,100,10)]:
        group=[r for r in data if (r['driver'],r['workers'],r['flows'],r['browser_cases'])==(db,n,total,browsers)]
        assert len(group)==3
        def med(key):
            return format(statistics.median(r[key] for r in group),'.3f').replace('.',',')
        print(f"| {db} | {n} | {total} | {med('http_s')} | {browsers} | {med('browser_s')} |")
