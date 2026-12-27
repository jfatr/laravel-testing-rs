"""Stancl via Octane on two local database servers, with disposable databases."""
import os,sys,json,secrets,subprocess
from pathlib import Path
root=Path(__file__).resolve().parent
sys.path.insert(0,str(root.parent/'engines'))
import bench,isolation
bench.ROOT=root
os.chdir(root)

def check_version():
    lock=json.loads((root/'composer.lock').read_text())
    pkg=next(p for p in lock['packages'] if p['name']=='stancl/tenancy')
    if pkg['version']!='dev-master':
        raise RuntimeError('Expected Stancl dev-master')
    return pkg['source']['reference']

def run(driver,tag,n,flows,browsers):
    ref=check_version()
    os.environ['LAB_STANCL_REF']=ref
    if not __debug__: raise RuntimeError("Enable Python assertions")
    port=int(os.environ[f'LAB_{tag}_PORT'])
    if not 0<port<65536: raise ValueError('port')
    os.environ.update(LAB_DRIVER=driver,LAB_PORT=str(port),LAB_USER=os.environ[f'LAB_{tag}_USER'],
        LAB_PASSWORD=os.getenv(f'LAB_{tag}_PASSWORD',''),LAB_PREFIX='lab_'+secrets.token_hex(8)+'_')
    proc=subprocess.Popen(['frankenphp','php-cli','db.php'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
    try:
        assert proc.stdout.readline().strip()=='ready','database setup'
        result=isolation.run(n,10000,flows,browsers)
    finally:
        output,_=proc.communicate('verify\n',timeout=30)
        if proc.returncode: raise RuntimeError('Database creation or cleanup failed')
    counts=json.loads(output)
    assert counts=={'a':[flows+2+browsers,0],'b':[flows+1,0]},counts
    return dict(stancl='dev-master',stancl_ref=ref,driver=driver,verified_rows=counts,**result)

if __name__=='__main__':
    rows=[]
    for driver,tag in [('pgsql','PG'),('mysql','MY')]:
        for config in ([(1,2,1)] if os.getenv('SMOKE') else [(1,20,3),(4,100,10)]):
            print(driver,config,flush=True)
            rows.append(run(driver,tag,*config))
    if not os.getenv('SMOKE'):
        Path('results').mkdir(exist_ok=True)
        Path('results/stancl.json').write_text(json.dumps(rows,indent=2))
