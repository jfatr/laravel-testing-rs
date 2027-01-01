<?php
declare(strict_types=1);

namespace PestRustUnit;

use Pest\Repositories\DatasetsRepository;
use Pest\TestSuite;

// The data sets that only PHP can compute, and the test files that PHP loads itself for them. The translator
// takes the names of the rows from here (datasets.php), and a case, its row (Suite::row()).
final class PestRows
{
    // Loads a Pest file, as Pest does: it declares its functions and its classes, and keeps its tests. Returns
    // the class of its tests.
    public static function load(string $root, string $file): ?string
    {
        $path = "$root/$file";
        // Pest registers tests before Laravel converts warnings into exceptions. Keep
        // native warnings visible during registration, then restore the body handler.
        $real = realpath($path); // PHP reports the file without links.
        $previous = set_error_handler(static function (int $level, string $message, string $source, int $line) use (&$previous, $path, $real) {
            if ($level === E_WARNING && ($source === $path || $source === $real)) return false;
            return $previous ? $previous($level, $message, $source, $line) : false;
        });
        try {
            return (new \PHPUnit\Runner\TestSuiteLoader)->load($path)->getName();
        } catch (\PHPUnit\Runner\Exception) {
            return null; // Without tests.
        } finally {
            restore_error_handler();
        }
    }

    // What the data sets of each test gave. PHP computes them once for all its rows, which share their objects.
    private static array $known = [];

    // The arguments of a row, of a data set with the rows that it had when it was translated.
    public static function row(array $rows, string $label, int $count, string $test, string $file): array
    {
        if (count($rows)!==$count || $label!=='' && !isset($rows[$label]))
            throw new \RuntimeException("The data set of \"$test\" is not the one that was translated: run suite translate $file");
        return $rows[$label] ?? [];
    }

    // Name of the row => its arguments, for a test by its description.
    public static function of(string $path, string $description): array
    {
        return self::$known["$path\0$description"] ??= self::resolve($path,$description);
    }

    private static function resolve(string $path, string $description): array
    {
        $method = TestSuite::getInstance()->tests->get($path)?->methods[$description] ?? throw new \RuntimeException("Pest has no test \"$description\"");
        // repeat(3) gives the test a number of its own before the others.
        $sets = $method->repetitions>1 ? [range(1,$method->repetitions),...$method->datasets] : $method->datasets;
        return $sets===[] ? [] : DatasetsRepository::resolve($sets,$path) ?? [];
    }

    // The same for the providers of a method of a PHPUnit class.
    public static function ofMethod(string $class, string $method): array
    {
        return self::$known["$class::$method"] ??= self::provided($class,$method);
    }

    private static function provided(string $class, string $method): array
    {
        $method = new \ReflectionMethod($class,$method);
        $providers = array_map(static fn($attribute)=>$attribute->getArguments()[0],$method->getAttributes(\PHPUnit\Framework\Attributes\DataProvider::class));
        if (!$providers && preg_match_all('/@dataProvider\s+(\w+)/',(string)$method->getDocComment(),$found)) $providers = $found[1];
        $number = 0;
        $rows = [];
        foreach ($method->getAttributes(\PHPUnit\Framework\Attributes\TestWith::class) as $attribute) {
            if ($providers) throw new \RuntimeException('Mixed PHPUnit data sources');
            $item = $attribute->newInstance();
            $name = $item->name();
            $label = $name===null ? '#'.$number++ : '"'.$name.'"';
            if (isset($rows[$label])) throw new \RuntimeException("Duplicate TestWith row $label");
            $rows[$label] = $item->data();
        }
        foreach ($providers as $provider) {
            $data = (new \ReflectionMethod($class,$provider))->invoke(null);
            foreach ($data as $key=>$row) {
                $label = is_int($key) ? '#'.$number++ : '"'.$key.'"';
                if (array_key_exists($label,$rows) || count($rows)>=5000 || !is_array($row))
                    throw new \RuntimeException("Invalid or duplicate row $label for ".$method->getName());
                $rows[$label] = $row;
            }
        }
        return $rows;
    }

    // The arguments of the test for a row: what Testable::__resolveTestArguments() of Pest gives.
    public static function arguments(array $row, \ReflectionFunctionAbstract $test, object $context): array
    {
        $types = $names = [];
        foreach ($test->getParameters() as $param) {
            $names[] = $param->getName();
            $types[] = $types[$param->getName()] = $param->getType() instanceof \ReflectionNamedType ? $param->getType()->getName() : null;
        }
        $call = static fn(\Closure $closure): mixed => \Closure::bind($closure,$context,$context::class)();
        if (count($row)!==1) {
            foreach ($row as $key=>$value)
                if ($value instanceof \Closure && !in_array($types[$key] ?? null,[\Closure::class,'callable','mixed'],true)) $row[$key] = $call($value);
        } elseif (isset($row[0]) && $row[0] instanceof \Closure && !in_array($types[0] ?? null,[\Closure::class,'callable'],true)) {
            $value = $call($row[0]);
            $row = count($names)===1 || !is_array($value) ? [$value] : $value;
        }
        // By name, or in their order.
        $arguments = [];
        foreach ($row as $key=>$value) {
            $at = is_string($key) ? array_search($key,$names,true) : $key;
            if ($at===false) throw new \RuntimeException("The test has no parameter \$$key");
            $arguments[$at] = $value;
        }
        return $arguments;
    }
}
