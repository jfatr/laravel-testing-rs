<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Foundation\Application;

// For `suite bisect`: what the cases before one left behind, seen as that one is about to begin. Two of these
// pictures tell what a case changed, and giving the old values back tells which change matters.
final class State
{
    // Of the runner, of the test framework, and of Composer: not of the application.
    private const string OWN = '/^(PestRustUnit|PHPUnit|Pest|SebastianBergmann|Composer|ComposerAutoloaderInit\w*|PhpParser)(\\\\|$)/';
    // Says when and where the process runs, or is a figure of this run.
    private const string RUN = '/^(UNIT_\w+|TMPDIR|REQUEST_TIME(_FLOAT)?|argv|argc|TEST_TOKEN|_)$/';

    // UNIT_STATE: a JSON file with the case, the file for its picture and what to give back before it.
    public static function visit(string $case, string $directory, Application $app): void
    {
        $order = json_decode(file_get_contents(getenv('UNIT_STATE')),true,flags:JSON_THROW_ON_ERROR);
        if ($order['case']!==$case || $order['batch']!==basename($directory)) return;
        if ($order['restore']) self::restore(json_decode(file_get_contents($order['from']),true,flags:JSON_THROW_ON_ERROR),$order['restore']);
        if ($order['save']) file_put_contents($order['save'],json_encode(self::take($app),JSON_THROW_ON_ERROR|JSON_INVALID_UTF8_SUBSTITUTE));
    }

    /** @return array<string, array{text: string, back: bool, value?: string}> back: whether restore() can undo a change of it. */
    public static function take(Application $app): array
    {
        $state = [];
        $add = static function (string $name, mixed $value, bool $back = true) use (&$state): void {
            $entry = ['text'=>self::describe($value),'back'=>$back];
            if ($back && self::plain($value) && strlen($text = serialize($value))<1<<16) $entry['value'] = base64_encode($text);
            $state[$name] = $entry;
        };
        foreach (ini_get_all(null,false) as $name=>$value) $add("ini $name",$value);
        foreach (['environment'=>getenv(),'$_ENV'=>$_ENV,'$_SERVER'=>$_SERVER] as $kind=>$values)
            foreach ($values as $name=>$value) if (!preg_match(self::RUN,(string)$name)) $add("$kind $name",$value);
        $add('time zone',date_default_timezone_get());
        $add('locale',setlocale(LC_ALL,'0'));
        $add('mb_internal_encoding',mb_internal_encoding());
        $add('mb_substitute_character',mb_substitute_character());
        $add('umask',umask());
        $add('working directory',getcwd());
        $add('libxml_use_internal_errors',libxml_use_internal_errors());
        $add('output buffers',ob_get_level(),false);
        foreach (['error'=>['set_error_handler','restore_error_handler'],'exception'=>['set_exception_handler','restore_exception_handler']] as $kind=>[$set,$undo]) {
            $add("$kind handler",$set(null),false);
            $undo();
        }
        $add('stream wrappers',stream_get_wrappers(),false);
        $add('autoloaders',count(spl_autoload_functions()),false);
        // Not SIGKILL nor SIGSTOP, which have none.
        if (function_exists('pcntl_signal_get_handler'))
            foreach (array_diff(range(1,31),[SIGKILL,SIGSTOP]) as $signal) $add("handler of signal $signal",pcntl_signal_get_handler($signal),false);
        $add('garbage collector',gc_enabled(),false);
        foreach ($GLOBALS as $name=>$value) if (!preg_match('/^(_|argv$|argc$|__composer)/',(string)$name)) $add("global \$$name",$value);
        foreach (get_defined_constants(true)['user'] ?? [] as $name=>$value) if (!preg_match('/^(UNIT_|PestRustUnit)/',$name)) $add("constant $name",$value,false);
        foreach (get_declared_classes() as $class) {
            $type = new \ReflectionClass($class);
            if ($type->isInternal() || preg_match(self::OWN,$class)) continue;
            foreach ($type->getProperties(\ReflectionProperty::IS_STATIC) as $property) {
                if ($property->getDeclaringClass()->getName()!==$class || !$property->isInitialized()) continue;
                $value = $property->getValue();
                if (!$property->hasDefaultValue() || $value!==$property->getDefaultValue()) $add("static $class::\${$property->getName()}",$value);
            }
            foreach ($type->getMethods() as $method) {
                if ($method->isInternal() || $method->getDeclaringClass()->getName()!==$class) continue;
                foreach ($method->getStaticVariables() as $name=>$value) if ($value!==null) $add("static \$$name of $class::{$method->getName()}()",$value,false);
            }
        }
        foreach (get_defined_functions()['user'] as $function) {
            $function = new \ReflectionFunction($function);
            if (str_starts_with((string)$function->getFileName(),dirname(__DIR__).'/')) continue;
            foreach ($function->getStaticVariables() as $name=>$value) if ($value!==null) $add("static \$$name of {$function->getName()}()",$value,false);
        }
        foreach (self::outside($app) as $name=>$value) $add($name,$value,false);
        return $state;
    }

