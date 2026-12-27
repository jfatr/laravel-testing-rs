"""Each disposable mutation must fail at its expected assertion."""
import bench,json,os,shutil,subprocess,tempfile
from pathlib import Path

def verify(mutation,old,new,expected):
    def exercise(slot,port):
        env=dict(os.environ,LARAVEL_TEST_POOL_DIR=str(slot.parent))
        env.pop("PHP_BASE_URL",None)
        proc=subprocess.run([bench.BIN,'isolation','1','1'],env=env,capture_output=True,timeout=30)
        err=proc.stderr.decode(errors='replace')
        assert proc.returncode!=0 and expected in err,(mutation,err[:500])
        assert not list(slot.glob('active')) and not list(slot.rglob('*.sqlite*'))
        print('detected',mutation,expected)
        return dict(mutation=mutation,detected_at=expected)
    source=bench.ROOT
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)
        (root/'vendor').symlink_to(source/'vendor',target_is_directory=True)
        for file in ('public/index.php','bootstrap/app.php','bootstrap/providers.php','bootstrap/isolation.php','composer.json'):
            (root/file).parent.mkdir(exist_ok=True)
            shutil.copyfile(source/file,root/file)
        app=root/'bootstrap/isolation.php'
        assert app.read_text().count(old)==1
        app.write_text(app.read_text().replace(old,new))
        bench.ROOT=root
        os.chdir(root)
        try:
            return bench.test('octane',1,diagnostic=exercise,lab_limit=10000)
        finally:
            bench.ROOT=source
            os.chdir(source)

if __name__=='__main__':
    outcomes=[
        verify('static tenant retained','TenantContext::$current=null;','','/lab/A/write'),
        verify('shared database',"$dir.'/'.$tenant.'.sqlite'","$dir.'/shared.sqlite'",'/lab/B/read'),
        verify('missing event','Event::dispatch(new ReceiptIssued);','','dispatched ReceiptIssued'),
        verify('missing job','Queue::push(new GeneratePdf);','','pushed GeneratePdf'),
        verify('missing email',"Mail::to('demo@example.org')->send(new Receipt);",'','sent Receipt'),
        verify('unexpected commit',"if ($action==='fail') throw new DomainException('rollback');",'','/lab/B/fail'),
    ]
    Path('results').mkdir(exist_ok=True)
    Path('results/negative.json').write_text(json.dumps(outcomes,indent=2))
