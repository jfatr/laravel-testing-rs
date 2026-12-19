<?php

// `suite ... --tia`: ask Pest's own Test Impact Analysis which test files
// `vendor/bin/pest --tia` would execute, without running a test.
//
// Usage, from the application's root: php tia.php OUTPUT.json
//
// Pest boots as bin/pest boots it (tests/Pest.php configures the analysis: its
// directory, watch patterns, default branch), then its Tia plugin handles the
// arguments of a `--tia` run, which loads the graph, reconciles its fingerprint,
// reads the changed files and computes the affected set. The plugin's state is
// an overlay in memory: whatever Pest would delete or rewrite (a graph recorded
// for another composer.lock, results dropped for another PHP) changes nothing
// on disk, and the plugin is told its graph is written so that nothing records.
//
// OUTPUT.json: {"full": true, "reason": "..."} when Pest would execute the whole
// suite, otherwise {"full": false, "files": [...]}: every test file Pest executes
// instead of replaying, which are the affected files, the files of the tests that
// failed before (Pest re-runs them), the test files the graph does not know and
// the files none of whose results the baseline holds.

declare(strict_types=1);

use Pest\Contracts\Bootstrapper;
use Pest\Kernel;
use Pest\Plugins\Actions\CallsBoot;
use Pest\Plugins\Actions\CallsHandleArguments;
use Pest\Plugins\Actions\CallsHandleOriginalArguments;
use Pest\Plugins\Tia;
use Pest\Plugins\Tia\Bootstrapper as TiaBootstrapper;
use Pest\Plugins\Tia\Contracts\State;
use Pest\Plugins\Tia\Graph;
use Pest\Plugins\Tia\Storage;
use Pest\Support\ComposerProject;
use Pest\Support\Container;
use Pest\TestSuite;
use PHPUnit\TextUI\Application;
use Symfony\Component\Console\Input\ArgvInput;
use Symfony\Component\Console\Input\InputInterface;
use Symfony\Component\Console\Output\OutputInterface;
use Symfony\Component\Console\Output\StreamOutput;

$target = $argv[1] ?? null;

if (! is_string($target)) {
    fwrite(STDERR, "Usage: php tia.php OUTPUT.json\n");
    exit(2);
}

$answer = static function (array $result) use ($target): never {
    file_put_contents($target, json_encode($result, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES)."\n");
    exit(0);
};

$full = static fn (string $reason): never => $answer(['full' => true, 'reason' => $reason]);

$autoload = getcwd().'/vendor/autoload.php';

if (! is_file($autoload)) {
    $full('the application has no vendor/autoload.php');
}

require $autoload;

if (! class_exists(Tia::class) || ! interface_exists(State::class)) {
    $full('this Pest has no Test Impact Analysis');
}

// Writes go to memory; deletions hide the file. Reads see both.
final class OverlayState implements State
{
    /** @var array<string, string|null> */
    private array $changes = [];

    public function __construct(private readonly State $disk) {}

    public function read(string $key): ?string
    {
        return array_key_exists($key, $this->changes) ? $this->changes[$key] : $this->disk->read($key);
    }

    public function write(string $key, string $content): bool
    {
        $this->changes[$key] = $content;

        return true;
    }

    public function delete(string $key): bool
    {
        $this->changes[$key] = null;

        return true;
    }

    public function exists(string $key): bool
    {
        return array_key_exists($key, $this->changes) ? $this->changes[$key] !== null : $this->disk->exists($key);
    }

    public function keysWithPrefix(string $prefix): array
    {
        $keys = array_fill_keys($this->disk->keysWithPrefix($prefix), true);

        foreach ($this->changes as $key => $content) {
            if (str_starts_with($key, $prefix)) {
                if ($content === null) {
                    unset($keys[$key]);
                } else {
                    $keys[$key] = true;
                }
            }
        }

        return array_keys($keys);
    }
}

$property = static function (object $object, string $name): mixed {
    return (new ReflectionProperty($object, $name))->getValue($object);
};

// The arguments of the CI run (`pest --parallel --processes=N --tia`) less the
// parallel ones, which would start the workers. Neither enters the fingerprint.
$arguments = ['vendor/bin/pest', '--tia'];
$_SERVER['argv'] = $arguments;
$_SERVER['COLLISION_PRINTER'] = 'DefaultPrinter';
$GLOBALS['_composer_autoload_path'] = $autoload;
$GLOBALS['_composer_bin_dir'] ??= dirname($autoload).'/bin';

