"""Inject a deliberately unscoped static field into a disposable app copy."""
import bench, tempfile, shutil, os, json
from pathlib import Path

def check(slot, port):
    result=[]
    for i,route in enumerate(['/state','/state','/clear','/state']):
        key=f'case-static{i}'
        (slot/key).mkdir()
        (slot/key/'effects.jsonl').touch()
        (slot/'active').write_text(key)
        status,data=bench.fetch(port,route,key)
        (slot/'active').unlink()
        assert status==200, data[:120]
        result.append(json.loads(data)['old'])
    assert result[0] is None and result[1] in (None,'case-static0') and result[3] is None,result
    return dict(previous=result[1],after_reset=result[3])

def main():
    source=bench.ROOT
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)
        (root/'vendor').symlink_to(source/'vendor',target_is_directory=True)
        for file in ('public/index.php','bootstrap/app.php','bootstrap/providers.php','composer.json'):
            (root/file).parent.mkdir(exist_ok=True)
            shutil.copyfile(source/file,root/file)
        app=root/'bootstrap/app.php'
        app.write_text(app.read_text().replace('class GeneratePdf {}','class GeneratePdf { public static ?string $last=null; }').replace("    Route::get('/about'", """    Route::get('/state',function(){
      $old=GeneratePdf::$last;
      GeneratePdf::$last=app('bench.case');
      return response()->json(['old'=>$old]);
    });
    Route::get('/clear',function(){
      GeneratePdf::$last=null;
      return response()->json(['old'=>null]);
    });
    Route::get('/about'"""))
        bench.ROOT=root
        os.chdir(root)
        try:
            rows={e:bench.test(e,1,diagnostic=check) for e in bench.ENGINES}
        finally:
            bench.ROOT=source
            os.chdir(source)
        print(rows)
        (source/'results').mkdir(exist_ok=True)
        (source/'results/isolation.json').write_text(json.dumps(rows,indent=2))

if __name__=='__main__':main()
