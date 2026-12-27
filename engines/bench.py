import os,sys,time,tempfile,subprocess as sp,statistics,json,socket,http.client,psutil,math
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
ROOT=Path(__file__).resolve().parent
os.chdir(ROOT)
BIN=Path(os.environ.get("CARGO_TARGET_DIR",ROOT.parent/"target"))/"debug/examples/engine-bench"
ENGINES=["cli","opcache","classic","octane","worker"]
def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1",0))
        return s.getsockname()[1]
def fetch(p,path="/ready",key="",method="GET"):
    c=http.client.HTTPConnection("127.0.0.1",p,timeout=6)
    try:
        c.request(method,path,headers={"X-Laravel-Test-Case":key})
        r=c.getresponse()
        return r.status,r.read()
    finally: c.close()
def wait(p):
    for _ in range(250):
        try:
            status,data=fetch(p)
            if status!=200: raise RuntimeError((p,status,data[:200]))
            return json.loads(data)
        except (ConnectionRefusedError,ConnectionResetError,http.client.RemoteDisconnected):time.sleep(.03)
    raise RuntimeError("no response")
def probe(slot,p):
    marker=slot/"active"
    for i in [1,2]:
        key="case-probe"+str(i)
        (slot/key).mkdir()
        f=slot/key/"effects.jsonl"
        f.touch()
        marker.write_text(key)
        if i==2: assert fetch(p,"/api/issue","case-probe1","POST")[0]==409
        assert fetch(p,"/about",key)==(200,b'About Page')
        assert fetch(p,"/api/issue",key,"POST")== (200,b'Issued')
        rows=[json.loads(line) for line in f.read_text().splitlines()]
        assert len(rows)==2 and all(r['sent']['Receipt']==r['queued']['Receipt']==r['pushed']['GeneratePdf']==j for j,r in enumerate(rows)),rows
        marker.unlink()
def cpu(procs):
    return sum(sum(p.cpu_times()[:2]) for p in procs)
def test(engine,n,small=False,diagnostic=None,lab_limit=None):
    if engine not in ENGINES or n<1 or not __debug__: raise ValueError("Check engine, workers and Python assertions")
    for d in ['bootstrap/cache','storage/framework/views','storage/logs']:
        (ROOT/d).mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        t=Path(temp)
        env=dict(os.environ,APP_ENV="testing",APP_BASE_PATH=str(ROOT),APP_DEBUG="false",ENGINE=engine,LARAVEL_TEST_POOL_DIR=temp,MAX_REQUESTS="10000",LOG_CHANNEL="stderr",SESSION_DRIVER="array",CACHE_STORE="array",APP_KEY="A"*32,GOMAXPROCS=str(min(n+1,8)))
        for k in ["PHPRC","PHP_CLI_SERVER_WORKERS","PHP_BASE_URL","PHP_INI_SCAN_DIR"]:env.pop(k,None)
        env.pop("OCTANE_LAB",None)
        if lab_limit:
            assert engine=="octane"
            env.update(OCTANE_LAB="1",MAX_REQUESTS=str(lab_limit))
        cli=engine in ['cli','opcache']
        ports=[]
        while len(ports)<(n if cli else 1):
            p=port()
            if p not in ports:ports.append(p)
        slots=[]
        for i in range(n):
            d=t/str(i);d.mkdir();(d/'lock').touch()
            slots.append(dict(dir=str(d),url=f"http://127.0.0.1:{ports[i%len(ports)]}"))
        (t/'slots.json').write_text(json.dumps(slots))
        if cli:
            cmds=[["frankenphp","php-cli","-d","opcache.enable="+str(int(engine=="opcache")),"-d","opcache.enable_cli="+str(int(engine=="opcache")),"-S",f"127.0.0.1:{p}","public/index.php"] for p in ports]
        else:
            workers=f'worker "{ROOT}/public/index.php" {n}' if engine!="classic" else ""
            cfg=t/"Caddyfile"
            cfg.write_text(f'''{{
 admin off
 auto_https off
 frankenphp {{
  num_threads {n}
  {workers}
 }}
}}
http://127.0.0.1:{ports[0]} {{
 root * "{ROOT}/public"
 php_server {{
  try_files index.php
 }}
}}
''')
            cmds=[["frankenphp","run","--config",str(cfg),"--adapter","caddyfile"]]
        procs=[]
        log=t/'output.log'
        try:
            start=time.perf_counter()
            with log.open('wb') as out:
                for cmd in cmds:procs.append(sp.Popen(cmd,stdout=out,stderr=out,env=env))
            with ThreadPoolExecutor(n) as ex: infos=list(ex.map(wait,ports))
            startup=time.perf_counter()-start
            assert all(x==infos[0] for x in infos)
            assert infos[0]["laravel"].startswith("13.") and infos[0]["opcache"]==(engine!="cli"),infos
            print(engine,n,infos[0],round(startup,3),flush=True)
            probe(t/'0',ports[0])
            if diagnostic: return diagnostic(t/"0",ports[0])
            ps=[psutil.Process(p.pid) for p in procs]
            rows=[]
            for mode,count in [('http',1000),('effects',100),('browser',100)]:
                if small:count=min(n+1,5)
                before=cpu(ps)
                now=time.perf_counter()
                peak=0
                with (t/'samples').open('wb') as dest, (t/'rust.log').open('wb') as out:
                    proc=sp.Popen([BIN,mode,str(n),str(count)],env=env,stdout=dest,stderr=out)
                    while proc.poll() is None:
                        peak=max(peak,sum(x.memory_info().rss for x in ps))
                        if time.perf_counter()-now>240:
                            proc.kill();proc.wait();raise TimeoutError(mode)
                        time.sleep(.025)
                elapsed=time.perf_counter()-now
                if proc.returncode:raise RuntimeError((mode,(t/'rust.log').read_text()[-900:]))
                samples=sorted(json.loads((t/'samples').read_text()))
                assert len(samples)==count
                row=dict(engine=engine,workers=n,phase=mode,count=count,start_s=startup,wall_s=elapsed,server_cpu_s=cpu(ps)-before,rss_mib=peak/2**20,p50_ms=statistics.median(samples),p95_ms=samples[math.ceil(count*.95)-1],p99_ms=samples[math.ceil(count*.99)-1],**infos[0])
                print(mode,round(elapsed,3),flush=True);rows.append(row)
            probe_after=fetch(ports[0],'/api/issue','case-expired','POST')
            assert probe_after[0]==409
            return rows
        except Exception:
            print(log.read_text(errors='replace')[-2500:],flush=True);raise
        finally:
            for p in procs:p.terminate()
            for p in procs:
                try:p.wait(2)
                except sp.TimeoutExpired:p.kill();p.wait()
if __name__=="__main__":
    failed=False
    for n in map(int,os.getenv('WORKERS','1,4,8,16').split(',')):
        for engine in sys.argv[1:] or ENGINES:
            small=bool(os.getenv('SMOKE'))
            file=ROOT/'results'/f'{engine}-{n}.json'
            if not small and file.exists() and not os.getenv("RERUN"):continue
            try: data=test(engine,n,small)
            except Exception as exc:
                failed=True
                print('FAILED',engine,n,repr(exc),flush=True)
                continue
            if not small:
                file.parent.mkdir(exist_ok=True)
                file.write_text(json.dumps(data,indent=2))
    if failed: raise SystemExit(1)
