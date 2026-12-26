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
        try {
            return (new \PHPUnit\Runner\TestSuiteLoader)->load("$root/$file")->getName();
        } catch (\PHPUnit\Runner\Exception) {
            return null; // Without tests.
        }
    }

    // Name of the row => its arguments, for a test by its description.
    public static function of(string $path, string $description): array
    {
        $method = TestSuite::getInstance()->tests->get($path)?->methods[$description] ?? throw new \RuntimeException("Pest has no test \"$description\"");
        // repeat(3) gives the test a number of its own before the others.
        $sets = $method->repetitions>1 ? [range(1,$method->repetitions),...$method->datasets] : $method->datasets;
        return $sets===[] ? [] : DatasetsRepository::resolve($sets,$path) ?? [];
    }

    // The same for the providers of a method of a PHPUnit class.
    public static function ofMethod(string $class, string $method): array
    {
        $method = new \ReflectionMethod($class,$method);
        $providers = array_map(static fn($attribute)=>$attribute->getArguments()[0],$method->getAttributes(\PHPUnit\Framework\Attributes\DataProvider::class));
        if (!$providers && preg_match_all('/@dataProvider\s+(\w+)/',(string)$method->getDocComment(),$found)) $providers = $found[1];
        $rows = [];
        foreach ($providers as $provider) {
            $data = (new \ReflectionMethod($class,$provider))->invoke(null);
            foreach ($data as $key=>$row) $rows[is_int($key) ? '#'.count($rows) : '"'.$key.'"'] = $row instanceof \Traversable ? iterator_to_array($row) : $row;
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
