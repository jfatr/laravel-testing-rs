<?php
// vendor/autoload.php of an application, with what contexts.php needs of Pest, PHPUnit and Laravel.
// PARSER: the folder of nikic/php-parser, for a trait that a test file declares.
namespace Pest {
    final class TestSuite
    {
        public object $tests;
        /** The test file that is being loaded. */
        public string $file = '';
        private static ?self $instance = null;
        public static function getInstance(string $root = '', string $tests = ''): self
        {
            if (self::$instance) return self::$instance;
            self::$instance = new self;
            self::$instance->tests = new class {
                private array $uses = [];
                private array $cases = [];
                public function use(string $path, array $types): void
                {
                    foreach ($types as $type)
                        if (!class_exists($type) && !trait_exists($type)) throw new \Exception("The class or trait $type does not exist");
                    $this->uses[$path] = [[...$this->uses[$path][0] ?? [],...$types]];
                }
                public function add(string $file, string $name): object
                {
                    $this->cases[$file] ??= (object)['methods'=>[]];
                    return $this->cases[$file]->methods[$name] = new class {
                        public array $groups = [];
                        public array $attributes = [];
                        public function group(string $name): void { $this->groups[] = $name; }
                    };
                }
                public function get(string $file): ?object { return $this->cases[$file] ?? null; }
            };
            return self::$instance;
        }
    }
    final class Kernel
    {
        public static function boot(mixed ...$arguments): self
        {
            TestSuite::getInstance()->file = getcwd().'/tests/Pest.php';
            if (is_file(getcwd().'/tests/Pest.php')) require getcwd().'/tests/Pest.php';
            return new self;
        }
    }
}
namespace PHPUnit\Runner {
    class Exception extends \Exception {}
    final class TestSuiteLoader
    {
        public function load(string $file): void
        {
            \Pest\TestSuite::getInstance()->file = $file;
            require_once $file;
        }
    }
}
namespace PHPUnit\TextUI\Configuration { final class Builder { public function build(array $arguments): void {} } }
namespace Symfony\Component\Console\Input { final class ArrayInput { public function __construct(array $input) {} } }
namespace Symfony\Component\Console\Output { final class NullOutput {} }
namespace PestRustUnit { trait FeatureLifecycle {} }
namespace {
    function uses(string ...$types): object
    {
        return new class($types, \Pest\TestSuite::getInstance()->file) {
            private string $path;
            public function __construct(private array $types, private string $file) { $this->path = $file; }
            public function in(string $path): void { $this->path = realpath(dirname($this->file).'/'.$path); }
            public function __destruct() { \Pest\TestSuite::getInstance()->tests->use($this->path, $this->types); }
        };
    }
    function it(string $name): object
    {
        $suite = \Pest\TestSuite::getInstance();
        return $suite->tests->add($suite->file, "it $name");
    }
    spl_autoload_register(static function (string $class): void {
        if (str_starts_with($class, 'PhpParser\\')) require getenv('PARSER').'/lib/'.str_replace('\\', '/', $class).'.php';
        $file = getcwd().'/tests/'.basename(str_replace('\\', '/', $class)).'.php';
        if (is_file($file)) require_once $file;
    });
}