$output = new StreamOutput(STDERR, OutputInterface::VERBOSITY_NORMAL, false);
$testSuite = TestSuite::getInstance(ComposerProject::rootPath($autoload), 'tests');

try {
    // Kernel::boot, with the plugin's state wrapped as soon as its bootstrapper sets it.
    $container = Container::getInstance();
    $container
        ->add(TestSuite::class, $testSuite)
        ->add(InputInterface::class, new ArgvInput($arguments))
        ->add(OutputInterface::class, $output)
        ->add(Container::class, $container);
    $kernel = new Kernel(new Application, $output);
    register_shutdown_function($kernel->shutdown(...));

    foreach ((new ReflectionClassConstant(Kernel::class, 'BOOTSTRAPPERS'))->getValue() as $class) {
        $bootstrapper = $container->get($class);
        assert($bootstrapper instanceof Bootstrapper);
        $bootstrapper->boot();

        if ($class === TiaBootstrapper::class) {
            $disk = $container->get(State::class);
            assert($disk instanceof State);
            $container->add(State::class, new OverlayState($disk));
        }
    }

    CallsBoot::execute();
    (new ReflectionProperty($kernel, 'booted'))->setValue($kernel, true);
    $container->add(Kernel::class, $kernel);

    CallsHandleOriginalArguments::execute($arguments);
    CallsHandleArguments::execute($arguments);

    $tia = $container->get(Tia::class);
    assert($tia instanceof Tia);
} catch (Throwable $error) {
    $full('Pest could not start its analysis: '.$error->getMessage());
}

// Nothing records: the run never happens.
(new ReflectionProperty($tia, 'graphWritten'))->setValue($tia, true);

if (! $property($tia, 'state') instanceof OverlayState) {
    $full('Pest read its analysis before this script could keep it unchanged');
}

$graph = $property($tia, 'replayGraph');
$driverAvailable = $property($tia, 'recorder')->driverAvailable();

if ($property($tia, 'fullSuiteFallbackRan') === true || $property($tia, 'replayRan') !== true || ! $graph instanceof Graph) {
    $drift = $property($tia, 'driftLabel');
    $fresh = $property($tia, 'freshGraphReason');
    $full(match (true) {
        is_string($drift) => "$drift changed since the baseline",
        is_string($fresh) => $fresh,
        $property($tia, 'graphUnreachable') === true => 'the baseline commit is not in this history',
        ! $property($tia, 'state')->exists(Tia::KEY_GRAPH) => 'no baseline graph in '.Storage::tempDir($testSuite->rootPath),
        ! $driverAvailable => 'PHP changed and this PHP has no coverage driver (pcov, or Xdebug in coverage mode)',
        default => 'Pest runs the whole suite (its message above says why)',
    });
}

$branch = $property($tia, 'branch');
$root = rtrim($testSuite->rootPath, '/').'/';
$affected = array_keys($property($tia, 'affectedFiles'));
$rerun = $graph->testFilesToRerun($branch);

// Pest executes, test by test, what it cannot replay: a test without a result in the baseline.
$baseline = (new ReflectionMethod($graph, 'baselineFor'))->invoke($graph, $branch, null);
$withResults = [];

foreach ($baseline['results'] as $result) {
    $file = $result['file'] ?? '';

    if ($file !== '') {
        $withResults[str_starts_with($file, $root) ? substr($file, strlen($root)) : $file] = true;
    }
}

$unknown = [];
$unreplayed = [];
$directory = new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root.'tests', FilesystemIterator::SKIP_DOTS));

foreach ($directory as $file) {
    $path = substr($file->getPathname(), strlen($root));

    if (! str_ends_with($path, 'Test.php')) {
        continue;
    }

    if (! $graph->knowsTest($path)) {
        $unknown[] = $path;
    } elseif (! isset($withResults[$path])) {
        $unreplayed[] = $path;
    }
}

$files = array_values(array_unique([...$affected, ...$rerun, ...$unknown, ...$unreplayed]));
sort($files);

$answer([
    'full' => false,
    'files' => $files,
    'affected' => $affected,
    'rerun' => $rerun,
    'unknown' => $unknown,
    'unreplayed' => $unreplayed,
]);
