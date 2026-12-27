use std::process::Command;

fn check(body: &str) {
    let dir = tempfile::tempdir().unwrap();
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/suite.php");
    let setup = r#"
    namespace Illuminate\Foundation;
    use PestRustUnit\Suite;
    class Application extends \ArrayObject {
        public $mark='';
        function getDriverName(){return 'pgsql';}
        function getDatabaseName(){return 'app_test';}
        function connection(){return $this;}
        function scalar(){return $this->mark;}
        function statement($sql){$this->mark=explode("'",$sql)[1]??'';}
        function paths(){return [];}
    }
    require $argv[1];
    (new \ReflectionProperty(Suite::class,'config'))->setValue(null,['root'=>getcwd(),'database'=>'app_test']);
    $app=new Application;
    $app['db']=$app['migrator']=$app;
    mkdir('database');
    "#;
    let result = Command::new("php")
        .current_dir(dir.path())
        .env("UNIT_SUITE_TEMP", dir.path())
        .args(["-r", &format!("{setup}\n{body}")])
        .arg(script)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn a_migration_saved_during_build_leaves_no_mark() {
    check(
        r#"
    file_put_contents('database/m.php','old');
    Suite::freshTemplate($app,function(){file_put_contents('database/m.php','new');});
    if($app->mark!=='')exit(1);
    "#,
    );
}

#[test]
fn the_installed_packages_are_template_inputs() {
    check(
        r#"
    mkdir('vendor/composer',0777,true);
    file_put_contents('vendor/composer/installed.json','[]');
    $paths=(new \ReflectionMethod(Suite::class,'loadedFiles'))->invoke(null,$app);
    if(!in_array('vendor/composer/installed.json',$paths,true))exit(1);
    "#,
    );
}

#[test]
fn inputs_touched_since_php_started_cannot_certify_a_build() {
    check(
        r#"
    file_put_contents('database/m.php','old');
    touch('database/m.php',1);
    Suite::freshTemplate($app,function(){});
    if($app->mark!=='')exit(1);
    "#,
    );
}

#[test]
fn old_marks_without_package_metadata_expire() {
    check(
        r#"
    $known=['database','.env','.env.testing','composer.lock'];
    $app->mark='laravel-testing '.hash('sha256',PHP_VERSION.' ').' '.json_encode($known);
    if(!Suite::freshTemplate($app,function(){},null))exit(1);
    "#,
    );
}
