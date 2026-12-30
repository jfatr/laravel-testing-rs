<?php
declare(strict_types=1);

namespace PestRustUnit;

use PHPUnit\Framework\TestCase;

require_once dirname(__DIR__).'/unit/classes.php';
require_once __DIR__.'/patched.php';

// The PHPUnit classes of a suite. The context of such a file is an object of its own class, so that Rust
// runs the bodies of its tests with its setUp(), its properties, its methods and its name.
final class TestClass
{
    private static array $loaded = []; // class => its file

    // The contexts map loads the class here, when something needs it, with FeatureLifecycle among its traits.
    // Nothing else in it changes, nor do its lines or its path.
    public static function load(string $file, string $class): void
    {
        self::$loaded[$class] = $file;
        $path = Suite::root().'/'.$file;
        PatchedSource::load($path,self::withTrait((string)file_get_contents($path),substr(strrchr('\\'.$class,'\\'),1)));
        if (!class_exists($class,false)) throw new \RuntimeException("$file does not declare $class");
    }

    private static function withTrait(string $source, string $class): string
    {
        $tokens = \PhpToken::tokenize($source);
        $words = array_values(array_filter(array_keys($tokens),static fn($i)=>!$tokens[$i]->isIgnorable()));
        foreach ($words as $n=>$i) {
            if (!$tokens[$i]->is(T_CLASS) || $tokens[$words[$n+1] ?? $i]->text!==$class) continue;
            while ($tokens[$i]->text!=='{') ++$i;
            $tokens[$i]->text = '{ use \PestRustUnit\FeatureLifecycle, \PestRustUnit\UsesTemplateCopy; public $app;';
            break;
        }
        return implode('',array_column($tokens,'text'));
    }

    public static function has(string $class): bool
    {
        return isset(self::$loaded[$class]);
    }

    // The object of a case, with the name and the data set that PHPUnit gives it: snapshots are kept by them.
    public static function make(string $class, string $case): TestCase
    {
        [$name,$row] = explode(' with data set ',$case,2)+[1=>null];
        $matches = array_values(array_filter((new \ReflectionClass($class))->getMethods(\ReflectionMethod::IS_PUBLIC),static fn($method)=>
            (\PHPUnit\Util\Test::isTestMethod($method) || preg_match('/@test\b/',(string)$method->getDocComment())) &&
            \phpunitTestName($method->getName())===$name));
        if (count($matches)!==1) throw new \RuntimeException("Unknown or ambiguous PHPUnit method: $class ($name)");
        $test = new $class($matches[0]->getName());
        if ($row!==null) $test->setData($row[0]==='#' ? (int)substr($row,1) : substr($row,1,-1),[]);
        return $test;
    }

    // setUpBeforeClass() and tearDownAfterClass() of the project: each case has its class for itself.
    public static function around(object $test, string $phase): void
    {
        $hooks = (new \PHPUnit\Metadata\Api\HookMethods(\PHPUnit\Event\Facade::emitter()))->hookMethods($test::class);
        foreach ($hooks[$phase]->methodNamesSortedByPriority() as $method) $test::$method();
    }
}
