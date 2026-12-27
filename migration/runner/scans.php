<?php
declare(strict_types=1);

namespace PestRustUnit;

use BladeUI\Icons\Factory as Icons;
use BladeUI\Icons\IconsManifest;
use Illuminate\Console\Application as Artisan;
use Illuminate\Console\Command;
use Illuminate\Contracts\Console\Kernel as KernelContract;
use Illuminate\Filesystem\Filesystem;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Bootstrap\BootProviders;
use Illuminate\Foundation\Console\Kernel;
use Illuminate\Foundation\Support\Providers\EventServiceProvider;

// Laravel reads whole folders at every boot: commands, event listeners and, for each package,
// the project's migrations. So do Filament, for its stubs and the project's resources, and
// blade-icons, for every icon. The pool reads them once and the cases of a shared batch boot from
// that, as they do with the configuration and the routes. After its boot, an application holds
// what it would hold without this.
final class BootScans
{
    public static ?array $commands = null;
    private static ?string $events = null;
    public static array $paths = [];
    // The icons of blade-icons' sets, and those sets.
    private static ?array $icons = null;

    public static function compile(Application $app): void
    {
        // Only Laravel's own kernel discovers commands. Read the folders it would read.
        $kernel = $app->make(KernelContract::class);
        if ($kernel::class===Kernel::class) self::$commands = \Closure::bind(static function () use ($kernel,$app): array {
            $found = [];
            $namespace = $app->getNamespace();
            foreach ($kernel->commandPaths as $path) {
                $found[$path] = [];
                if (!is_dir($path)) continue;
                foreach ($kernel->findCommands([$path]) as $file) {
                    $class = $kernel->commandClassFromFile($file,$namespace);
                    if (is_subclass_of($class,Command::class) && !(new \ReflectionClass($class))->isAbstract()) $found[$path][] = $class;
                }
            }
            return $found;
        },null,Kernel::class)();
        // Read already if the boot needed them.
        if (class_exists(IconsManifest::class,false) && property_exists(IconsManifest::class,'manifest') &&
            $app->resolved(IconsManifest::class) && $app->resolved(Icons::class)) {
            $icons = (new \ReflectionProperty(IconsManifest::class,'manifest'))->getValue($app->make(IconsManifest::class));
            if ($icons!==null) self::$icons = [$icons,$app->make(Icons::class)->all()];
        }
        if ($app->eventsAreCached() || isset($_SERVER['APP_EVENTS_CACHE']) || isset($_ENV['APP_EVENTS_CACHE']) || getenv('APP_EVENTS_CACHE')) return;
        // The content of `php artisan event:cache`.
        $events = [];
        foreach ($app->getProviders(EventServiceProvider::class) as $provider) {
            $events[$provider::class] = array_merge_recursive($provider->shouldDiscoverEvents() ? $provider->discoverEvents() : [],$provider->listens());
        }
        $path = Suite::temporaryDirectory().'/events-'.getmypid().'.php';
        if (file_put_contents($path,'<?php return '.var_export($events,true).';')) self::$events = $path;
    }

    // Before the providers of a case's application register.
    public static function reuse(Application $app): void
    {
        BootFilesystem::start($app);
        if (self::$icons!==null) $app->resolving(IconsManifest::class,static function (IconsManifest $manifest): void {
            if (BootFilesystem::$booting) (new \ReflectionProperty($manifest,'manifest'))->setValue($manifest,self::$icons[0]);
        });
        $app->extend('files',static fn(Filesystem $files): Filesystem=>$files::class===Filesystem::class ? new BootFilesystem : $files);
        if (self::$events!==null) {
            $_SERVER['APP_EVENTS_CACHE'] = self::$events;
            $app->instance('events.cached',true);
        }
        if (self::$commands===null) return;
        $app->afterBootstrapping(BootProviders::class,static function (Application $app): void {
            $kernel = $app->make(KernelContract::class);
            if ($kernel::class!==Kernel::class) return;
            \Closure::bind(static function () use ($kernel): void {
                if ($kernel->commandsLoaded || !$kernel->commandPaths || array_diff_key(array_flip($kernel->commandPaths),BootScans::$commands)) return;
                BootScans::$paths = [$kernel->commandPaths,$kernel->commandRoutePaths];
                $kernel->commandPaths = [];
                array_unshift($kernel->commandRoutePaths,__DIR__.'/scanned-commands.php');
            },null,Kernel::class)();
        });
    }

