<?php
declare(strict_types=1);
// A project can have the functions of Laravel installed and tests without an application: its container has no
// storagePath(). The files of such a test are still the ones of its temporary folder, and no others.
$probe = <<<'PROBE'
class Container { public static ?self $now=null; public static function getInstance(): self { return self::$now; } public function __call(string $name,array $args) { throw new \BadMethodCallException("Method $name does not exist"); } }
class Application extends Container { public function __construct(private string $root) {} public function storagePath($path='') { return rtrim("$this->root/$path","/"); } }
function app() { return Container::$now; }
function storage_path($path='') { return app()->storagePath($path); }
class_alias(Container::class,'Illuminate\Container\Container');
$octaneStream = $reuseSession = true;
require $argv[1];
use PestRustUnit\TemporaryFiles;
$outside = $argv[2].'/kept.txt';
file_put_contents($outside,'kept');
$refused = static function (string $name,string $path): void {
    try { TemporaryFiles::$name(...($name==='nativeWrite' ? ['unlink',$path] : [$path])); }
    catch (\Error $error) { if (!str_starts_with($error->getMessage(),'Expected a ')) throw $error; return; }
    throw new \Exception("$name took $path");
};
Container::$now = new Container;
$path = TemporaryFiles::directory().'/example.txt';
file_put_contents($path,'fixture');
if (!TemporaryFiles::nativeWrite('unlink',$path) || file_exists($path)) throw new \Exception('the temporary file stays');
$refused('check',$outside);
$refused('nativeWrite',$outside);
// With an application, its storage is of the case.
Container::$now = new Application($argv[2]);
if (!TemporaryFiles::nativeWrite('unlink',$outside) || file_exists($outside)) throw new \Exception('the file of the storage stays');
PROBE;
// Outside of /tmp, where a case may write.
$folder = dirname(__DIR__,2).'/results8/temporary-'.bin2hex(random_bytes(6));
mkdir($folder,0700,true);
try {
    $process = proc_open([PHP_BINARY,'-r',$probe,__DIR__.'/adapter.php',$folder],[1=>['pipe','w'],2=>['redirect',1]],$pipes);
    $said = stream_get_contents($pipes[1]);
    if (proc_close($process)!==0) throw new RuntimeException("temporary files without an application: $said");
} finally {
    @unlink("$folder/kept.txt");
    rmdir($folder);
}
echo "ok temporary files without an application\n";
