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
            // Without a line, the method has attributes, and only its file says that it is the same.
            if (!$file || $line!==-1 && $method->getStartLine()!==$line || hash_file('sha256',$file)!==$hash)
                throw new \Error("The method $name is not the one that was translated: translate again");
        }
    }

    // The hooks of the folders of this test, from the files of LARAVEL_TEST_BROWSER_HELPERS, in the order of Pest:
    // before those of the test file.
    public static function enter(array $folders): void
    {
        foreach ($folders as $folder) foreach (Registry::$folderHooks[$folder] ?? throw new \Error('The case does not have the hooks of its folder: translate again') as [$when,$hook]) {
            $hook = (new \ReflectionFunction($hook))->isStatic() ? $hook : \Closure::bind($hook,context(),context()::class);
            if ($when==='beforeEach') $hook();
            else Registry::$leaving[] = $hook;
        }
    }

    // Once: Rust asks for it before the afterEach() of the test file, and the teardown for a file that has none.
    public static function leave(): void
    {
        while ($hook = array_shift(Registry::$leaving)) $hook();
    }

    // A method of the test case, whatever its visibility: this one, and not one that overrides it, when $class says so.
    // The binding calls it, with the types as strict as in the file of the test.
    public static function method(?string $class,string $name): \Closure
    {
        // What a trait gives to the test case is of the class of the test case.
        $method = new \ReflectionMethod($class===null || trait_exists($class) ? context() : $class,$name);
        return $method->getClosure($method->isStatic() ? null : context());
    }

    // A static method that only its class or those that extend it may call.
    public static function shared(string $class,string $name): \Closure
    {
        return (new \ReflectionMethod($class,$name))->getClosure();
    }

    // A private property of a class of the test case, which only that class can see.
    public static function read(string $class,string $name): mixed
    {
        return (new \ReflectionProperty($class,$name))->getValue(context());
    }

    // As read(), for $this->name ?? $other: a typed property without a value yet is null here.
    public static function peek(string $class,string $name): mixed
    {
        $property = new \ReflectionProperty($class,$name);
        return $property->isInitialized(context()) ? $property->getValue(context()) : null;
    }

    // $strict: whether the file of the class has strict types, as this one does. Reflection converts the value.
    public static function write(string $class,string $name,mixed $value,bool $strict): mixed
    {
        $property = new \ReflectionProperty($class,$name);
        if ($strict) \Closure::bind(function () use ($name,$value): void { $this->$name = $value; },context(),$class)();
        else $property->setValue(context(),$value);
        // As the class would have it, with its type.
        return $property->getValue(context());
    }

    // Where the browser goes for a URL that the project computes: a path of this case's server, or a whole URL
    // of a host that the project declares, which this same server answers unless it has a port. Any other one stops the test.
    public static function address(string $url,array $hosts): string
    {
        if (!preg_match('~^https?://~i',$url)) return applicationPath($url);
        $server = parse_url((string)Registry::$server?->url);
        $parts = parse_url($url);
        $host = strtolower((string)($parts['host'] ?? ''));
        if (strtolower($parts['scheme'] ?? '')!=='http' || $host==='' || isset($parts['user']) || isset($parts['pass']) || str_contains($url,'\\'))
            throw new \LogicException("Expected a URL of the application: $url");
        $own = $host===($server['host'] ?? null);
        foreach ($hosts as $pattern) {
            [$name,$port] = explode(':',strtolower($pattern))+[1=>null];
            if (!self::matches($host,$name)) continue;
            // A host with a port is of another server of the project, as its frontend.
            if ($port===null) $own = true;
            elseif ($port==='*' || (int)$port===($parts['port'] ?? 80)) return $url;
        }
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