    // What outlives the process: the rows of the worker's databases, the files of the application, Redis.
    private static function outside(Application $app): array
    {
        $found = [];
        $names = array_map(static fn(string $name): string => Suite::workerDatabase($name,(string)getenv('TEST_TOKEN')),Suite::config()['databases']);
        $config = $app['config'];
        $default = (string)$config->get('database.default');
        $driver = $config->get("database.connections.$default.driver");
        // Laravel's configuration has one connection for each driver, all with the same address and name: another
        // driver would wait for an answer of this server.
        foreach ([$default=>$config->get("database.connections.$default")]+$config->get('database.connections',[]) as $connection=>$settings) {
            if (($settings['driver'] ?? null)!==$driver || !in_array($settings['database'] ?? null,$names,true)) continue;
            $names = array_diff($names,[$settings['database']]);
            try {
                $database = $app['db']->connection($connection);
                foreach ($database->getSchemaBuilder()->getTables($database->getDriverName()==='mysql' ? $database->getDatabaseName() : null) as $table)
                    $found["rows of {$table['name']} ($connection)"] = $database->table($table['schema_qualified_name'] ?? $table['name'])->count();
                if ($database->getDriverName()==='pgsql')
                    foreach ($database->select('select sequencename as name, last_value as value from pg_sequences') as $row) $found["sequence $row->name ($connection)"] = $row->value;
            } catch (\Throwable) {
                // Without its tables a database says nothing.
            }
            $app['db']->purge($connection);
        }
        foreach ([$app->storagePath(),$app->bootstrapPath('cache'),$app->publicPath('storage')] as $folder) {
            if (!is_dir($folder)) continue;
            $files = new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($folder,\FilesystemIterator::SKIP_DOTS));
            foreach ($files as $file) {
                $path = ltrim(substr((string)$file,strlen($app->basePath())),'/');
                // Laravel writes these for itself.
                if (preg_match('~^storage/(logs|framework/views)/~',$path) || !$file->isFile() || count($found)>5000) continue;
                $found["file $path"] = $file->getSize()<1<<20 ? substr((string)@md5_file((string)$file),0,12) : $file->getSize();
            }
        }
        $stores = [$config->get('cache.stores.'.$config->get('cache.default').'.driver'),$config->get('queue.connections.'.$config->get('queue.default').'.driver'),$config->get('session.driver')];
        if (in_array('redis',$stores,true)) {
            try {
                foreach (array_slice($app['redis']->connection()->client()->keys('*'),0,2000) as $key) $found["Redis key $key"] = true;
            } catch (\Throwable) {
                // Nobody answers there.
            }
        }
        return $found;
    }

    private static function restore(array $from, array $names): void
    {
        foreach ($names as $name) {
            $known = isset($from[$name]['value']);
            $value = $known ? unserialize(base64_decode($from[$name]['value']),['allowed_classes'=>false]) : null;
            [$kind,$rest] = explode(' ',$name,2)+[1=>''];
            match (true) {
                $kind==='ini'=>$known ? @ini_set($rest,(string)$value) : ini_restore($rest),
                $kind==='environment'=>putenv($known ? "$rest=$value" : $rest),
                $kind==='$_ENV'=>self::entry($_ENV,$rest,$known,$value),
                $kind==='$_SERVER'=>self::entry($_SERVER,$rest,$known,$value),
                $kind==='global'=>self::variable(substr($rest,1),$known,$value),
                $kind==='static'=>self::property($rest,$known,$value),
                $name==='time zone'=>date_default_timezone_set($value),
                $name==='locale'=>self::locale($value),
                $name==='mb_internal_encoding'=>mb_internal_encoding($value),
                $name==='mb_substitute_character'=>mb_substitute_character($value),
                $name==='umask'=>umask($value),
                $name==='working directory'=>chdir($value),
                $name==='libxml_use_internal_errors'=>libxml_use_internal_errors($value),
                default=>null,
            };
        }
    }

    private static function entry(array &$values, string $name, bool $known, mixed $value): void
    {
        if ($known) $values[$name] = $value;
        else unset($values[$name]);
    }

    private static function variable(string $name, bool $known, mixed $value): void
    {
        if ($known) $GLOBALS[$name] = $value;
        else unset($GLOBALS[$name]);
    }

    // One that the other process had not changed, or did not have, goes back to what its class declares.
    private static function property(string $name, bool $known, mixed $value): void
    {
        [$class,$property] = explode('::$',$name);
        if (!class_exists($class,false) && !trait_exists($class,false)) return;
        $property = new \ReflectionProperty($class,$property);
        if ($known || $property->hasDefaultValue()) $property->setValue(null,$known ? $value : $property->getDefaultValue());
    }

    // "LC_CTYPE=C;LC_NUMERIC=es_ES;..." when they differ.
    private static function locale(string $value): void
    {
        if (!str_contains($value,'=')) {
            setlocale(LC_ALL,$value);
            return;
        }
        foreach (explode(';',$value) as $part) {
            [$name,$locale] = explode('=',$part)+[1=>'C'];
            if (defined($name)) setlocale(constant($name),$locale);
        }
    }

    private static function plain(mixed $value): bool
    {
        if (is_array($value)) return array_all($value,static fn(mixed $item): bool => self::plain($item));
        return $value===null || is_scalar($value);
    }

    // The same text for the same value in two processes: no number of an object, no address.
    private static function describe(mixed $value): string
    {
        $text = self::text($value,0);
        return strlen($text)<=400 ? $text : substr($text,0,300).'… '.substr(hash('xxh128',$text),0,12);
    }

    private static function text(mixed $value, int $depth): string
    {
        if (is_string($value)) return var_export(str_replace(Suite::temporaryDirectory(),'TEMP',$value),true);
        if ($value===null || is_scalar($value)) return var_export($value,true);
        if ($value instanceof \Closure) {
            $function = new \ReflectionFunction($value);
            return 'closure of '.basename((string)$function->getFileName()).':'.$function->getStartLine();
        }
        if ($value instanceof \UnitEnum) return $value::class.'::'.$value->name;
        if ($value instanceof \DateTimeInterface) return $value::class.' '.$value->format('c');
        if (!is_array($value) && !is_object($value)) return get_debug_type($value);
        $items = $value;
        if (is_object($value)) {
            // Services hold half the application, which each case makes anew.
            if ($depth>1 || $value instanceof \Illuminate\Contracts\Container\Container || $value instanceof \Illuminate\Contracts\Events\Dispatcher ||
                $value instanceof \Illuminate\Database\ConnectionResolverInterface) return $value::class;
            $items = (array)$value;
        }
        if ($depth>5) return count($items).' items';
        $parts = [];
        foreach ($items as $key=>$item) $parts[] = str_replace("\0",'',(string)$key).': '.self::text($item,$depth+1);
        return (is_object($value) ? $value::class : '').'['.implode(', ',$parts).']';
    }
}
