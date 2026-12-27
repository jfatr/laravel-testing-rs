import bench,os,json,time,subprocess
from pathlib import Path

def run(n,limit,cases,browsers):
    def exercise(slot,port):
        root=slot.parent
        env=dict(os.environ,LARAVEL_TEST_POOL_DIR=str(root))
        env.pop('PHP_BASE_URL',None)
        def batch(mode,jobs,total):
            start=time.monotonic()
            result=subprocess.run([bench.BIN,mode,str(jobs),str(total)],env=env,capture_output=True,timeout=150)
            elapsed=round(time.monotonic()-start,3)
            if mode=='interrupted':
                assert result.returncode and b'deliberate interruption after write' in result.stderr,result.stderr[:500]
            else:
                assert result.returncode==0,result.stderr[:650]
                assert len(json.loads(result.stdout))==total
            assert not list(root.glob('*/active'))
            assert not [d for d in root.glob('*/case-*') if not d.name.startswith('case-probe')]
            assert not list(root.rglob('*.sqlite*'))
            print(mode,total,elapsed,flush=True)
            return elapsed
        assert bench.fetch(port,'/lab/A/read','case-probe1','POST')[0]==409
        assert bench.fetch(port,'/lab/A/read','','POST')[0]==409
        batch('interrupted',1,1)
        batch('isolation',1,1)
        http=batch('isolation',n,cases)
        browser=batch('lab_browser',n,browsers)
        boots=len((root/'boots').read_text().splitlines())
        if limit<1000:assert boots>n,boots
        return dict(workers=n,max_requests=limit,boots=boots,flows=cases,http_s=http,browser_cases=browsers,browser_s=browser,
                    expected_panics=1,recovery_flows=1,rejected_headers=2,remaining_case_files=0)
    return bench.test('octane',n,diagnostic=exercise,lab_limit=limit)

if __name__=='__main__':
    if os.getenv('SMOKE'):
        print(run(1,10000,2,1))
    else:
        results=[run(*params) for params in [(1,10000,100,10),(4,10000,400,40),(8,10000,800,80),(4,40,120,12)]]
        Path('results').mkdir(exist_ok=True)
        Path('results/octane-isolation.json').write_text(json.dumps(results,indent=2))
