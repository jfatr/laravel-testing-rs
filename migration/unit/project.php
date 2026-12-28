<?php
declare(strict_types=1);

namespace PestRustUnit;

// What a browser test in Rust asks of the project's own test case. Written beside the bindings that use it.
final class Project
{
    // Rust has the body of these methods, as the translator read them. One that PHP would not call any more,
    // because another class or trait has it now or its file changed, stops the test.
    public static function check(array $methods): void
    {
        foreach ($methods as [$class,$name,$hash,$line]) {
            $method = $class===null ? new \ReflectionMethod(context(),$name) : new \ReflectionMethod($class,$name);
            $file = $method->getFileName();
            if (!$file || $method->getStartLine()!==$line || hash_file('sha256',$file)!==$hash)
                throw new \Error("The method $name is not the one that was translated: translate again");
        }
    }

    // A method of the test case, whatever its visibility: this one, and not one that overrides it, when $class says so.
    public static function call(?string $class,string $name,mixed ...$args): mixed
    {
        $method = new \ReflectionMethod($class ?? context(),$name);
        return $method->invokeArgs($method->isStatic() ? null : context(),$args);
    }

    // Where the browser goes for a URL that the project computes: a path of this case's server, or a whole URL
    // of a host that the project declares, which this same server answers. Any other one stops the test.
    public static function address(string $url,array $hosts): string
    {
        if (!preg_match('~^https?://~i',$url)) return applicationPath($url);
        $server = parse_url((string)Registry::$server?->url);
        $parts = parse_url($url);
        $host = strtolower((string)($parts['host'] ?? ''));
        if (strtolower($parts['scheme'] ?? '')!=='http' || $host==='' || isset($parts['user']) || isset($parts['pass']) || str_contains($url,'\\'))
            throw new \LogicException("Expected a URL of the application: $url");
        $own = $host===($server['host'] ?? null);
        foreach ($hosts as $pattern) $own = $own || self::matches($host,strtolower($pattern));
        // The browser would reach another server, or none.
        if ($own && ($parts['port'] ?? 80)===($server['port'] ?? null)) return $url;
        throw new \LogicException($own ? "Expected the port of the case's server ({$server['port']}): $url" :
            "Expected a URL of the application, or a host of \"hosts\" in the project names: $url");
    }

    // '*' is one label of the host: *.shop.localhost has ana.shop.localhost and not a.b.shop.localhost.
    private static function matches(string $host,string $pattern): bool
    {
        return preg_match('~^'.str_replace('\*','[a-z0-9_-]+',preg_quote($pattern,'~')).'$~D',$host)===1;
    }
}
