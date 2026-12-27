"""Locate existing Laravel suites. Never substitute demo tests for missing ports."""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import time

def inspect(project, args):
    root = project.resolve()
    data = {"project": str(root)}
    if not root.is_dir():
        return {**data, "state": "not mounted"}
    tests = root / "tests"
    data["php_test_files"] = len(list(tests.rglob("*Test.php")))
    data["browser_files"] = len(list((tests / "Browser").rglob("*.php")))
    config = root / "laravel-test.toml"
    pest = root / "vendor/bin/pest"
    data["port_config"] = config.exists()
    data["pest"] = pest.exists()
    if args.mode == "inventory":
        return {**data, "state": "inventory"}
    env = dict(os.environ, APP_ENV="testing")
    for key in ["LARAVEL_TEST_CONFIG","PHP_BASE_URL","RUST_BASE_URL","BENCH_COPIES"]:
        env.pop(key,None)
    if not pest.is_file():
        return {**data, "state": "missing vendor/bin/pest"}
    if args.mode == "compare":
        if not (config.is_file() and (root/"Cargo.toml").is_file() and (root/"Cargo.lock").is_file()):
            return {**data, "state": "missing Rust test project"}
        report = args.output.resolve().with_suffix("."+root.name+".json")
        cmd = ["cargo","laravel-test","--backend","php","--pest",".","--workers",str(args.workers),
               "--repeat",str(args.repeat),"--report",str(report)]
        rc = subprocess.run(cmd,cwd=root,env=env).returncode
        return {**data, "state":"failed" if rc else "ok","report":str(report)}
    cmd = ["php","vendor/bin/pest","--colors=never","--fail-on-empty-test-suite"]
    if args.workers > 1:
        cmd += ["--parallel",f"--processes={args.workers}"]
    times = []
    for _ in range(args.repeat):
        start = time.monotonic()
        rc = subprocess.run(cmd,cwd=root,env=env).returncode
        if rc:
            return {**data,"state":"Pest failed","exit":rc}
        times.append(time.monotonic()-start)
    return {**data,"state":"ok","pest_s":times,"median_s":statistics.median(times)}

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("projects", nargs="+", type=Path, help="Laravel project directories")
    parser.add_argument("--mode",choices=["inventory","pest","compare"],default="inventory")
    parser.add_argument("--workers",type=int,default=1)
    parser.add_argument("--repeat",type=int,default=3)
    parser.add_argument("--output",type=Path,default=Path("projects.json"))
    args=parser.parse_args()
    if min(args.repeat,args.workers)<1:
        parser.error("workers and repeat must be positive")
    results = []
    for path in args.projects:
        try:
            results.append(inspect(path,args))
        except OSError as err:
            results.append({"project":str(path),"state":str(err)})
    text=json.dumps(results,indent=2)
    print(text)
    args.output.write_text(text+"\n")
    raise SystemExit(int(any(row["state"] not in ("ok","inventory") for row in results)))
