<?php
declare(strict_types=1);

namespace PestRustUnit;

// Each batch forks its slots, and with compiled files (compiled.php), or without OPcache, each slot would read some 900
// classes of the framework again. A slot leaves the names of those that it loaded, and the pool loads them before it forks the next
// ones, which find them there. The next run starts with them.
// Only the framework, what it requires and what runs the tests: a case can ask whether a class of the application is
// loaded, or put a double in the place of one that is not yet. So do some with a class of the framework: see doubled().
final class KeptClasses
{
    private const ROOTS = ['laravel/framework','laravel/octane','phpunit/phpunit','pestphp/pest','mockery/mockery','fakerphp/faker'];
    private static ?array $folders = null; // folder of a package => true
    private static string $of = ''; // the packages and the doubles that a list is of
    private static ?array $doubled = null; // short name of a class => true
    private static array $known = [];
    private static array $before = [];

    /** What the last runs with these packages left. */
    public static function start(string $root, ?string $file, array $tests): void
    {
        self::$folders = self::packages($root.'/vendor/composer');
        if (!self::$folders) return;
        self::$doubled = self::doubled($root,$tests);
        self::$of = hash('xxh128',PHP_VERSION.implode(' ',array_keys(self::$doubled)).@file_get_contents($root.'/vendor/composer/installed.json'));
        if ($file===null) return;
        $kept = json_decode((string)@file_get_contents($file),true);
        if (is_array($kept) && ($kept['of'] ?? null)===self::$of) self::load($kept['classes']);
    }

    /** In a slot, when it is forked and when it ends. */
    public static function watch(string $queue): void
    {
        if (!self::$folders) return;
        self::$before = array_map(count(...),self::declared());
        $pid = getmypid();
        register_shutdown_function(static function () use ($queue,$pid): void {
            if (getmypid()!==$pid) return;
            $names = array_filter(array_merge(...array_map(array_slice(...),self::declared(),self::$before)),self::plain(...));
            if (!$names) return;
            file_put_contents("$queue/classes-$pid.tmp",implode("\n",$names));
            @rename("$queue/classes-$pid.tmp","$queue/classes-$pid.list");
        });
    }

    /** In the pool, before it forks more. */
    public static function take(string $queue): void
    {
        foreach (self::$folders ? glob("$queue/classes-*.list") : [] as $list) {
            $names = explode("\n",(string)@file_get_contents($list));
            // Another pool can have taken it.
            if (@unlink($list)) self::load($names);
        }
    }

    public static function keep(?string $file): void
    {
        if ($file===null || !self::$known) return;
        $kept = json_encode(['of'=>self::$of,'classes'=>array_keys(self::$known)],JSON_THROW_ON_ERROR);
        if ($kept===@file_get_contents($file)) return;
        if (@file_put_contents("$file.".getmypid(),$kept)!==false) @rename("$file.".getmypid(),$file);
    }

    /** One of these classes that a test doubles, or null. */
    public static function double(array $names, string $root, array $tests): ?string
    {
        self::$doubled ??= self::doubled($root,$tests);
        return array_find($names,static fn(string $name): bool => isset(self::$doubled[substr((string)strrchr('\\'.$name,'\\'),1)]));
    }

    private static function load(array $names): void
    {
        foreach ($names as $name) {
            if (isset(self::$known[$name]) || !self::file($name)) continue;
            try {
                if (class_exists($name) || interface_exists($name) || trait_exists($name)) self::$known[$name] = true;
            } catch (\Throwable) {
                // What it needs is gone: the case that uses it says so.
            }
        }
    }

    /** The file of a class of these packages, as Composer has it. */
    private static function file(string $name): ?string
    {
        foreach (\Composer\Autoload\ClassLoader::getRegisteredLoaders() as $loader) if ($file = $loader->findFile($name)) {
            return ($file = realpath($file)) && self::ours($file) ? $file : null;
        }
        return null;
    }

    /** Whether a class of a slot is the one of its package, and nothing that a test doubles comes with it. */
    private static function plain(string $name): bool
    {
        if (str_contains($name,'@anonymous') || !($file = self::file($name)) || realpath((string)(new \ReflectionClass($name))->getFileName())!==$file) return false;
        foreach (self::$doubled ? [$name,...class_parents($name),...class_implements($name),...class_uses($name)] : [] as $one) {
            if (isset(self::$doubled[substr((string)strrchr('\\'.$one,'\\'),1)])) return false;
        }
        return true;
    }

    /**
     * The names in the files of the tests that declare a class with the name of another, as Mockery's `overload:` and
     * `alias:` do. PHP has one class of a name: their case needs that nobody loaded it.
     */
    private static function doubled(string $root, array $tests): array
    {
        if (is_dir($root.'/tests')) foreach (new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($root.'/tests',\FilesystemIterator::SKIP_DOTS)) as $file) {
            // The tests of this run are in $tests already.
            if ($file->getExtension()==='php' && !str_ends_with($file->getFilename(),'Test.php')) $tests[] = $file->getPathname();
        }
        $names = [];
        foreach (array_unique($tests) as $test) {
            $code = (string)@file_get_contents($test);
            $all = preg_match_all('/\b(?:overload|alias):(?!:)/',$code);
            // 'overload:Some\Name' and 'overload:'.Name::class.
            $said = preg_match_all('/\b(?:overload|alias):(?:[\'"]\s*\.\s*)?\\\\*((?:\w+\\\\+)*+\w+)(?=::class|\s*[\'",])/',$code,$found);
            foreach ($found[1] as $name) $names[substr((string)strrchr('\\'.$name,'\\'),1)] = true;
            // Any other form can be of each name in the file.
            if (($said<$all || $all && preg_match('/\buse\s[^;]*\sas\s/i',$code) || preg_match('/\bclass_alias\s*\(/i',$code) || preg_match('/^\s*namespace\s+(?:Illuminate|Symfony|Carbon|Faker|Mockery|PHPUnit)\b/mi',$code))
                && preg_match_all('/\w+/',$code,$words)) $names += array_fill_keys($words[0],true);
        }
        ksort($names);
        return $names;
    }

    private static function ours(string $file): bool
    {
        for ($folder=dirname($file);$folder!==dirname($folder);$folder=dirname($folder)) if (isset(self::$folders[$folder])) return true;
        return false;
    }

    private static function declared(): array
    {
        return [get_declared_interfaces(),get_declared_traits(),get_declared_classes()];
    }

    private static function packages(string $composer): array
    {
        $installed = json_decode((string)@file_get_contents($composer.'/installed.json'),true)['packages'] ?? [];
        $installed = array_column($installed,null,'name');
        $folders = [];
        $seen = [];
        for ($left=self::ROOTS;$left;) {
            $name = array_pop($left);
            if (isset($seen[$name]) || !isset($installed[$name])) continue;
            $seen[$name] = true;
            if ($folder = realpath($composer.'/'.($installed[$name]['install-path'] ?? ''))) $folders[$folder] = true;
            array_push($left,...array_keys($installed[$name]['require'] ?? []));
        }
        return $folders;
    }
}
