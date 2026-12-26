<?php
declare(strict_types=1);

// The names of the rows that only PHP can compute, for the translator. From the application root, with
// APP_ENV=testing: php datasets.php ROWS.json FILES.json
// It writes, for each test file that Pest loads, its tests: the name of each one, how many arguments each
// row of its data set has, by the name of the row, or null when it has none, and whether a browser runs it.
require __DIR__.'/rows.php';
use Pest\TestSuite;
use PestRustUnit\PestRows;

[,$target,$list] = $argv;
$root = getcwd();
require $root.'/vendor/autoload.php';
require_once dirname(__DIR__).'/unit/classes.php';
$suite = TestSuite::getInstance($root,'tests');
Pest\Kernel::boot($suite,new Symfony\Component\Console\Input\ArrayInput([]),new Symfony\Component\Console\Output\NullOutput);
$configuration = array_find(['phpunit.xml','phpunit.dist.xml','phpunit.xml.dist'],static fn($name)=>is_file("$root/$name")) ?? 'phpunit.xml';
(new PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','-c',"$root/$configuration"]);
$found = [];
// Each file in a process of its own: one that fails, or that ends PHP, does not take the others with it.
foreach (json_decode(file_get_contents($list),true,flags:JSON_THROW_ON_ERROR) as $n=>$file) {
    $pid = pcntl_fork();
    if ($pid===0) {
        $rows = [];
        try {
            ob_start();
            $class = null;
            try { $class = (new PHPUnit\Runner\TestSuiteLoader)->load("$root/$file"); } catch (PHPUnit\Runner\Exception) {}
            ob_end_clean();
            $describe = static function (callable $read): ?array {
                try {
                    $labels = [];
                    // The rows can be many or without end.
                    foreach ($read() as $label=>$row) {
                        if (count($labels)===5000 || !is_array($row)) return null;
                        $labels[] = [(string)$label,count($row)];
                    }
                    return $labels;
                } catch (Throwable) {
                    return null;
                }
            };
            if ($case=$suite->tests->get("$root/$file")) {
                $browser = class_exists(Pest\Browser\Support\BrowserTestIdentifier::class) ? Pest\Browser\Support\BrowserTestIdentifier::isBrowserTest(...) : static fn()=>false;
                foreach ($case->methods as $description=>$method) $rows[] = [(string)$description,$method->datasets===[] && $method->repetitions===1 ? null :
                    $describe(static fn()=>PestRows::of("$root/$file",(string)$description)) ?? false,$browser($method)];
            } elseif ($class && $class->getFileName()==="$root/$file") {
                foreach ($class->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
                    $document = (string)$method->getDocComment();
                    if ($method->isStatic() || !(str_starts_with($method->getName(),'test') || preg_match('/@test\b/',$document) || $method->getAttributes(PHPUnit\Framework\Attributes\Test::class))) continue;
                    // The rows of testWith and the tests that depend on another are not read here.
                    $unread = preg_match('/@(?:testWith|depends)\b/',$document) || $method->getAttributes(PHPUnit\Framework\Attributes\TestWith::class) || $method->getAttributes(PHPUnit\Framework\Attributes\Depends::class);
                    $provided = $method->getAttributes(PHPUnit\Framework\Attributes\DataProvider::class) || str_contains($document,'@dataProvider');
                    $rows[] = [phpunitTestName($method->getName()),$unread ? false : (!$provided ? null : $describe(static fn()=>PestRows::ofMethod($class->getName(),$method->getName())) ?? false),false];
                }
            }
            file_put_contents("$target.$n",json_encode($rows,JSON_THROW_ON_ERROR|JSON_INVALID_UTF8_SUBSTITUTE));
        } catch (Throwable) {}
        // The shutdown functions are the parent's.
        posix_kill(getmypid(),SIGKILL);
    }
    $running[$n] = $pid;
    if (count($running)>=(int)(getenv('UNIT_JOBS') ?: 1)) {
        $done = pcntl_wait($status);
        unset($running[array_search($done,$running,true)]);
    }
    $files[$n] = $file;
}
foreach ($running ?? [] as $pid) pcntl_waitpid($pid,$status);
foreach ($files ?? [] as $n=>$file) {
    if (!is_file("$target.$n")) continue;
    $found[$file] = json_decode(file_get_contents("$target.$n"),true);
    unlink("$target.$n");
}
file_put_contents($target,json_encode((object)$found,JSON_THROW_ON_ERROR));
