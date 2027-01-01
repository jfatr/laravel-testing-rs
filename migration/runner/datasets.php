<?php
declare(strict_types=1);

// The names of the rows that only PHP can compute, for the translator. From the application root, with
// APP_ENV=testing: php datasets.php ROWS.json FILES.json
// It writes, for each test file that Pest loads, its tests: the name of each one, how many arguments each
// row of its data set has, by the name of the row, or null when it has none, and whether a browser runs it.
// With `values` after them, for `suite rust`, which has no PHP when it runs the cases: each test with the
// arguments of its rows, by the bytes of the name of the row, as plainRow() writes them.
require __DIR__.'/rows.php';
use Pest\TestSuite;
use PestRustUnit\PestRows;

// The arguments of a row for the evaluator of `suite rust`: [the value, null], or [null, what it has that only PHP has].
// A list of pairs is an array, `x` has the bytes of a text that JSON can't write, `f` all the digits of a number, and `e`
// the enum and the value of a case.
function plainRow(array $row, ?Closure $test): array
{
    $plain = static function (mixed $value, int $depth = 0) use (&$plain): mixed {
        if ($value instanceof UnitEnum) return ['e'=>[$value::class,$value instanceof BackedEnum ? $value->value : $value->name]];
        if ($value instanceof Closure) throw new DomainException('a closure');
        if (is_object($value)) throw new DomainException('an object of '.(new ReflectionClass($value))->getShortName());
        if (is_resource($value) || is_float($value) && !is_finite($value)) throw new DomainException('a '.get_debug_type($value).' that no text has');
        if (is_string($value)) return mb_check_encoding($value,'UTF-8') ? $value : ['x'=>bin2hex($value)];
        if (is_float($value)) return ['f'=>var_export($value,true)];
        if (!is_array($value)) return $value;
        if ($depth===64) throw new DomainException('an array within itself');
        $items = [];
        foreach ($value as $key=>$item) $items[] = [$plain($key),$plain($item,$depth+1)];
        return $items;
    };
    try {
        // A closure that gives the row runs in the test case.
        $plain($row);
        return [$plain($test ? PestRows::arguments($row,new ReflectionFunction($test),new stdClass) : $row),null];
    } catch (DomainException $why) {
        return [null,$why->getMessage()];
    }
}

[,$target,$list] = $argv;
$values = ($argv[3] ?? '')==='values';
$root = getcwd();
require $root.'/vendor/autoload.php';
require_once dirname(__DIR__).'/unit/classes.php';
$suite = TestSuite::getInstance($root,'tests');
Pest\Kernel::boot($suite,new Symfony\Component\Console\Input\ArrayInput([]),new Symfony\Component\Console\Output\NullOutput);
// The browser filter starts a Playwright server when it registers the first
// test. Discovery only needs its metadata, even on a host without Node.
if (property_exists(Pest\Browser\Plugin::class,'booted')) Pest\Browser\Plugin::$booted = true;
$configuration = array_find(['phpunit.xml','phpunit.dist.xml','phpunit.xml.dist'],static fn($name)=>is_file("$root/$name")) ?? 'phpunit.xml';
(new PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','-c',"$root/$configuration"]);
$found = [];
// Each file in a process of its own: one that fails, or that ends PHP, does not take the others with it.
foreach (json_decode(file_get_contents($list),true,flags:JSON_THROW_ON_ERROR) as $n=>$file) {
    $pid = pcntl_fork();
    if ($pid<0) throw new RuntimeException("Cannot discover $file");
    if ($pid===0) {
        $rows = [];
        try {
            ob_start();
            $class = null;
            try { $class = (new PHPUnit\Runner\TestSuiteLoader)->load("$root/$file"); } catch (PHPUnit\Runner\Exception) {}
            ob_end_clean();
            $describe = static function (callable $read, bool $phpunit = false, ?Closure $test = null) use ($values): ?array {
                try {
                    if ($values) {
                        $known = [];
                        foreach ($read() as $label=>$row) $known[bin2hex((string)$label)] = plainRow($row,$test);
                        return $known;
                    }
                    $labels = [];
                    // The rows can be many or without end.
                    foreach ($read() as $label=>$row) {
                        if (count($labels)===5000 || !is_array($row)) return null;
                        $labels[] = [(string)$label,count($row)];
                    }
                    $taken = array_fill_keys(array_column($labels,0),true);
                    foreach ($labels as &$item) {
                        if (mb_check_encoding($item[0],'UTF-8')) continue;
                        // The report needs text, but replay still looks up the original PHP bytes.
                        $hex = bin2hex($item[0]);
                        $name = "[binary data set 0x$hex]";
                        $display = $phpunit ? '"'.$name.'"' : $name;
                        while (isset($taken[$display])) {
                            $name .= '#';
                            $display = $phpunit ? '"'.$name.'"' : $name;
                        }
                        $taken[$display] = true;
                        $item = [$display,$item[1],$hex];
                    }
                    return $labels;
                } catch (Throwable) {
                    return null;
                }
            };
            if ($case=$suite->tests->get("$root/$file")) {
                $browser = class_exists(Pest\Browser\Support\BrowserTestIdentifier::class) ? Pest\Browser\Support\BrowserTestIdentifier::isBrowserTest(...) : static fn()=>false;
                foreach ($case->methods as $description=>$method) {
                    if ($method->depends) {
                        $rows[] = [(string)$description,false,false,'Pest dependency requires suite execution'];
                        continue;
                    }
                    $rows[] = [(string)$description,$method->datasets===[] && $method->repetitions===1 ? null :
                        $describe(static fn()=>PestRows::of("$root/$file",(string)$description),test: $method->closure) ?? false,$browser($method)];
                }
            } elseif ($class && !$class->isAbstract() && $class->getFileName()==="$root/$file") {
                foreach ($class->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
                    $document = (string)$method->getDocComment();
                    if (!(str_starts_with($method->getName(),'test') || preg_match('/@test\b/',$document) || $method->getAttributes(PHPUnit\Framework\Attributes\Test::class))) continue;
                    // Only local providers and literal TestWith rows can be replayed.
                    $unread = $method->getAttributes(PHPUnit\Framework\Attributes\DataProviderExternal::class)
                        || $method->getAttributes(PHPUnit\Framework\Attributes\TestWithJson::class)
                        || preg_match('/@(?:testWith|depends)\b/',$document) || $method->getAttributes(PHPUnit\Framework\Attributes\Depends::class);
                    $provided = $method->getAttributes(PHPUnit\Framework\Attributes\TestWith::class) || $method->getAttributes(PHPUnit\Framework\Attributes\DataProvider::class) || str_contains($document,'@dataProvider');
                    $rows[] = [phpunitTestName($method->getName()),$unread ? false : (!$provided ? null : $describe(static fn()=>PestRows::ofMethod($class->getName(),$method->getName()),true) ?? false),false];
                }
            }
            file_put_contents("$target.$n",json_encode($rows,JSON_THROW_ON_ERROR));
        } catch (Throwable $error) { fwrite(STDERR,"$file: ".$error->getMessage()."\n"); }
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
