<?php
declare(strict_types=1);
namespace TestingBridge;

/**
 * Answers what a translated mobile test makes or reads without the app. The project's file returns an
 * object, and each call runs its public method of that name.
 */
final class Data
{
    public static function asks(): bool
    {
        return parse_url($_SERVER['REQUEST_URI'] ?? '', PHP_URL_PATH) === '/api/laravel-testing/data';
    }

    public static function answer(string $file): void
    {
        if (PHP_SAPI !== 'cli-server' || getenv('APP_ENV') !== 'testing') {
            throw new \RuntimeException('Test data is only for a testing server');
        }
        if (($_SERVER['REQUEST_METHOD'] ?? '') !== 'POST') {
            self::reply(405, 'Test data is asked with POST');
            return;
        }
        try {
            $call = json_decode((string) file_get_contents('php://input'), true, flags: JSON_THROW_ON_ERROR);
            if (!is_file($file)) {
                self::reply(404, "Missing $file, which returns the object that makes the data");
                return;
            }
            $data = require $file;
            // The magic methods of the object are not part of the test's data.
            if (!is_object($data) || str_starts_with($call['method'], '__') || !is_callable([$data, $call['method']])) {
                self::reply(404, "The object of $file has no {$call['method']}");
                return;
            }
            $args = array_values($call['args']);
            // An argument the test doesn't give takes the method's default, as in JavaScript.
            foreach ((new \ReflectionMethod($data, $call['method']))->getParameters() as $index => $parameter) {
                if ($parameter->isVariadic()) {
                    break;
                }
                if (!isset($args[$index]) && $parameter->isDefaultValueAvailable()) {
                    $args[$index] = $parameter->getDefaultValue();
                } elseif (!array_key_exists($index, $args)) {
                    // PHP says which one is missing.
                    break;
                }
            }
            $value = $data->{$call['method']}(...$args);
            $body = json_encode(['value' => $value], JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE);
        } catch (\Throwable $error) {
            self::reply(500, $error::class.': '.$error->getMessage()." in {$error->getFile()}:{$error->getLine()}");
            return;
        }
        self::reply(200, $body, 'application/json');
    }

    private static function reply(int $status, string $body, string $type = 'text/plain; charset=UTF-8'): void
    {
        http_response_code($status);
        header("Content-Type: $type");
        echo $body;
    }
}