    // Kernel::discoverCommands() with the classes the pool found, in the same order.
    public static function addCommands(Kernel $kernel): void
    {
        \Closure::bind(static function () use ($kernel): void {
            [$kernel->commandPaths,$kernel->commandRoutePaths] = BootScans::$paths;
            BootScans::$paths = [];
            $paths = array_values(array_filter(array_unique($kernel->commandPaths),'is_dir'));
            if (!$paths) return;
            $kernel->loadedPaths = array_values(array_unique(array_merge($kernel->loadedPaths,$paths)));
            foreach ($paths as $path) foreach (BootScans::$commands[$path] as $class) {
                Artisan::starting(static function ($artisan) use ($class): void {
                    $artisan->resolve($class);
                });
            }
        },null,Kernel::class)();
    }

    public static function finish(Application $app): void
    {
        BootFilesystem::$booting = false;
        $app->forgetExtenders('files');
        if ($app->resolved('files') && $app['files'] instanceof BootFilesystem) $app->instance('files',new Filesystem);
        if (self::$commands!==null) $app['events']->forget('bootstrapped: '.BootProviders::class);
        if (self::$icons!==null && $app->resolved(Icons::class) && $app->make(Icons::class)->all()!=self::$icons[1]) {
            throw new \LogicException('The sets of icons are not those of the pool: set cached_boot = false');
        }
        if (self::$events===null) return;
        unset($_SERVER['APP_EVENTS_CACHE']);
        $app->instance('events.cached',false);
        // A provider that the pool's application did not have would boot without its listeners.
        $known = array_keys(require self::$events);
        foreach ($app->getProviders(EventServiceProvider::class) as $provider) {
            if (!in_array($provider::class,$known,true)) throw new \LogicException('The cached events lack '.$provider::class);
        }
    }
}

// The routes compiled once. A test can add one with a name and refresh the lookups, which Laravel's own class ignores.
final class BootRoutes extends \Illuminate\Routing\CompiledRouteCollection
{
    // As Router::setCompiledRoutes().
    public static function install(\Illuminate\Routing\Router $router, array $cached): void
    {
        (function () use ($cached): void {
            $this->routes = (new BootRoutes($cached['compiled'],$cached['attributes']))->setRouter($this)->setContainer($this->container);
            $this->container->instance('routes',$this->routes);
        })->call($router);
    }

    public function refreshNameLookups(): void
    {
        $this->routes->refreshNameLookups();
    }

    public function refreshActionLookups(): void
    {
        $this->routes->refreshActionLookups();
    }
}

// The application's filesystem while it boots: a folder listed once stays listed. For files(), one of the
// application that it does not write to.
// File::shouldReceive() makes a double of it.
class BootFilesystem extends Filesystem
{
    public static bool $booting = false;
    private static array $globs = [];
    private static array $files = [];
    private static string $root = '';
    private static string $storage = '';

    public static function start(Application $app): void
    {
        self::$booting = true;
        self::$root = $app->basePath().'/';
        self::$storage = $app->storagePath();
    }

    // allFiles() calls it too.
    public function files($directory, $hidden = false, array|string|int $depth = 0)
    {
        if (!self::$booting || !is_string($directory) || !str_starts_with($directory,self::$root) || str_starts_with($directory,self::$storage) ||
            str_contains(substr($directory,strlen(self::$root)-1),'/.')) {
            return parent::files($directory,$hidden,$depth);
        }
        return self::$files[serialize([$directory,$hidden,$depth])] ??= parent::files($directory,$hidden,$depth);
    }

    public function glob($pattern, $flags = 0)
    {
        if (!self::$booting) return parent::glob($pattern,$flags);
        return self::$globs[$flags.' '.$pattern] ??= parent::glob($pattern,$flags);
    }
}
