"""Measure the Rust suite with PHP on both sides, alternating modes per round."""
import json, os, statistics, subprocess, sys, tempfile
from pathlib import Path

def run(suite, mode, workers, report):
    env = dict(os.environ, LARAVEL_TEST_CONFIG=suite+'.toml')
    env.pop("PHP_BASE_URL", None)
    if suite == "http_load":
        env["PLAYWRIGHT_DRIVER_PATH"] = "/missing-for-http-only"
    cmd=['cargo','laravel-test','--backend','php','--php-mode',mode,
         '--workers',str(workers),'--report',str(report)]
    result=subprocess.run(cmd,env=env,capture_output=True,text=True,timeout=300)
    if result.returncode:
        raise RuntimeError(result.stdout+result.stderr)
    data=json.loads(report.read_text())
    row=data['runs'][0]
    if not data['success'] or row['passed']!=30 or data['php_pool_size']!=(workers if mode=='pool' else 0):
        raise RuntimeError(data)
    return row

def main():
    os.chdir(Path(__file__).resolve().parent)
    workers=int(sys.argv[1]) if len(sys.argv)>1 else 4
    if not 1<=workers<=30:
        raise ValueError("use 1 to 30 workers")
    output=Path(f"pool-{workers}.json")
    results={"workers":workers,"rounds":5}
    with tempfile.TemporaryDirectory() as tmp:
        for suite in ("http_load","load"):
            samples={'isolated':[],'pool':[]}
            for i in range(5):
                for mode in list(samples)[::1 if i%2==0 else -1]:
                    row=run(suite,mode,workers,Path(tmp)/"report.json")
                    row["round"]=i+1
                    samples[mode].append(row)
                    print(suite,i+1,mode,round(row['seconds'],3),flush=True)
            medians={k:statistics.median(r['seconds'] for r in v) for k,v in samples.items()}
            results[suite]={"samples":samples,"median_s":medians,
                            "reduction_pct":100*(1-medians['pool']/medians['isolated'])}
            output.write_text(json.dumps(results,indent=2))
            print(medians,flush=True)
if __name__=="__main__":
    main()
