<?php
declare(strict_types=1);

namespace LaravelTestingMigration;

use PHPUnit\Framework\Assert;

final class Bridge
{
    public int $step = 0;

    private function __construct(private array $pipes) {}

    private static function scalar(mixed $value): ?string
    {
        return match (true) {
            is_int($value) => 'i'.$value,
            is_string($value) => 's'.bin2hex($value),
            is_bool($value) => $value ? 'true' : 'false',
            $value === null => 'null',
            default => null,
        };
    }

    private function send(string $text): void
    {
        $text .= "\n";
        if (fwrite($this->pipes[0],$text) !== strlen($text)) throw new \RuntimeException('Incomplete Rust reply');
    }

    private function compare(string $left, string $right, string $method, string $op): void
    {
        $this->send("$op $left $right");
        $reply = fgets($this->pipes[1]);
        if (!in_array($reply, ["ok\n","failed\n"], true)) throw new \RuntimeException('Invalid Rust response');
        Assert::assertTrue($reply === "ok\n", "Rust $method failed at step ".($this->step+1));
    }

    public function substring(string $needle, string $haystack, bool $negated): void
    {
        $this->compare(self::scalar($haystack),self::scalar($needle),'substring',$negated?'!toContain':'toContain');
    }

    public function exception(mixed $expectation, mixed $type, mixed $message): mixed
    {
        if (!$expectation instanceof \Pest\Expectation || !$expectation->value instanceof \Closure ||
            !is_string($type) || !is_string($message) || !class_exists($type)) {
            $this->send('fallback');
            $this->send('fallback');
            return $expectation->toThrow($type,$message);
        }
        $thrown = null;
        try { ($expectation->value)(); } catch (\Throwable $e) { $thrown = $e; }
        $this->substring($message,$thrown?->getMessage() ?? '', false);
        $this->compare(self::classes($thrown),self::scalar((new \ReflectionClass($type))->getName()),'toThrow','toThrow');
        return $expectation;
    }

    public function check(mixed $expectation, string $method, bool $negated, mixed ...$args): mixed
    {
        $subject = $expectation instanceof \Pest\Expectation ? $expectation->value : null;
        $left = self::scalar($subject);
        $right = self::scalar($args[0] ?? null);
        if (is_array($subject)) {
            if ($method === 'toContain') {
                $values = array_map(self::scalar(...), $subject);
                if (!in_array(null,$values,true)) $left = 'a'.implode(',', $values);
            } elseif (in_array($method,['toBeArray','toBeEmpty','toHaveCount','toBeString','toBeInt','toBeBool'],true)) {
                $left = 'a'.count($subject);
            }
        }
        if ($method === 'toThrow' || $method === 'toBeInstanceOf') {
            $left = null;
            if (is_string($args[0]) && (class_exists($args[0]) || ($method === 'toBeInstanceOf' && interface_exists($args[0])))) {
                $right = self::scalar((new \ReflectionClass($args[0]))->getName());
                if ($method === 'toThrow' && $subject instanceof \Closure) {
                    $thrown = null;
                    try { $subject(); } catch (\Throwable $e) { $thrown = $e; }
                    $left = self::classes($thrown);
                } elseif ($method === 'toBeInstanceOf') {
                    $left = self::classes($subject);
                }
            }
        } elseif ($method === 'toHaveKey') {
            $left = null;
            if (is_array($subject) && (is_int($args[0]) || (is_string($args[0]) && !str_contains($args[0],'.') && $args[0] !== ''))) {
                $left = 'a'.implode(',',array_map(self::scalar(...),array_keys($subject)));
                $right = self::scalar(array_key_first([$args[0]=>true]));
            }
        } elseif ($method === 'toEqual' && !(is_int($subject) && is_int($args[0]) || is_bool($subject) && is_bool($args[0]))) {
            $left = null;
        }
        if (!$expectation instanceof \Pest\Expectation ||
            ($method === 'toHaveCount' && (!is_array($subject) || !is_int($args[0]))) ||
            (in_array($method,['toContain','toStartWith','toEndWith'],true)
                && !(is_string($subject) && is_string($args[0])) && !($method === 'toContain' && is_array($subject))) ||
            ((str_starts_with($method,'toBeGreater') || str_starts_with($method,'toBeLess'))
                && (!is_int($subject) || !is_int($args[0])))) $left = null;
        if ($left === null || $right === null) {
            $this->send('fallback');
            return ($negated ? $expectation->not : $expectation)->$method(...$args);
        }
        $this->compare($left,$right,$method,($negated?'!':'').$method);
        return $expectation;
    }

    private static function classes(mixed $value): string
    {
        if (!is_object($value)) return 'a';
        $types = [$value::class, ...array_values(class_parents($value)), ...array_values(class_implements($value))];
        return 'a'.implode(',',array_map(self::scalar(...),$types));
    }

    public function jsonPath(mixed $response, mixed $path, mixed $expected): mixed
    {
        $right = self::scalar($expected);
        if ($right !== null && is_string($path) && is_object($response) &&
            get_class($response) === \Illuminate\Testing\TestResponse::class) {
            $left = self::scalar($response->json($path));
            if ($left !== null) {
                $this->compare($left,$right,'assertJsonPath','eq');
                return $response;
            }
        }
        $this->send('fallback');
        return $response->assertJsonPath($path,$expected);
    }

    // Keep the JSON:API package's document, header and link validation.
    public function document(mixed $response, string $method, int $status, array $args): mixed
    {
        if ($method === 'assertHasError') $status = $args[0] ?? null;
        if ($method === 'assertErrorStatus') $status = is_array($args[0] ?? null) ? ($args[0]['status'] ?? null) : null;
        if ($response instanceof \LaravelJsonApi\Testing\TestResponse && preg_match('/^[1-5][0-9]{2}$/D',(string)$status)) {
            $this->compare('i'.$response->getStatusCode(),'i'.$status,$method,'eq');
        } else {
            $this->send('fallback');
        }
        return $response->$method(...$args);
    }

    public function http(mixed $response, string $method, int $status): mixed
    {
        if (!is_object($response) || get_class($response) !== \Illuminate\Testing\TestResponse::class) {
            $this->send('fallback');
            return $method === 'assertStatus' ? $response->$method($status) : $response->$method();
        }
        $this->compare('i'.$response->getStatusCode(),'i'.$status,$method,$method === 'assertSuccessful' ? 'success' : 'eq');
        if ($method === 'assertNoContent') Assert::assertEmpty($response->getContent());
        return $response;
    }

    public static function steps(int $index, int $count): \Generator
    {
        $process = proc_open([__DIR__.'/steps', (string)$index], [0=>['pipe','r'],1=>['pipe','w']], $pipes);
        if (!is_resource($process)) throw new \RuntimeException('Cannot start Rust plan');
        $state = new self($pipes);
        $next = 0;
        try {
            while (($line = fgets($pipes[1])) !== false) {
                $command = rtrim($line);
                if ($command === 'complete' && $next === $count) break;
                if ($command !== (string)$next || $next >= $count) throw new \RuntimeException('Invalid Rust step');
                $state->step = $next++;
                yield $state;
                $state->send('done');
            }
            if ($line === false) throw new \RuntimeException('Rust plan ended early');
        } finally {
            fclose($pipes[0]);
            fclose($pipes[1]);
            $exit = proc_close($process);
        }
        if ($exit !== 0) throw new \RuntimeException('Rust plan failed');
    }
}
