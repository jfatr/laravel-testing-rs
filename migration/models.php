<?php
declare(strict_types=1);

// Writes the application's Eloquent models as models of laravel-rust: columns, casts, enums,
// relations, scopes and factories. Each model comes from three places: the booted application
// (table, key, casts, hidden columns and the relations themselves), the migrated database (the
// type of each column) and the PHP of its scopes and factory.
//
//   cargo laravel-test models APP_ROOT OUTPUT_DIR [--boot FILE]
//   cargo laravel-test models --safe OUTPUT_DIR NAME...
//
// It reads the databases that the application's environment names, already migrated. What has no
// Rust form is never left out in silence: it goes to OUTPUT_DIR/report.json with its reason, and
// a model that fails goes there with its error, without taking the others with it. --boot names a
// PHP file that runs once the application has booted, such as one that starts a tenant.

use Illuminate\Database\Eloquent\Casts\{AsArrayObject, AsCollection, AsEnumArrayObject, AsEnumCollection};
use Illuminate\Database\Eloquent\{Model, SoftDeletes, SoftDeletingScope};
use Illuminate\Database\Eloquent\Relations as R;
use Illuminate\Support\Str;
use PhpParser\{ConstExprEvaluator, Node, NodeFinder, NodeTraverser, ParserFactory};
use PhpParser\Node\{Expr as E, Scalar as S, Stmt as T};
use PhpParser\NodeVisitor\NameResolver;

$given = array_slice($argv, 1); $boot = null; $folder = getcwd();
require __DIR__.'/models/trust.php';
// models --safe OUT NAME...: which of those names a test may count on.
if (($given[0] ?? '')==='--safe') {
    $names = array_slice($given, 2);
    if ($names===['-']) $names = array_values(array_filter(array_map(trim(...), explode("\n", (string)stream_get_contents(STDIN)))));
    $file = is_dir($given[1] ?? '') ? $given[1].'/report.json' : (string)($given[1] ?? '');
    $report = is_file($file) ? json_decode((string)file_get_contents($file), true) : null;
    if (!$names || !isset($report['models'])) {
        fwrite(STDERR, $names && $report!==null ? ($report['error'] ?? 'an old report.json: write the models again')."\n" : "usage: cargo laravel-test models --safe OUTPUT_DIR NAME...\n");
        exit(2);
    }
    $trusted = new Trusted($report); $answers = [];
    foreach ($names as $name) $answers[$name] = $trusted->ask($name);
    echo json_encode($answers, JSON_PRETTY_PRINT|JSON_UNESCAPED_UNICODE|JSON_UNESCAPED_SLASHES), "\n";
    exit(array_filter($answers, static fn($one)=>!$one['safe']) ? 1 : 0);
}
if (($at=array_search('--boot', $given, true))!==false) { $boot = $given[$at+1] ?? ''; array_splice($given, $at, 2); }
[$root, $output] = $given + [null, null];
if (!$root || !$output || count($given)>2 || $boot==='') {
    fwrite(STDERR, "usage: cargo laravel-test models APP_ROOT OUTPUT_DIR [--boot FILE]\n");
    exit(2);
}
if ($boot!==null && !($boot=realpath($boot))) {
    fwrite(STDERR, "No file for --boot\n");
    exit(2);
}
if (!is_file("$root/bootstrap/app.php")) {
    fwrite(STDERR, "No Laravel application at $root\n");
    exit(2);
}
$root = realpath($root);
if (!is_dir($output)) mkdir($output, 0o777, true);
$output = realpath($output);
chdir($root);
// The report says how it ended, whatever ends it: an application that does not boot, or a class that PHP cannot load.
$ended = 'PHP stopped before it finished';
register_shutdown_function(static function () use (&$ended, $output): void {
    if ($ended===null) return;
    $last = error_get_last();
    if ($last && in_array($last['type'], [E_ERROR,E_PARSE,E_CORE_ERROR,E_COMPILE_ERROR], true)) {
        $ended = "{$last['message']} at {$last['file']}:{$last['line']}";
        // A class that PHP cannot even load ends the process: another one goes on without it.
        $class = isset($GLOBALS['writer']) ? $GLOBALS['writer']->classOf($last['file']) : null;
        if ($class!==null && !isset($GLOBALS['failed'][$class])) {
            putenv('LARAVEL_TEST_MODELS_FAILED='.json_encode([$class=>strtok($last['message'], "\n").' at '.basename($last['file']).":{$last['line']}"]+$GLOBALS['failed'], JSON_INVALID_UTF8_SUBSTITUTE));
            chdir($GLOBALS['folder']);
            passthru(implode(' ', array_map(escapeshellarg(...), [PHP_BINARY,'-d','memory_limit='.ini_get('memory_limit'),...$GLOBALS['argv']])), $code);
            exit($code);
        }
    }
    file_put_contents($output.'/report.json', json_encode(['error'=>$ended,'translated'=>(object)[],'accessors'=>[],'left'=>[]], JSON_PRETTY_PRINT|JSON_UNESCAPED_UNICODE|JSON_UNESCAPED_SLASHES|JSON_INVALID_UTF8_SUBSTITUTE));
    fwrite(STDERR, "$ended\n");
    exit(1);
});
require $root.'/vendor/autoload.php';
if (!class_exists(PhpParser\ParserFactory::class)) {
    if (!is_file($parser=(string)getenv('LARAVEL_TEST_PARSER_AUTOLOAD'))) { fwrite(STDERR, "Install nikic/php-parser ^5 in the application or set LARAVEL_TEST_PARSER_AUTOLOAD\n"); exit(2); }
    require $parser;
}
try {
    $app = require $root.'/bootstrap/app.php';
    $limit = (string) ini_get('memory_limit');
    $app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
    // An application may start without one, and then a fault of ours takes the memory of the machine and not a message.
    ini_set('memory_limit', $limit);
// The application's own handler may say what failed and end as if nothing had.
set_exception_handler(static function (Throwable $error): never { fwrite(STDERR, $error."\n"); exit(1); });
    $central = Illuminate\Support\Facades\DB::getDefaultConnection();
    require __DIR__.'/tenant-tables.php';
    if ($boot!==null) TenantTables::before();
    if ($boot!==null) (static function () use ($boot, $app): void { require $boot; })();
} catch (Throwable $e) {
    $ended = 'the application does not boot: '.$e::class.': '.$e->getMessage()." at {$e->getFile()}:{$e->getLine()}";
    exit(1);
}

final class NoRust extends RuntimeException {}

// A model that could not be read or written: everything starts again without it.
final class Failed extends RuntimeException
{
    public function __construct(public readonly string $class, Throwable $why) { parent::__construct($why->getMessage(), 0, $why); }
}

function quote(string $text): string
{
    $text = addcslashes($text, "\"\\\n\r\t");
    // Rust compiles no text with the marks that change the direction of a line.
    return '"'.(preg_replace_callback('/[\x{202A}-\x{202E}\x{2066}-\x{2069}]/u', static fn(array $mark)=>sprintf('\u{%x}', mb_ord($mark[0], 'UTF-8')), $text) ?? $text).'"';
}

require __DIR__.'/models/tables.php';
require __DIR__.'/models/found.php';
require __DIR__.'/models/deeds.php';
require __DIR__.'/models/events.php';
require __DIR__.'/models/around.php';
require __DIR__.'/models/listeners.php';
require __DIR__.'/models/methods.php';
require __DIR__.'/models/queries.php';
require __DIR__.'/models/reads.php';


final class ModelWriter
{
    use Around, Deeds, Events, Found, Listeners, Methods, Queries, Reads, Tables, Trust;

    private const array KEYWORDS = ['as','async','await','box','break','const','continue','do','dyn','else','enum','extern','false','final','fn','for','gen','if',
        'impl','in','let','loop','macro','match','mod','move','mut','override','priv','pub','ref','return','static','struct','trait','true','try','type',
        'typeof','unsafe','unsized','use','virtual','where','while','yield','abstract','become'];
    // Names #[model] gives to its own functions: a column keeps its name with #[column].
    private array $generated;
    private const array TYPES = ['int2'=>'i16','int4'=>'i32','int8'=>'i64','uuid'=>'Uuid','varchar'=>'String','text'=>'String','bpchar'=>'String',
        'bool'=>'bool','numeric'=>'Decimal','float4'=>'f32','float8'=>'f64','timestamp'=>'Timestamp','timestamptz'=>'Timestamp','date'=>'Date','time'=>'Time',
        'json'=>'Json<Value>','jsonb'=>'Json<Value>','bytea'=>'Vec<u8>','inet'=>'IpAddr'];

    public array $models = [];      // class => description
    public array $enums = [];       // class => Rust name
    public array $report = [];
    public array $done = [];
    private ConstExprEvaluator $constants;
    private const string MARK = '// Generated by `cargo laravel-test models`.';
    public array $written = [];
    private array $kept = [];       // the files that somebody wrote by hand, which stay
    private array $files = [];
    private string $self = '';       // the class that `self` names
    private int $depth = 0;
    private array $known = [];       // variables whose value is known now
    private bool $async = false;     // whether the Rust being written may wait for the database
    private bool $eager = false;     // whether it runs once, before the rows, as the arguments of a state do
    private ?array $siblings = null; // the columns that a definition has given so far, for the closures that read them
    private array $shared = [];
    private ?array $bound = null;    // the variables that a query may compare with
    private array $states = [];      // class => state => [Rust, needs, whether it waits], or why it has none
    // PHP functions that give the same for the same arguments.
    private const array PURE = ['array_fill_keys','array_values','array_keys','array_merge','array_column','str_repeat','strtoupper','strtolower','mb_strtoupper','mb_strtolower','ucfirst','sprintf','implode','explode','range','md5','sha1','hash','count','trim','str_pad','json_encode','max','min','round','abs','substr','array_flip','array_unique'];
    private string $vendor;
    private array $listed = [];     // every class that may be a model => its file
    private array $built = [];      // class => its relations, or why PHP cannot build one

    // $failed: the models that an earlier attempt could not write. $central: the default connection before --boot.
    public function __construct(private string $root, private array $failed = [], private string $central = '')
    {
        $this->vendor = realpath($root.'/vendor') ?: $root.'/vendor';
        foreach ($failed as $class=>$why) $this->skip($class, 'failed', $class, $why);
        $this->generated = array_fill_keys(explode(' ', 'query all find find_or_fail find_many first_where create destroy first_or_create update_or_create insert upsert update increment decrement delete fresh refresh is is_not load load_where load_missing load_count load_exists load_sum load_max load_min load_avg without_relations replicate delete_quietly fill quietly factory'), true);
        $this->constants = new ConstExprEvaluator(function (E $x) {
            $class = static fn(Node\Name $name, string $self)=>in_array(strtolower((string)$name), ['self','static'], true) ? ($self ?: throw new NoRust('not a constant')) : (string)$name;
            if ($x instanceof E\ClassConstFetch && $x->class instanceof Node\Name && $x->name instanceof Node\Identifier) {
                $on = $class($x->class, $this->self);
                return (string)$x->name==='class' ? $on : (new ReflectionClassConstant($on, (string)$x->name))->getValue();
            }
            if ($x instanceof E\PropertyFetch && $x->var instanceof E\ClassConstFetch && $x->name instanceof Node\Identifier && in_array((string)$x->name, ['value','name'], true)) {
                return $this->constants->evaluateDirectly($x->var)->{(string)$x->name};
            }
            if ($x instanceof E\Variable && is_string($x->name) && array_key_exists($x->name, $this->known)) return $this->known[$x->name];
            $args = function (array $args): array {
                $values = [];
                foreach ($args as $arg) {
                    if (!$arg instanceof Node\Arg || $arg->unpack) throw new NoRust('not a constant');
                    $value = $this->constants->evaluateDirectly($arg->value);
                    if ($arg->name) $values[(string)$arg->name] = $value; else $values[] = $value;
                }
                return $values;
            };
            // What an enum lists or says of a case, and the morph name of a model, never change.
            if ($x instanceof E\StaticCall && $x->class instanceof Node\Name && $x->name instanceof Node\Identifier && (enum_exists((string)$x->class) || preg_match('/^App\\\\(Data|Constants|Consts)\\\\/', (string)$x->class))) return [(string)$x->class, (string)$x->name](...$args($x->args));
            if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && !($x->var instanceof E\Variable && $x->var->name==='this') && ($on=$this->quiet($x->var)) instanceof BackedEnum) return $on->{(string)$x->name}(...$args($x->args));
            if (($x instanceof E\PropertyFetch || $x instanceof E\NullsafePropertyFetch) && $x->name instanceof Node\Identifier && in_array((string)$x->name, ['value','name'], true)) {
                $on = $this->constants->evaluateDirectly($x->var);
                if ($on instanceof BackedEnum) return $on->{(string)$x->name};
                if ($on===null && $x instanceof E\NullsafePropertyFetch) return null;
            }
            // A data object of constants is the JSON that its cast stores.
            if ($x instanceof E\New_ && $x->class instanceof Node\Name && is_subclass_of((string)$x->class, JsonSerializable::class) && str_starts_with((string)$x->class, 'App\\')) return json_decode(json_encode(new ((string)$x->class)(...$args($x->args)), JSON_THROW_ON_ERROR|JSON_PRESERVE_ZERO_FRACTION));
            if ($x instanceof E\Match_) {
                $on = $this->constants->evaluateDirectly($x->cond);
                foreach ($x->arms as $arm) foreach ($arm->conds ?? [null] as $cond) if (!$cond || $this->constants->evaluateDirectly($cond)===$on) return $this->constants->evaluateDirectly($arm->body);
            }
            if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array($pure=class_basename((string)$x->name), self::PURE, true) && $x->args) return $pure(...$args($x->args));
            if ($x instanceof E\MethodCall && $x->var instanceof E\New_ && $x->var->class instanceof Node\Name && !$x->var->args && (string)$x->name==='getMorphClass') return (new ((string)$x->var->class))->getMorphClass();
            throw new NoRust('not a constant');
        });
    }

    private function quiet(E $x): mixed
    {
        try { return $this->constants->evaluateDirectly($x); } catch (Throwable) { return null; }
    }

    // A name may be a number: an alias of the morph map.
    public function skip(string $class, string $kind, string|int $name, string $why): void
    {
        $name = (string)$name;
        $line = ['model'=>$class,'kind'=>$kind,'name'=>$name,'why'=>$why];
        $this->report[json_encode($line, JSON_INVALID_UTF8_SUBSTITUTE)] ??= $line;
    }

    // Why something has no Rust. Anything but a NoRust is a fault of the generator, which costs that one thing alone.
    private static function why(Throwable $e): string
    {
        return $e instanceof NoRust ? $e->getMessage() : 'the generator fails: '.strtok($e->getMessage(), "\n").' at '.basename($e->getFile()).":{$e->getLine()}";
    }

    private function done(string $kind): void
    {
        $this->done[$kind] = ($this->done[$kind] ?? 0) + 1;
    }

    private static function ident(string $name): string
    {
        return in_array($name, self::KEYWORDS, true) ? "r#$name" : $name;
    }

    // --- Reading ------------------------------------------------------------

    // Each model in turn: one that fails is left out, and the others start again without it.
    private function each(Closure $work, ?array $classes = null): void
    {
        foreach ($classes ?? array_keys($this->models) as $class) {
            try { $work($class); } catch (Failed $e) { throw $e; } catch (Throwable $e) { throw new Failed($class, $e); }
        }
    }

    public function read(): void
    {
        $this->index();
        $this->listed = $names = array_diff_key($this->models(), $this->failed);
        $this->each(fn($class)=>$this->take($class, $names[$class]), array_keys($names));
        // The models of packages that relations refer to, and theirs.
        for ($known=[];$new=array_diff(array_keys($this->models), $known);) {
            $known = array_keys($this->models);
            foreach ($new as $class) foreach ($this->built($class) as $relation) {
                if (!$relation instanceof R\Relation) continue;
                foreach ([$relation->getRelated()::class,$relation instanceof R\BelongsToMany ? $relation->getPivotClass() : null] as $other)
                    if ($other!==null && !isset($this->models[$other]) && !isset($names[$other]) && !isset($this->failed[$other]) && !str_starts_with($other, 'Illuminate\\') && !(new ReflectionClass($other))->isAbstract()) { $names[$other] = null; $this->each(fn($class)=>$this->take($class, $this->classes[$class][0] ?? null), [$other]); }
            }
        }
        if ($folders = json_decode((string)getenv('LARAVEL_TEST_BROWSER_TESTS'))) $this->reached($folders);
        foreach ($this->catalogs as $name=>$catalog) if ($catalog['driver']==='sqlite') $this->skip("connection $name", 'difference', 'dates', 'laravel-rust writes a date in SQLite as 2026-03-31T10:20:30+00:00 and Eloquent as 2026-03-31 10:20:30: both read either, but a query that compares them as text tells them apart');
        $this->uuids();
        // Once a row may be somewhere else, a model that names the default connection has to say so too: PHP keeps it there.
        $several = $this->tenants!==[] || $this->central!==DB::getDefaultConnection() || array_any($this->models, static fn($m)=>$m['named']!==null && $m['named']!==DB::getDefaultConnection());
        foreach ($this->models as &$model) $model['on'] = $model['named']!==null && ($several || $model['named']!==DB::getDefaultConnection()) ? $model['named'] : null;
        unset($model);
        $this->strays();
        $this->makers();
        $this->each($this->fields(...));
        $this->each($this->hashed(...));
        // The first pass finds the columns that relations use as keys, which decide other relations' types.
        [$report, $done, $facts] = [$this->report, $this->done, $this->facts];
        $this->each($this->relations(...));
        [$this->report, $this->done, $this->facts] = [$report, $done, $facts];
        foreach ($this->models as $class=>&$model) {
            $model['relations'] = [];
            foreach ($model['fields'] as $name=>$field) if (isset($field['key'])) $this->skip($class, 'difference', $name, 'the database lets it be null, but relations use it as their key: a row without it fails to load');
        }
        unset($model);
        $this->each($this->relations(...));
        $this->computed();
        $this->each(function (string $class): void { if ($this->models[$class]['file']) $this->code($class); });
        $this->each($this->factory(...));
        $this->each($this->hooks(...));
        $this->each($this->around(...));
    }

    // Only the models that the browser tests can reach: those they name, what the factories, the observers and the
    // events of these name, and the relations that any of them says.
    private function reached(array $folders): void
    {
        $said = '';
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($this->root.'/tests', FilesystemIterator::SKIP_DOTS)) as $file) {
            $path = substr((string)$file, strlen($this->root)+1);
            if ($file->getExtension()==='php' && (!str_ends_with($path, 'Test.php') || array_any($folders, static fn($folder)=>str_starts_with($path, rtrim($folder, '/'))))) $said .= file_get_contents((string)$file);
        }
        // `use App\Models\{Project, Task};` names each of them.
        $said .= implode("\n", array_merge(...array_map(static fn(array $use)=>array_map(static fn($name)=>'\\'.ltrim($use[1], '\\').trim((string)preg_replace('/\s+as\s.*/s', '', $name)).';', explode(',', $use[2])),
            preg_match_all('/\buse\s+([\w\\\\]+\\\\)\{([^}]+)\}/', $said, $uses, PREG_SET_ORDER) ? $uses : [])));
        $related = static function (string $said): array {
            preg_match_all('/->(\w+)|[\'".]([a-z]\w*)(?=[\'".:])|(?:for|has)([A-Z]\w*)\(/', $said, $found);
            return array_flip(array_map(lcfirst(...), array_filter([...$found[1],...$found[2],...$found[3]])));
        };
        $listeners = app('events')->getRawListeners();
        $words = $related($said); $reached = [];
        $pending = array_values(array_filter(array_keys($this->models), static fn($class)=>preg_match('/(?<![\w\\\\])\\\\?'.preg_quote($class, '/').'(?![\w\\\\])/', $said)===1));
        while (($class = array_pop($pending))!==null) {
            if (isset($reached[$class]) || !isset($this->models[$class])) continue;
            $reached[$class] = true;
            $files = array_map(static fn($trait)=>(new ReflectionClass($trait))->getFileName(), class_uses_recursive($class));
            $files[] = $this->models[$class]['file']; $around = [];
            try { if (method_exists($class, 'factory')) $around[] = (new ReflectionClass($class::factory()))->getFileName(); } catch (Throwable) {}
            foreach ($listeners as $event=>$all) if (str_ends_with($event, ": $class")) foreach ($all as $one)
                if (is_string($one) && class_exists($on=explode('@', $one)[0])) $around[] = (new ReflectionClass($on))->getFileName();
            $files = array_filter([...$files,...$around], fn($file)=>is_string($file) && $this->own($file));
            foreach (array_unique($files) as $file)
                foreach ((new NodeFinder)->find($this->tree($file), static fn(Node $node)=>$node instanceof E\StaticCall || $node instanceof E\New_) as $node)
                    if ($node->class instanceof Node\Name) $pending[] = (string)$node->class;
            $own = $words+$related(implode("\n", array_map(file_get_contents(...), array_intersect($files, $around))));
            foreach ($this->built($class) as $name=>$relation) {
                if (!$relation instanceof R\Relation || !isset($own[$name])) continue;
                $pending[] = $relation->getRelated()::class;
                if ($relation instanceof R\BelongsToMany) $pending[] = $relation->getPivotClass();
            }
        }
        foreach (array_diff_key($this->models, $reached) as $class=>$_) $this->skip($class, 'model', $class, 'the browser tests do not reach it');
        $this->models = array_intersect_key($this->models, $reached);
    }

    // A model whose table is there and that a row can be told by.
    private function take(string $class, ?string $file): void
    {
        $model = new $class;
        $table = $model->getTable();
        $named = $model->getConnectionName();
        try {
            $place = $this->located($model->getConnection(), $table);
        } catch (NoRust $e) {
            $this->skip($class, 'model', $class, $e->getMessage());
            return;
        } catch (InvalidArgumentException|PDOException $e) {
            $this->skip($class, 'model', $class, 'its connection '.($named ?? DB::getDefaultConnection()).': '.strtok($e->getMessage(), "\n"));
            return;
        }
        if ($place===null) { $this->skip($class, 'model', $class, "no table $table"); return; }
        // With a tenant started, everything of its database goes by the default connection.
        if (TenantTables::shared($named)) {
            if (!$place['tenant']) $place['place'] = TenantTables::name($named, $place['place']);
            $place['tenant'] = !str_contains($place['place'], '.');
            $named = null;
        }
        $key = $model->getKeyName();
        $whole = null;
        $types = array_filter(array_map(static fn($column)=>self::TYPES[$column->udt_name] ?? '', $place['columns']), static fn($type)=>in_array($type, ['Uuid','String','i64','i32','i16'], true));
        if (!is_string($key) || !isset($types[$key])) {
            // laravel-rust tells a row by one column. Without one, the columns that do are kept apart.
            $whole = array_values(array_filter(is_array($key) && $key ? $key : $place['keys'][0] ?? [], static fn($one)=>isset($place['columns'][$one])));
            $key = array_values(array_intersect($whole ?: array_keys(array_filter($place['columns'], static fn($column)=>!$column->nullable)), array_keys($types)))[0] ?? null;
            if ($key===null) { $this->skip($class, 'model', $class, 'no column that laravel-rust can take as its key'); return; }
            $this->skip($class, 'difference', 'key', $whole ? 'no single key column: '.implode(' and ', $whole).' tell a row, so one that is there changes and goes by this_row()' : 'no column tells one of its rows from another: rows are created and asked for, never changed or deleted one by one');
            // MySQL gives no row back from an insert: laravel-rust asks for it by the key.
            if ($this->catalog($model->getConnection())['driver']==='mysql') $this->skip($class, 'difference', 'create', "on MySQL, the row that create() returns may be another one of the same $key");
        }
        $this->models[$class] = ['class'=>$class,'name'=>$this->name($class),'file'=>$file,'model'=>$model,'table'=>$table,'place'=>$place['place'],'named'=>$named,'tenant'=>$place['tenant'],'schema'=>$place['schema'],'key'=>$key,'whole'=>$whole,'columns'=>$place['columns'],'unique'=>$place['unique'],
            'soft'=>in_array(SoftDeletes::class, class_uses_recursive($class), true) ? $model->getDeletedAtColumn() : null,'fields'=>[],'relations'=>[],'items'=>[]];
    }

    // The name of a model in Rust: its own, unless another model or Rust has it.
    private function name(string $class): string
    {
        $taken = array_column($this->models, 'name');
        $base = $name = class_basename($class);
        if (in_array($name, ['Json','Value','Date','Time','Uuid','Decimal','Condition','Timestamp','Faker','Encrypted','Builder','BelongsTo','BelongsToMany','Changes','Draft','HasMany','HasOne','Hooks','IntoCreate','PasswordHash','IpAddr','Dates','Morphable','Morphed'], true)) $name .= 'Model';
        if (in_array($name, $taken, true) || "App\\Models\\$base"!==$class && isset($this->listed["App\\Models\\$base"])) $name = Str::studly(str_replace('\\', '', str_starts_with($class, 'App\\Models\\') ? substr($class, strlen('App\\Models\\')) : (string)preg_replace('/^App\\\\|\\\\Models(?=\\\\)|\\\\Entities(?=\\\\)/', '', $class)));
        for ($own=$name, $at=2;in_array($name, $taken, true);$at++) $name = $own.$at;
        return $name;
    }

    // The relations of a model: what PHP builds for each method that says it returns one.
    private function built(string $class): array
    {
        if (isset($this->built[$class])) return $this->built[$class];
        $found = [];
        foreach ((new ReflectionClass($class))->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
            $type = $method->getReturnType();
            if ($method->isStatic() || $method->getNumberOfRequiredParameters()) continue;
            if (!($type instanceof ReflectionNamedType && is_a($type->getName(), R\Relation::class, true)) && !$this->relates($class, $method)) continue;
            if ($method->getNumberOfParameters()) { $found[$method->name] = null; continue; }
            try {
                $found[$method->name] = R\Relation::noConstraints(static fn()=>(new $class)->{$method->name}());
            } catch (Throwable $e) {
                $found[$method->name] = 'PHP cannot build it without a row: '.strtok($e->getMessage(), "\n");
            }
        }
        return $this->built[$class] = $found;
    }

    private function fields(string $class): void
    {
        $m = &$this->models[$class];
        $casts = $m['model']->getCasts();
        $hidden = array_fill_keys($m['model']->getHidden(), true);
        foreach ($m['columns'] as $name=>$column) {
            $type = self::TYPES[$column->udt_name] ?? null;
            if ($type===null) { $this->skip($class, 'column', $name, "type {$column->udt_name}"); continue; }
            $cast = $casts[$name] ?? null;
            $enum = null; $text = false;
            if (is_string($cast)) {
                $plain = strtolower(explode(':', $cast)[0]);
                // Eloquent writes the day of a date cast with a time, and SQLite keeps what it is given.
                if ($type==='Date' && $m['model']->getConnection()->getDriverName()==='sqlite' && in_array($plain, ['date','immutable_date'], true)) $type = 'Timestamp';
                // SQLite and MySQL keep a JSON as text and a boolean as a number: the cast says what it is.
                if ($column->text && $type==='String' && in_array($plain, ['array','json','object','collection'], true)) $type = 'Json<Value>';
                if ($column->text && in_array($type, ['i16','i32','i64'], true) && in_array($plain, ['bool','boolean'], true)) $type = 'bool';
                if (enum_exists($cast)) {
                    if (is_subclass_of($cast, BackedEnum::class) && (string)(new ReflectionEnum($cast))->getBackingType()==='string' && $type==='String') $type = $this->enum($enum = $cast);
                    else $this->skip($class, 'cast', $name, "$cast on a $type column: it keeps the column's type");
                } elseif ($plain==='encrypted' && $cast==='encrypted' && $type==='String') $type = 'Encrypted<String>';
                elseif (in_array($cast, ['encrypted:array','encrypted:json','encrypted:object','encrypted:collection'], true) && $type==='String') $type = 'Encrypted<Value>';
                elseif ($plain==='hashed') $type = 'PasswordHash';
                elseif (in_array($plain, ['datetime','immutable_datetime','date','immutable_date','timestamp','custom_datetime'], true)) {
                    if (!in_array($type, ['Timestamp','Date'], true)) $this->skip($class, 'cast', $name, "$cast on a $type column: it keeps the column's type");
                } elseif ($type==='Json<Value>' && in_array(explode(':', $cast)[0], [AsArrayObject::class,AsCollection::class,AsEnumCollection::class,AsEnumArrayObject::class], true)) $this->done('casts');
                elseif (class_exists(explode(':', $cast)[0])) $this->skip($class, 'cast', $name, 'the class '.explode(':', $cast)[0].": it keeps the column's type, $type");
                elseif (str_starts_with($plain, 'encrypted')) $this->skip($class, 'cast', $name, "$cast: it keeps the column's text");
                elseif (in_array($plain, ['array','json','object','collection'], true) && $type==='String' && ($text = true)) $this->skip($class, 'cast', $name, "$cast on a text column: it keeps the text");
                elseif (in_array($plain, ['bool','boolean'], true) && $type!=='bool') $this->skip($class, 'cast', $name, "$cast on a $type column: it keeps the column's type");
            }
            $field = isset($this->generated[$name]) ? $name.'_' : $name;
            if (!preg_match('/^[a-z_]\w*$/i', $field)) $field = 'n'.preg_replace('/\W+/', '_', $field);
            $m['fields'][$name] = ['column'=>$name,'text'=>$text,'zone'=>$column->udt_name==='timestamptz' || config('app.timezone')==='UTC','fine'=>(bool)preg_match('/[uv]/', $m['model']->getDateFormat()),'field'=>$field,'type'=>$type,'nullable'=>(bool)$column->nullable && $name!==$m['key'],'default'=>(bool)$column->has_default || $column->generated,
                'hidden'=>isset($hidden[$name]) || $type==='PasswordHash' || str_starts_with($type, 'Encrypted'),'enum'=>$enum];
            $this->done('columns');
            if ($enum) $this->done('enum columns');
        }
    }

    // The class that has a static property, where `self` is $self.
    private static function holder(E\StaticPropertyFetch $on, ?string $self): ?string
    {
        if (!$on->class instanceof Node\Name || !$on->name instanceof Node\VarLikeIdentifier) return null;
        $class = in_array((string)$on->class, ['static','self'], true) ? $self : (string)$on->class;
        return $class!==null && property_exists($class, (string)$on->name) ? $class : null;
    }

    // What a static property has before anything sets it, in a list. Null when that is no plain value, or when the file
    // has something else than $set that sets it.
    private function first(E\StaticPropertyFetch $on, ?string $self, ?E\AssignOp\Coalesce $set = null): ?array
    {
        if (!$class=self::holder($on, $self)) return null;
        $property = new ReflectionProperty($class, (string)$on->name);
        $printer = new PhpParser\PrettyPrinter\Standard;
        $sets = static fn(Node $node)=>($node instanceof E\Assign || $node instanceof E\AssignRef || $node instanceof E\AssignOp || $node instanceof E\PostInc || $node instanceof E\PreInc || $node instanceof E\PostDec || $node instanceof E\PreDec) &&
            $node->var instanceof E\StaticPropertyFetch && $node->var->name instanceof Node\VarLikeIdentifier && (string)$node->var->name===(string)$on->name;
        foreach ($set ? array_unique([(string)(new ReflectionClass($class))->getFileName(),(string)$property->getDeclaringClass()->getFileName()]) : [] as $file)
            foreach ((new NodeFinder)->find($this->tree($file), $sets) as $one) if ($printer->prettyPrintExpr($one)!==$printer->prettyPrintExpr($set)) return null;
        $first = $property->getDefaultValue();
        return is_scalar($first) || $first===null ? [$first] : null;
    }

    // What the factory hashes is a password hash, whatever its cast says.
    private function hashed(string $class): void
    {
        $m = &$this->models[$class];
        $body = $this->making($class)['definition']->stmts ?? [];
        $array = end($body) instanceof T\Return_ ? end($body)->expr : null;
        foreach ($array instanceof E\Array_ ? $array->items : [] as $item) {
            $value = $item?->value instanceof E\AssignOp\Coalesce && $item->value->var instanceof E\StaticPropertyFetch && $this->first($item->value->var, $this->makers[$class] ?? null, $item->value)===[null] ? $item->value->expr : $item?->value;
            $hash = $value instanceof E\StaticCall && $value->class instanceof Node\Name && class_basename((string)$value->class)==='Hash' && $value->name instanceof Node\Identifier && (string)$value->name==='make' || $value instanceof E\FuncCall && $value->name instanceof Node\Name && class_basename((string)$value->name)==='bcrypt';
            if ($hash && $item->key && is_string($name=$this->quietly($item->key)[0] ?? null) && ($m['fields'][$name]['type'] ?? '')==='String') $m['fields'][$name] = ['type'=>'PasswordHash','hidden'=>true]+$m['fields'][$name];
        }
    }

    private function enum(string $class): string
    {
        if (isset($this->enums[$class])) return $this->enums[$class];
        $name = class_basename($class);
        if (in_array($name, $this->enums, true) || in_array($name, array_column($this->models, 'name'), true)) $name = Str::studly(str_replace(['App\\Enums\\','\\'], '', $class));
        return $this->enums[$class] = $name;
    }

    // The afterMaking() of configure(), run in PHP on the row as the factory gives it: without the dates that mark it.
    private function completed(array $m): string
    {
        $puts = $sets = '';
        foreach ($m['fields'] as $column=>$field) {
            $own = "{$m['name']}::".self::ident($field['field']);
            $marks = $field['type']==='Timestamp' && in_array($column, [$m['model']->getCreatedAtColumn(),$m['model']->getUpdatedAtColumn(),$m['soft']], true);
            $mark = $field['nullable'] ? 'Some(crate::dates::MARK)' : 'crate::dates::MARK';
            $puts .= 'given.put('.quote((string)$column).", draft.get($own)".($marks ? ".filter(|value| **value != $mark)" : '').");\n";
            $sets .= "changed.set(draft, $own, ".quote((string)$column).")?;\n";
        }
        return "{\nlet mut given = crate::backend::Given::new(".quote($m['class']).");\n{$puts}let changed = crate::backend::making(given).await?;\n$sets}\n";
    }

    // The current time for a column, with the fraction of a second only if the model's format has it.
    private static function nowFor(array $field): string
    {
        if ($field['fine'] ?? false) return $field['zone'] ? 'laravel::now().timestamp()' : 'crate::dates::finely(&crate::dates::now())';
        return $field['zone'] ? 'crate::dates::now_as_instant()' : 'crate::dates::now_as_stored()';
    }

    private static function dateFor(array $field, string $at): string
    {
        if ($field['fine'] ?? false) return $field['zone'] ? "($at).timestamp()" : "crate::dates::finely($at)";
        return ($field['zone'] ? 'crate::dates::instant(' : 'crate::dates::stored(')."$at)";
    }

    private static function variant(string $case): string
    {
        $name = preg_match('/^[A-Z0-9_]+$/', $case) ? Str::studly(strtolower($case)) : Str::studly($case);
        return in_array($name, ['Self'], true) || !preg_match('/^[A-Z]/', $name) ? "V$name" : $name;
    }

    // --- Relations ----------------------------------------------------------

    private function relations(string $class): void
    {
        $m = &$this->models[$class];
        foreach ($this->built($class) as $name=>$relation) {
            if ($relation===null) { $this->skip($class, 'method', $name, 'it makes relations, and is none'); continue; }
            if (is_string($relation)) { $this->skip($class, 'relation', $name, $relation); continue; }
            try {
                $m['relations'][] = $this->relation($class, $name, $relation);
                $this->done('relations');
                $this->good($class, 'relation', $name, self::ident(end($m['relations'])['field']));
                if (self::defaulted($relation)) $this->skip($class, 'difference', $name, 'without the default that PHP gives when there is none');
            } catch (Throwable $e) {
                $this->skip($class, 'relation', $name, self::why($e));
            }
        }
    }

    // laravel-rust compares a relation's keys only when the one they refer to is never null. A unique
    // column identifies its row, so it is taken as never null; any other may well be null.
    private function present(string $class, string $column): bool
    {
        $field = &$this->models[$class]['fields'][$column];
        if (!$field['nullable']) return true;
        if (!isset($this->models[$class]['unique'][$column])) return false;
        [$field['nullable'], $field['key']] = [false, true];
        return true;
    }

    // A relation by a column that may be null: its query, which finds nothing for a null.
    private function compared(array $m, array $related, string $name, string $field, R\Relation $relation, string $own, string $other, ?string $soft, array $filters): array
    {
        [$local, $column, $to] = [$m['fields'][$own], $related['fields'][$other], $related['name']];
        $compared = "$to::".self::ident($column['field']);
        $query = $relation->getQuery()->getQuery();
        if ($query->limit || $query->groups || $query->havings) throw new NoRust('a limit or a group');
        if ($local['type']!==$column['type']) {
            // The same key in two types: a number that the other column has no room for is no key of it.
            [$from, $to_] = [$local['type'],$column['type']];
            $as = match (true) { $to_==='String'=>'Some(one.to_string())', $to_==='i64'=>$from==='String' ? 'one.parse::<i64>().ok()' : 'Some(i64::from(one))', $from==='String'=>"one.parse::<$to_>().ok()", default=>"$to_::try_from(one).ok()" };
            $own_ = 'self.'.self::ident($local['field']).($from==='String' ? '.clone()' : '');
            $where = ["$compared.is_in(".($local['nullable'] ? $own_ : "Some($own_)").".and_then(|one| $as))"];
        } else $where = [$compared.($local['nullable'] && !$column['nullable'] ? '.is_in(' : '.eq(').'self.'.self::ident($local['field']).($local['type']==='String' || $local['enum'] ? '.clone()' : '').')'];
        if ($local['nullable'] && $column['nullable']) $where[] = "$compared.is_not_null()";
        if ($soft) $where[] = "$to::".self::ident($related['fields'][$soft]['field']).'.is_null()';
        foreach ($query->wheres as $found) $where[] = $this->whereOf($related, $found);
        $order = $this->orders($related, $query->orders ?? []);
        $rust = '    pub fn '.self::ident($field)."(&self) -> Builder<$to> {\n        ".$this->asks($m, $related).".filter(".implode(' & ', [...$where,...$filters]).")$order\n    }\n";
        return ['name'=>$name,'field'=>$field,'method'=>$rust,'model'=>$related['class'],'foreign'=>null];
    }

    // The models that name no connection and whose rows may be on another one than the default: those that a row there relates to, and theirs.
    private array $strays = [];

    private function strays(): void
    {
        for ($from=array_keys(array_filter($this->models, static fn($m)=>$m['on']!==null && $m['on']!==DB::getDefaultConnection()));$from;$from=$next) {
            $next = [];
            foreach ($from as $class) foreach ($this->built($class) as $relation) {
                if (!$relation instanceof R\Relation) continue;
                $to = $relation instanceof R\MorphTo ? array_values(R\Relation::morphMap()) : [$relation->getRelated()::class,$relation instanceof R\BelongsToMany ? $relation->getPivotClass() : null];
                foreach ($to as $one) if (isset($this->models[$one]) && $this->models[$one]['on']===null && !isset($this->strays[$one])) { $this->strays[$one] = true; $next[] = $one; }
            }
        }
    }

    // The connection of a row, as an Option<&str> of Rust, or null for the default one. `draft` is a row that is not there yet, which does not tell its own.
    private function where_is(array $m, string $row): ?string
    {
        if ($row==='draft' && $m['on']===null && !isset($this->strays[$m['class']])) return null;
        if ($row==='draft') return $m['on']!==null ? 'Some('.quote($m['on']).')' : throw new NoRust("it asks for a row beside a new {$m['name']}, whose connection only its parent knows");
        return "$row.__connection.name()".($m['on']!==null ? '.or(Some('.quote($m['on']).'))' : '');
    }

    // The query of the row itself, which stays where it came from even when its model names another connection.
    private static function here(): string
    {
        return 'crate::connections::beside(Self::query(), self.__connection.name())';
    }

    // A query of a related model, or of the table between, where PHP makes it: on the connection that the model names, or on that of the row.
    private function beside(array $m, array $related, string $row, string $query): string
    {
        if ($related['on']!==null) return str_ends_with($query, '::query()') ? $query : $query.'.connection('.quote($related['on']).')';
        $at = $this->where_is($m, $row);
        return $at===null ? $query : "crate::connections::beside($query, $at)";
    }

    private function asks(array $m, array $related): string
    {
        return $this->beside($m, $related, 'self', $related['name'].'::query()');
    }

    // Whether two models say the same connection.
    private static function together(array $m, array $other): bool
    {
        return ($m['on'] ?? DB::getDefaultConnection())===($other['on'] ?? DB::getDefaultConnection());
    }

    // A column without the name of its table. That of another table keeps it, and is no column of this one.
    private static function bare(array $m, string $column): string
    {
        return str_starts_with($column, $m['table'].'.') ? substr($column, strlen($m['table'])+1) : $column;
    }

    private function orders(array $related, array $orders): string
    {
        $rust = '';
        foreach ($orders as $by) {
            $column = $related['fields'][is_string($by['column'] ?? null) ? self::bare($related, $by['column']) : ''] ?? throw new NoRust('it orders by another table or an expression');
            $rust .= "\n            .order_by({$related['name']}::".self::ident($column['field']).($by['direction']==='desc' ? '.desc())' : '.asc())');
        }
        return $rust;
    }

    private function relation(string $class, string $name, R\Relation $relation): array
    {
        $m = $this->models[$class];
        $short = class_basename($relation);
        if ($relation instanceof R\MorphTo) return $this->morphTo($m, $name, $relation);
        $related = $this->models[$relation->getRelated()::class] ?? throw new NoRust('its model '.$relation->getRelated()::class.' is not generated');
        // PHP runs the query of a model without a connection on its parent's.
        if (!$relation instanceof R\BelongsTo && !$relation instanceof R\HasOneOrMany && $related['on']!==null && !self::together($m, $related)) throw new NoRust("it joins a table of the connection {$related['on']}");
        if ($relation instanceof R\BelongsTo || $relation instanceof R\HasOneOrMany) foreach ([$relation instanceof R\BelongsTo ? $relation->getOwnerKeyName() : $relation->getLocalKeyName(),$relation->getForeignKeyName()] as $one) if (!is_string($one)) throw new NoRust('its key is several columns');
        $field = Str::snake($name);
        if (isset($m['fields'][$field]) || isset($this->generated[$field])) $field .= '_relation';
        $to = $related['name'];
        $options = [];
        $column = static fn(array $model, string $column)=>$model['fields'][$column] ?? throw new NoRust("no column $column in {$model['table']}");
        $numbers = ['i16','i32','i64'];
        $same = static function (array $a, array $b, string $what) use ($numbers): bool {
            if ($a['type']===$b['type']) return true;
            if (in_array($a['type'], $numbers, true) && in_array($b['type'], $numbers, true) || $a['type']==='String' && in_array($b['type'], [...$numbers,'Uuid'], true) || $b['type']==='String' && in_array($a['type'], [...$numbers,'Uuid'], true)) return false;
            throw new NoRust("$what: {$a['type']} against {$b['type']}");
        };
        // What the relation itself asks for, as withTrashed() does.
        $soft = in_array(SoftDeletingScope::class, $relation->getQuery()->removedScopes(), true) ? null : $related['soft'];
        if ($relation instanceof R\HasOneOrManyThrough || $relation instanceof R\MorphToMany
            || $relation instanceof R\BelongsToMany && (self::pivoted($relation) || $relation->getParentKeyName()!==$m['key'] || $relation->getRelatedKeyName()!==$related['key'])) return $this->joined($m, $related, $name, $field, $relation, $soft);
        $morph = null; $extra = '';
        if ($relation instanceof R\BelongsTo) {
            $foreign = $column($m, $relation->getForeignKeyName());
            $owner = $column($related, $relation->getOwnerKeyName());
            if (!$same($foreign, $owner, 'its keys have different types') || !$this->present($related['class'], $relation->getOwnerKeyName())) return $this->compared($m, $related, $name, $field, $relation, $relation->getForeignKeyName(), $relation->getOwnerKeyName(), $soft, []);
            if ($foreign['field']!==$field.'_id') $options[] = 'foreign_key = '.quote($foreign['field']);
            if ($relation->getOwnerKeyName()!==$related['key']) $options[] = 'owner_key = '.quote($owner['field']);
            $kind = ['belongs_to','BelongsTo<'.($foreign['nullable'] ? "Option<$to>" : $to).'>'];
            // laravel-rust fails to load a missing parent of a column that is never null.
            if ($soft && !$foreign['nullable']) {
                $soft = null;
                $extra .= "\n    /// `$name` in PHP: none when it is deleted.\n    pub fn {$field}_not_deleted(&self) -> Builder<$to> {\n        ".$this->plainly($m, $related, $relation, $related['soft'])[0]."\n    }\n";
                $this->skip($class, 'difference', $name, "a deleted $to is null in PHP and its row in Rust, as its key is never null: ask {$field}_not_deleted()");
            }
        } elseif ($relation instanceof R\BelongsToMany) {
            if ($relation->getPivotColumns()) $extra .= $this->withPivot($m, $name, $field, $relation);
            $options[] = 'table = '.quote($this->place($m, $relation->getTable()));
            $options[] = 'foreign_join_key = '.quote($relation->getForeignPivotKeyName());
            $options[] = 'related_join_key = '.quote($relation->getRelatedPivotKeyName());
            $kind = ['belongs_to_many',"BelongsToMany<$to>"];
        } elseif ($relation instanceof R\HasOneOrMany) {
            if (($relation instanceof R\HasOne || $relation instanceof R\MorphOne) && $relation->isOneOfMany()) throw new NoRust('one of many');
            $foreign = $column($related, $relation->getForeignKeyName());
            $local = $column($m, $relation->getLocalKeyName());
            $alike = $same($foreign, $local, 'its keys have different types');
            if ($relation->getForeignKeyName()!==Str::snake($m['name']).'_id') $options[] = 'foreign_key = '.quote($foreign['field']);
            if ($relation->getLocalKeyName()!==$m['key']) $options[] = 'local_key = '.quote($local['field']);
            // laravel-rust's own polymorphic relations refer to primary keys alone. This one compares any column,
            // and a row created through it receives the type too.
            if ($relation instanceof R\MorphOneOrMany) $morph = $this->condition($related, 'Basic', $relation->getMorphType(), '=', $relation->getMorphClass());
            if (!$alike || !$this->present($class, $relation->getLocalKeyName())) return $this->compared($m, $related, $name, $field, $relation, $relation->getLocalKeyName(), $relation->getForeignKeyName(), $soft, $morph ? [$morph] : []);
            $kind = $relation instanceof R\HasOne || $relation instanceof R\MorphOne ? ['has_one',"HasOne<Option<$to>>"] : ['has_many',"HasMany<$to>"];
        } else throw new NoRust($short);
        $query = $relation->getQuery()->getQuery();
        $filters = $morph ? [$morph] : [];
        if ($soft) $filters[] = $to.'::'.self::ident($related['fields'][$soft]['field']).'.is_null()';
        foreach ($query->wheres as $where) $filters[] = $this->whereOf($related, $where);
        if ($query->orders) {
            try {
                $extra .= "\n    /// `$name()` of PHP, with its order.\n    pub fn {$field}_in_order(&self) -> Builder<$to> {\n        ".$this->plainly($m, $related, $relation, $soft)[0].$this->orders($related, $query->orders)."\n    }\n";
                $this->skip($class, 'difference', $name, "without its order, which {$field}_in_order() has");
            } catch (NoRust) { $this->skip($class, 'difference', $name, 'without its order'); }
        }
        if ($query->limit || $query->groups || $query->havings) throw new NoRust('a limit or a group');
        if ($filters) $options[] = 'filter = '.implode(' & ', $filters);
        return ['name'=>$name,'field'=>$field,'method'=>$extra==='' ? null : substr($extra, 1),'attribute'=>$kind[0].($options ? '('.implode(', ', $options).')' : ''),'type'=>$kind[1],'model'=>$related['class'],'foreign'=>$relation instanceof R\BelongsTo ? $relation->getForeignKeyName() : null,'owner'=>$relation instanceof R\BelongsTo ? $relation->getOwnerKeyName() : null];
    }

    // Whether a relation of many to many filters the table between, by any of the lists that this Laravel has.
    private static function pivoted(R\BelongsToMany $relation, array $lists = ['pivotWheres','pivotWhereIns','pivotWhereBetweens','pivotWhereNulls']): bool
    {
        foreach ($lists as $list) if (property_exists($relation, $list) && (new ReflectionProperty(R\BelongsToMany::class, $list))->getValue($relation)) return true;
        return false;
    }

    // A polymorphic parent: any model of the morph map, by the type and key that the row holds.
    private function morphTo(array $m, string $name, R\MorphTo $relation): array
    {
        $type = $m['fields'][$relation->getMorphType()] ?? throw new NoRust("no column {$relation->getMorphType()}");
        $id = $m['fields'][$relation->getForeignKeyName()] ?? throw new NoRust("no column {$relation->getForeignKeyName()}");
        // A morph map of numbers may be kept in a column of numbers.
        $number = in_array($type['type'], ['i16','i32','i64'], true);
        if ($type['type']!=='String' && !$number) throw new NoRust("its type is a {$type['type']}");
        $find = $this->morphBy($relation, $id['type']) ?? throw new NoRust("its key is a {$id['type']}");
        $macros = array_column((new ReflectionProperty(R\MorphTo::class, 'macroBuffer'))->getValue($relation), 'method');
        $trashed = array_intersect($macros, ['withTrashed','withoutGlobalScopes']) || $relation->getQuery()->removedScopes();
        if (array_diff($macros, ['withTrashed','withoutGlobalScopes','when']) || $relation->getQuery()->getQuery()->wheres) throw new NoRust('it filters its parent');
        $field = Str::snake($name);
        if (isset($m['fields'][$field]) || isset($this->generated[$field])) $field .= '_relation';
        [$kind, $key] = [self::ident($type['field']), self::ident($id['field'])];
        $some = [];
        if ($type['nullable']) $some["Some($kind)"] = "self.$kind".($number ? '' : '.as_deref()');
        if ($id['nullable']) $some["Some($key)"] = "self.$key";
        $rust = '    pub async fn '.self::ident($field)."(&self) -> laravel::Result<Option<Morphable>> {\n";
        if (count($some)===1) $rust .= '        let '.key($some).' = '.current($some)." else { return Ok(None) };\n";
        elseif ($some) $rust .= '        let ('.implode(', ', array_keys($some)).') = ('.implode(', ', $some).") else { return Ok(None) };\n";
        $rust .= "        Morphable::$find(".($number ? '&'.($type['nullable'] ? $kind : "self.$kind").'.to_string()' : ($type['nullable'] ? $kind : "&self.$kind")).', '.($id['nullable'] ? $key : "self.$key").', '.($trashed ? 'true' : 'false').$this->at($m, 'self').").await\n    }\n";
        return ['name'=>$name,'field'=>$field,'method'=>$rust,'model'=>null,'foreign'=>null];
    }

    // The last argument of Morphable::by_*(), which it has when some model of the map takes the connection of the row that asks.
    private function at(array $m, string $row): string
    {
        if (!array_any($this->morphs(), fn($class)=>isset($this->models[$class]) && $this->models[$class]['on']===null)) return '';
        return ', '.($this->where_is($m, $row) ?? 'None');
    }

    // A relation through another table by columns that laravel-rust's relations cannot name: its query.
    private function joined(array $m, array $related, string $name, string $field, R\Relation $relation, ?string $soft): array
    {
        $plain = static fn(string $column)=>substr($column, (int)strrpos('.'.$column, '.'));
        $value = static fn(mixed $value)=>match (true) {
            is_bool($value)=>$value ? 'true' : 'false', is_int($value)=>$value.'i64', is_string($value)=>quote($value),
            $value instanceof BackedEnum && is_string($value->value)=>quote($value->value), default=>throw new NoRust('it filters its pivot by a '.get_debug_type($value)),
        };
        $filters = [];
        if ($relation instanceof R\HasOneOrManyThrough) {
            if ($relation instanceof R\HasOneThrough && $relation->isOneOfMany()) throw new NoRust('one of many');
            $through = $relation->getParent();
            [$table, $own, $local, $select, $key] = [$through->getTable(), $plain($relation->getFirstKeyName()), $relation->getLocalKeyName(), $relation->getSecondLocalKeyName(), $plain($relation->getForeignKeyName())];
            $scopes = (new ReflectionProperty(Illuminate\Database\Eloquent\Builder::class, 'scopes'))->getValue($relation->getQuery());
            if (isset($scopes['SoftDeletableHasManyThrough'])) $filters[] = 'laravel::db::col('.quote($through->getDeletedAtColumn()).').is_null()';
        } else {
            [$table, $own, $local, $select, $key] = [$relation->getTable(), $relation->getForeignPivotKeyName(), $relation->getParentKeyName(), $relation->getRelatedPivotKeyName(), $relation->getRelatedKeyName()];
            if ($relation instanceof R\MorphToMany) $filters[] = 'laravel::db::col('.quote($relation->getMorphType()).').eq('.(in_array($this->typeOf($m, $relation->getTable(), $relation->getMorphType()), ['i16','i32','i64'], true) ? (int)$relation->getMorphClass().'i64' : quote((string)$relation->getMorphClass())).')';
            foreach ((new ReflectionProperty(R\BelongsToMany::class, 'pivotWheres'))->getValue($relation) as $where) {
                [$column, $operator, $expected, $boolean] = $where+[1=>null,2=>null,3=>'and'];
                if ($expected===null) [$operator, $expected] = ['=',$operator];
                if ($operator!=='=' || $boolean!=='and' || !is_string($column)) throw new NoRust('it filters its pivot');
                $filters[] = 'laravel::db::col('.quote($plain($column)).').eq('.$value($expected).')';
            }
            if (self::pivoted($relation, ['pivotWhereIns','pivotWhereBetweens'])) throw new NoRust('it filters its pivot');
        }
        $local = $m['fields'][$local] ?? throw new NoRust("no column $local");
        $key = $related['fields'][$key] ?? throw new NoRust("no column $key in {$related['table']}");
        $column = 'laravel::db::col('.quote($own).')';
        // A null key refers to no row, whatever the other table holds.
        array_unshift($filters, $column.'.eq('.(in_array($local['type'], ['Uuid','i64','i32','i16'], true) ? '' : '&').'self.'.self::ident($local['field']).')', ...($local['nullable'] ? [$column.'.is_not_null()'] : []));
        $to = $related['name'];
        $where = ["$to::".self::ident($key['field'])." .is_in(linked)"];
        $where[0] = str_replace(' .', '.', $where[0]);
        if ($soft) $where[] = "$to::".self::ident($related['fields'][$soft]['field']).'.is_null()';
        $query = $relation->getQuery()->getQuery();
        if ($query->limit || $query->groups || $query->havings) throw new NoRust('a limit or a group');
        foreach ($query->wheres as $found) {
            if (!is_string($found['column'] ?? null) || !str_starts_with($found['column'], $table.'.')) { $where[] = $this->whereOf($related, $found); continue; }
            // The other table's own columns.
            $by = 'laravel::db::col('.quote($plain($found['column'])).')';
            $filters[] = $by.match (($found['boolean'] ?? 'and').$found['type'].($found['operator'] ?? '')) {
                'andBasic='=>'.eq('.$value($found['value']).')', 'andNull'=>'.is_null()', 'andNotNull'=>'.is_not_null()', default=>throw new NoRust("it filters $table"),
            };
        }
        $order = $this->orders($related, $query->orders ?? []);
        $rust = '    pub fn '.self::ident($field)."(&self) -> Builder<$to> {\n        let linked = laravel::db::table(".quote($this->place($m, $table)).')'
            ."\n            .select([".quote($select)."])\n            .filter(".implode(' & ', $filters).");\n        ".$this->asks($m, $related)."\n            .filter(".implode(' & ', $where).")$order\n    }\n";
        if ($relation instanceof R\BelongsToMany && $relation->getPivotColumns()) $rust .= $this->withPivot($m, $name, $field, $relation);
        return ['name'=>$name,'field'=>$field,'method'=>$rust,'model'=>$related['class'],'foreign'=>null];
    }

    // A where that Laravel's query builder holds.
    private function whereOf(array $model, array $where): string
    {
        $how = $where['boolean'] ?? 'and';
        if (str_ends_with($how, ' not')) return '!('.$this->whereOf($model, ['boolean'=>substr($how, 0, -4)]+$where).')';
        if ($how!=='and') throw new NoRust('it filters with or, which in SQL lets in the rows of others');
        // where(fn ($query) => $query->where(...)->orWhere(...))
        if ($where['type']==='Nested') {
            $any = []; $all = [];
            foreach ($where['query']->wheres as $one) {
                $how = $one['boolean'] ?? 'and';
                if (str_starts_with($how, 'or') && $all) { $any[] = implode(' & ', $all); $all = []; }
                $all[] = $this->whereOf($model, ['boolean'=>str_ends_with($how, ' not') ? 'and not' : 'and']+$one);
            }
            $any[] = implode(' & ', $all);
            return '('.implode(' | ', array_map(static fn($one)=>count($any)>1 && str_contains($one, ' & ') ? "($one)" : $one, $any)).')';
        }
        $name = is_string($where['column'] ?? null) ? $where['column'] : throw new NoRust("it filters with {$where['type']}");
        return $this->condition($model, $where['type'], self::bare($model, $name), $where['operator'] ?? '=', $where['value'] ?? $where['values'] ?? null);
    }

    private function condition(array $model, string $type, string $column, string $operator, mixed $value, ?Closure $write = null): string
    {
        $field = $model['fields'][$column] ?? throw new NoRust("it filters by $column, which is no column of {$model['table']}");
        $rust = $model['name'].'::'.self::ident($field['field']);
        $write ??= fn($value)=>$this->literal($field, $value);
        return match ($type) {
            // Of a column that is never null, the database says it all the same.
            'Null'=>$field['nullable'] ? "$rust.is_null()" : "$rust.expr().is_null()",
            'NotNull'=>$field['nullable'] ? "$rust.is_not_null()" : "$rust.expr().is_not_null()",
            'In','InRaw'=>"$rust.is_in([".implode(', ', array_map($write, $value)).'])',
            'NotIn'=>"$rust.is_not_in([".implode(', ', array_map($write, $value)).'])',
            'Basic'=>in_array(strtolower($operator), ['like','ilike'], true) ? $this->like($model, $field, $rust, strtolower($operator), $write($value)) : $rust.'.'.(['='=>'eq','!='=>'ne','<>'=>'ne','<'=>'lt','<='=>'le','>'=>'gt','>='=>'ge'][$operator] ?? throw new NoRust("the operator $operator")).'('.$write($value).')',
            default=>throw new NoRust("it filters with $type"),
        };
    }

    // PostgreSQL's `like` tells capitals apart, and the others do not.
    private function like(array $model, array $field, string $rust, string $operator, string $pattern): string
    {
        if ($field['type']!=='String') throw new NoRust("the operator $operator on a {$field['type']}");
        $sensitive = $operator==='like' && $this->catalog($model['model']->getConnection())['driver']==='pgsql';
        return $rust.($sensitive ? '.like_case_sensitive(' : '.like(').$pattern.')';
    }

    // A PHP value as an expression of a column's type.
    private function literal(array $field, mixed $value): string
    {
        if ($value instanceof BackedEnum) $value = $value->value;
        if ($value===null) return 'None';
        if ($field['enum']) {
            $case = $field['enum']::tryFrom((string)$value) ?? throw new NoRust("$value is no case of {$field['enum']}");
            return $this->enums[$field['enum']].'::'.self::variant($case->name);
        }
        $type = $field['type'];
        return match (true) {
            $type==='String' && is_scalar($value)=>quote((string)$value),
            $type==='bool'=>$value ? 'true' : 'false',
            in_array($type, ['i16','i32','i64'], true) && is_numeric($value) && (string)(int)$value===(string)$value=>(string)$value,
            in_array($type, ['i16','i32','i64'], true) && is_bool($value)=>$value ? '1' : '0',
            in_array($type, ['f32','f64'], true) && is_numeric($value)=>var_export((float)$value, true),
            $type==='Decimal' && is_numeric($value)=>quote((string)$value).'.parse::<Decimal>().expect("a decimal")',
            $type==='Json<Value>'=>'json!('.self::json($value).')',
            $type==='Uuid' && is_string($value) && Str::isUuid($value)=>quote($value).'.parse::<Uuid>().expect("a uuid")',
            $type==='Date' && is_string($value) && preg_match('/^\d{4}-\d\d-\d\d$/', $value)=>quote($value).'.parse::<Date>().expect("a date")',
            $type==='Time' && is_string($value) && preg_match('/^\d\d:\d\d(:\d\d)?$/', $value)=>quote($value).'.parse::<Time>().expect("a time")',
            $type==='Timestamp' && is_string($value) && !($field['zone'] ?? true) && preg_match('/^(\d{4}-\d\d-\d\d)(?:[ T](\d\d:\d\d(?::\d\d)?))?$/', $value, $at)=>quote($at[1].'T'.str_pad($at[2] ?? '00:00', 8, ':00').'Z').'.parse::<Timestamp>().expect("a date")',
            $type==='Encrypted<String>' && is_string($value)=>quote($value),
            $type==='Encrypted<Value>'=>'json!('.self::json($value).')',
            $type==='PasswordHash' && is_string($value)=>quote($value),
            default=>throw new NoRust('a '.get_debug_type($value)." for a $type"),
        };
    }

    // --- PHP of the model ---------------------------------------------------

    private array $trees = [];

    // The syntax tree of a file, read once: the methods of the models and their factories stay anyway.
    private function tree(string $file): array
    {
        return $this->trees[$file] ??= (new NodeTraverser(new NameResolver))->traverse((new ParserFactory)->createForHostVersion()->parse(file_get_contents($file)) ?? []);
    }

    private function parse(string $file, ?string $of = null): array
    {
        if (isset($this->files[$file.'#'.$of])) return $this->files[$file.'#'.$of];
        $tree = $this->tree($file);
        $class = (new NodeFinder)->findFirst($tree, static fn(Node $node)=>$node instanceof T\ClassLike && ($of===null || (string)$node->name===$of));
        $methods = [];
        foreach ($class?->getMethods() ?? [] as $method) $methods[(string)$method->name] = $method;
        return $this->files[$file.'#'.$of] = $methods;
    }

    private function code(string $class): void
    {
        $this->self = $class; $others = [];
        $m = &$this->models[$class];
        $relations = array_keys($this->built($class));
        foreach ($this->methods($class) as $name=>$method) {
            $return = $method->returnType instanceof Node\Name ? (string)$method->returnType : '';
            $scope = array_filter($method->attrGroups, static fn($group)=>array_filter($group->attrs, static fn($a)=>class_basename((string)$a->name)==='Scope'));
            if ($scope || preg_match('/^scope[A-Z]/', $name)) {
                $rust = Str::snake($scope ? $name : substr($name, 5));
                if (isset($m['fields'][$rust]) || isset($this->generated[$rust]) || in_array($rust, array_column($m['relations'], 'field'), true)) $rust .= '_scope';
                try {
                    // A chain of wheres is a condition, and anything else a function of the query.
                    try { $made = $this->scope($m, $rust, $method); } catch (NoRust $e) { try { $made = $this->filtering($m, $rust, $method); } catch (NoRust $other) { throw $e->getMessage()==='more than one statement' || str_starts_with($e->getMessage(), 'it calls') ? $other : $e; } }
                    $m['items'][] = $made;
                    $this->done('scopes');
                    $this->good($class, 'scope', $name, $rust);
                } catch (Throwable $e) {
                    $this->skip($class, 'scope', $name, self::why($e));
                }
            } elseif (!self::computes($name, $method) && !in_array($name, [...$relations,...self::OWN], true) && !preg_match('/^(boot|initialize)[A-Z]/', $name) && !is_a($return, R\Relation::class, true)) $others[$name] = $method;
        }
        foreach ($others as $name=>$method) {
            if (!$method->isPublic()) continue;
            try {
                $this->uses = [];
                $m['items'][] = $this->method($m, $name, $method);
                $this->done('methods');
                $this->good($class, 'method', $name, (str_contains(end($m['items']), '(&mut self') ? '&mut ' : '').$m['functions'][$name], null, $this->uses);
            } catch (Throwable $e) {
                $this->skip($class, 'method', $name, self::why($e));
            }
        }
    }

    // What the model shows for an attribute, as a method, and what it stores for one, before it writes.
    private function accessor(array &$m, string $name, T\ClassMethod $method): void
    {
        $own = preg_match('/^get(\w+)Attribute$/', $name, $old) && !$method->returnType instanceof Node\Name\FullyQualified || $old && !is_a((string)$method->returnType, Illuminate\Database\Eloquent\Casts\Attribute::class, true);
        $get = $set = null; $keeps = [];
        if ($own) [$column, $get] = [Str::snake($old[1]), new E\Closure(['params'=>$method->params,'stmts'=>$method->stmts,'returnType'=>$method->returnType])];
        else {
            $column = Str::snake($name);
            $made = count($method->stmts)===1 && $method->stmts[0] instanceof T\Return_ ? $method->stmts[0]->expr : null;
            while ($made instanceof E\MethodCall && !$made->args && $made->name instanceof Node\Identifier && in_array((string)$made->name, ['shouldCache','withoutObjectCaching'], true)) { $keeps[] = (string)$made->name; $made = $made->var; }
            $kind = $made instanceof E\New_ ? 'make' : ($made instanceof E\StaticCall && $made->name instanceof Node\Identifier ? (string)$made->name : '');
            if (!in_array($kind, ['make','get','set'], true) || !$made->class instanceof Node\Name || !is_a((string)$made->class, Illuminate\Database\Eloquent\Casts\Attribute::class, true)) {
                // Its setter runs in PHP all the same: whoever writes that column has to know.
                try { $sets = (new ReflectionMethod($m['class'], $name))->invoke($m['model'])->set!==null; } catch (Throwable) { $sets = true; }
                if ($sets) $this->skip($m['class'], 'setter', $column, 'it does not only make an Attribute');
                throw new NoRust('it does not only make an Attribute');
            }
            foreach ($made->args as $at=>$arg) if (!$arg->value instanceof E\ConstFetch || strtolower((string)$arg->value->name)!=='null') { $to = $arg->name ? (string)$arg->name : ($kind==='set' ? 'set' : ['get','set'][$at]); $$to = $arg->value; }
        }
        $field = $m['fields'][$column] ?? null;
        $scope = ['this'=>['model:'.$m['class'],'self']];
        [$this->async, $this->eager, $this->siblings, $this->bound, $this->needs, $this->uses] = [false, false, null, null, [], []];
        $why = null;
        if ($get) try {
            // Attribute::get($this->stage(...))
            if ($get instanceof E\MethodCall && $get->isFirstClassCallable()) $get = new E\ArrowFunction(['expr'=>new E\MethodCall($get->var, $get->name)]);
            if (!$get instanceof E\Closure && !$get instanceof E\ArrowFunction) throw new NoRust('its getter is no closure');
            if ($get->params) $scope[$get->params[0]->var->name] = $field ? ['column:'.($field['nullable'] ? '?' : '').$field['type'], 'self.'.self::ident($field['field']).'.clone()'] : ['const',null];
            $read = fn()=>$get instanceof E\ArrowFunction ? $this->typed($get->expr, $scope) : $this->block($get->stmts, $scope, $name);
            try { [$type, $value] = $read(); } catch (NoRust) { $this->needs = []; [$type, $value] = $this->apart($read, $m['class'], $column); }
            $says = $get->returnType instanceof Node\NullableType ? $get->returnType->type : $get->returnType;
            [$kind, $value] = $this->returned($type, $value, (string)($says instanceof Node\Identifier ? $says : '')==='string');
            $rust = $column;
            if ($field || isset($this->generated[$rust]) || in_array($rust, array_column($m['relations'], 'field'), true)) $rust .= '_attribute';
            $m['items'][] = '    /// '.($field ? "What Eloquent shows for `$column`, whose field keeps what the row stores." : "`$column` in Eloquent.")."\n    pub fn ".self::ident($rust)."(&self) -> $kind {\n        $value\n    }\n";
            $this->accessors[] = [$m['class'],$column,$m['name'],$rust];
            $maybe = str_starts_with($kind, 'Option<') ? '?' : ''; $kind = $maybe ? substr($kind, 7, -1) : $kind;
            $plain = ['String'=>'str','i64'=>'int','bool'=>'bool','f64'=>'float','Uuid'=>'uuid','Value'=>'json','Date'=>'date'][$kind] ?? null;
            // What the object keeps of what it showed or was given, which no field of the row holds.
            $kept = match (true) {
                $set && in_array('shouldCache', $keeps, true)=>"after a write PHP's object shows the $column that it was given, and here what its accessor computes",
                in_array('shouldCache', $keeps, true)=>"PHP's object keeps the first $column that it shows, and here each look computes it",
                $set && !in_array('withoutObjectCaching', $keeps, true)=>"after a write that gives $column an object PHP shows that object, and here what its accessor computes",
                !$own && !in_array($plain, ['str','int','bool','float'], true) && !in_array('withoutObjectCaching', $keeps, true)=>"PHP's object keeps the first $column that it shows when it is an object, and here each look computes it",
                default=>null,
            };
            $m['shows'][$column] = [$rust,$plain ? $maybe.$plain : "column:$maybe$kind",$kept!==null,$set && in_array('shouldCache', $keeps, true)];
            if ($kept!==null) $this->skip($m['class'], 'difference', $column, $kept);
            $this->done('accessors');
            $this->good($m['class'], 'accessor', $name, $rust, null, [...$this->uses,...$this->needs]);
        } catch (Throwable $e) {
            $why = self::why($e);
        }
        [$this->uses, $this->needs] = [[], []];
        if ($set) try {
            if (!$set instanceof E\ArrowFunction && !$set instanceof E\Closure) throw new NoRust('its setter is no closure');
            $m['setters'][$column] = $this->apart(fn()=>$this->stores($m, $column, $set), $m['class'], $column); $m['sets'][$column] = $set;
            $this->good($m['class'], 'setter', $column);
            $this->done('setters');
        } catch (Throwable $e) {
            $this->skip($m['class'], 'setter', $column, self::why($e));
        }
        if ($why!==null) throw new NoRust($why);
    }

    public array $accessors = [];
    private bool $waits = false;     // whether it read an attribute that no Rust computes yet

    // What a model shows for an attribute that it computes, as [type, Rust], or null when it shows what the row stores.
    // Without the Rust of a row, whoever asks has only the column.
    private function shown(array $m, string $name, ?string $row): ?array
    {
        try { $computes = $m['model']->hasGetMutator($name) || $m['model']->hasAttributeGetMutator($name); } catch (Throwable) { $computes = true; }
        if ($computes) {
            $one = $this->models[$m['class']]['shows'][Str::snake($name)] ?? null;
            if (!$one) { $this->waits = true; throw new NoRust("it reads $name, whose accessor is not translated"); }
            if ($row===null) throw new NoRust("it reads $name, which an accessor computes from the row");
            if ($one[3]) throw new NoRust("it reads $name, which PHP's object shows as it was given after a write");
            if ($one[2]) $this->notes($m['class'], '.'.Str::snake($name));
            return [$one[1],"$row.".self::ident($one[0]).'()'];
        }
        $cast = explode(':', (string)(is_string($cast=$m['model']->getCasts()[$name] ?? '') ? $cast : ''))[0];
        if (class_exists($cast) && !str_starts_with($cast, 'Illuminate\\') && !is_a($cast, 'Spatie\\LaravelData\\Contracts\\BaseData', true) && (is_a($cast, Illuminate\Contracts\Database\Eloquent\CastsAttributes::class, true) || is_a($cast, Illuminate\Contracts\Database\Eloquent\Castable::class, true))) throw new NoRust("it reads $name, whose cast gives another thing than the row stores");
        return null;
    }

    // What PHP's object shows of a date with a time under a cast to `date`: its midnight.
    private function showsDay(array $m, array $field, string $rust, bool $maybe): string
    {
        if ($field['type']!=='Timestamp' || !in_array($m['model']->getCasts()[$field['column']] ?? null, ['date','immutable_date'], true)) return $rust;
        if ($field['zone'] && config('app.timezone')!=='UTC') throw new NoRust("it reads {$field['column']}, whose day depends on the timezone");
        return $maybe ? "$rust.map(crate::dates::day)" : "crate::dates::day($rust)";
    }

    // The attributes that every model computes. One that reads another waits for it, whichever comes first.
    private function computed(): void
    {
        $jobs = [];
        foreach ($this->models as $class=>$m) if ($m['file']) $this->each(function (string $class) use (&$jobs): void {
            foreach ($this->methods($class) as $name=>$method) if ($kind=self::computes($name, $method)) $jobs[] = [$class,$kind,$name,$method];
        }, [$class]);
        for ($last=false;$jobs;$jobs=$later) {
            $later = [];
            foreach ($jobs as $job) {
                [$class, $kind, $name, $method] = $job;
                $kept = [$this->report,$this->facts,$this->done,$this->accessors,$this->models[$class]];
                $this->waits = false; $this->self = $class;
                try {
                    if ($kind==='set') $this->setter($this->models[$class], $name, $method); else $this->accessor($this->models[$class], $name, $method);
                } catch (Throwable $e) {
                    $this->skip($class, $kind==='set' ? 'setter' : 'accessor', $kind==='set' ? Str::snake(substr($name, 3, -9)) : $name, self::why($e));
                }
                if (!$this->waits || $last) continue;
                [$this->report, $this->facts, $this->done, $this->accessors, $this->models[$class]] = $kept;
                $later[] = $job;
            }
            // Nobody else's is still to come.
            $last = count($later)===count($jobs);
        }
    }

    // Whether a method is an accessor (`get`), an old mutator (`set`) or none.
    private static function computes(string $name, T\ClassMethod $method): ?string
    {
        if (preg_match('/^scope[A-Z]/', $name) || array_filter($method->attrGroups, static fn($group)=>array_filter($group->attrs, static fn($a)=>class_basename((string)$a->name)==='Scope'))) return null;
        if (is_a($method->returnType instanceof Node\Name ? (string)$method->returnType : '', Illuminate\Database\Eloquent\Casts\Attribute::class, true) || preg_match('/^get\w+Attribute$/', $name)) return 'get';
        return preg_match('/^set\w+Attribute$/', $name) ? 'set' : null;
    }

    private function setter(array &$m, string $name, T\ClassMethod $method): void
    {
        $column = Str::snake(substr($name, 3, -9));
        [$this->async, $this->eager, $this->siblings, $this->bound, $this->needs] = [false, false, null, null, []];
        $m['setters'][$column] = $this->apart(fn()=>$this->stores($m, $column, $method), $m['class'], $column); $m['sets'][$column] = $method;
        $this->good($m['class'], 'setter', $column);
        $this->done('setters');
    }

    // What a write fills in: the model's own defaults, its `creating` events and its dates, which Eloquent
    // stores in the application's timezone and laravel-rust would store in UTC.
    private function hooks(string $class): void
    {
        $m = &$this->models[$class];
        $creating = ''; $updating = '';
        $name = $m['name'];
        // What was given goes through its mutators when PHP sets it: before the defaults that are missing and before any event.
        // When one writes what another reads or writes, each looks at what was given, and not at what an earlier one left.
        $setters = $m['setters'] ?? []; $given = null; $stores = array_count_values(array_merge(...array_values(array_map(array_keys(...), $setters))));
        if (array_filter($stores, static fn($many)=>$many>1) || array_filter($setters, static fn($stored, $column)=>array_intersect(array_diff(array_keys($stored), [$column]), array_keys($setters)), ARRAY_FILTER_USE_BOTH)) {
            $given = static fn(string $field)=>'given_'.preg_replace('/\W+/', '_', $field);
            foreach (array_unique([...array_keys($setters),...array_keys($stores)]) as $column) { $field = self::ident($m['fields'][$column]['field']); $creating .= "        let {$given($field)} = draft.get($name::$field).cloned();\n"; }
            $twice = implode(' and ', array_keys(array_filter($stores, static fn($many)=>$many>1)));
            if ($twice!=='') foreach (['create','update'] as $write) $this->skip($class, 'difference', $write, "several mutators write $twice: when a write gives the columns of more than one, the last one declared stays, and in PHP the last one given");
        }
        foreach ($setters as $column=>$stored) {
            $rust = "$name::".self::ident($m['fields'][$column]['field']); $own = 'self.'.self::ident($m['fields'][$column]['field']);
            $sets = $changes = '';
            foreach ($stored as $to=>$value) {
                $is = $to===$column; $to = self::ident($m['fields'][$to]['field']);
                // Another column that the write gives itself keeps that.
                $sets .= $is ? "            draft.set($name::$to, $value);\n" : "            if ".($given ? $given($to) : "draft.get($name::$to)").".is_none() {\n                draft.set($name::$to, $value);\n            }\n";
                $changes .= $is ? "            self.$to = $value;\n" : "            if !changes.has($name::$to) {\n                self.$to = $value;\n            }\n";
            }
            $creating .= "        if let Some(value) = ".($given ? $given(self::ident($m['fields'][$column]['field'])).'.clone()' : "draft.get($rust).cloned()")." {\n$sets        }\n";
            $updating .= "        if changes.has($rust) {\n            let value = $own.clone();\n$changes        }\n";
            if (!($others=array_diff(array_keys($stored), [$column])) && !($settles=$this->settles($m, $column))) $this->skip($class, 'difference', 'update', "giving $column the value that it has writes nothing, and in PHP its mutator ".($settles===null ? 'may change' : 'changes').' it again');
            if ($others) {
                $others = implode(' and ', $others);
                foreach (['create','update'] as $write) $this->skip($class, 'difference', $write, "the mutator of $column writes $others: when a write gives $others too, that one stays, and in PHP the last one given");
                $this->skip($class, 'difference', 'update', "giving $column the value that it has writes nothing, and in PHP its mutator writes $others again");
            }
        }
        foreach ($m['model']->getAttributes() as $column=>$value) {
            if ($value===null) continue;
            if (!isset($m['fields'][$column])) { if (isset($m['columns'][$column])) $this->skip($class, 'default', $column, 'its column has no type here'); continue; }
            try {
                $creating .= $this->set($m, $column, 'const', $value, 'is_none()');
                $this->done('defaults');
                $this->good($class, 'default', $column);
            } catch (Throwable $e) {
                $this->skip($class, 'default', $column, self::why($e));
            }
        }
        // The factory completes the row before it is saved.
        if (isset($m['making'])) $creating .= "/*MADE*/";
        $listeners = app('events')->getRawListeners();
        $deeds = ['saving'=>['',''],'creating'=>['',''],'updating'=>['','']];
        $acts = [];
        // The events run in PHP, around each row that Rust inserts. PHP gives the unique ids too: rows of the same
        // second are often sorted by them, and orderedUuid() and uuid7() have no order between them.
        $remote = getenv('LARAVEL_TEST_MODELS_EVENTS')==='php';
        // PHP and Rust tell each other the dates to the second, on the clock of the application.
        // What a test gives to such a column goes through the model of PHP, as with a mutator.
        if ($remote) foreach (array_keys($m['fields']) as $column) if ($this->rewrites($m, (string)$column)) $this->skip($class, 'stored', (string)$column, "the model's own setAttribute() changes it");
        if ($remote && $m['model']->getDateFormat()!=='Y-m-d H:i:s') $this->skip($class, 'events', 'created', 'its model stores dates in a format of its own');
        if ($remote && ($m['model']->usesUniqueIds() || array_intersect(array_keys((fn()=>$this->dispatchesEvents)->call($m['model'])),['saving','creating','created','saved']) || array_any(['saving','creating','created','saved'], static fn($event)=>app('events')->hasListeners("eloquent.$event: $class")))) {
            $key = $m['fields'][$m['key']] ?? null;
            if ($m['whole']!==null || !$key) $this->skip($class, 'events', 'created', 'PHP has to find the row that it hears of, and the table has no key of one column');
            else {
                $puts = $sets = '';
                foreach ($m['fields'] as $column=>$field) {
                    $own = "$name::".self::ident($field['field']);
                    $puts .= '        given.put('.quote($column).", draft.get($own));\n";
                    $sets .= "        changed.set(draft, $own, ".quote($column).")?;\n";
                }
                $deeds['creating'][0] = '        let mut given = crate::backend::Given::new('.quote($class).");\n$puts        let changed = crate::backend::before(given).await?;\n$sets";
                $acts['created'] = 'let mut given = crate::backend::Given::new('.quote($class).'); given.put('.quote($m['key']).', Some(&row.'.self::ident($key['field'])."));\n        crate::backend::after(given).await?;";
            }
        }
        foreach ($remote ? [] : ['creating','created','saving','updating','updated','saved','forceDeleting','deleting','trashed','deleted','restoring','restored','forceDeleted'] as $event) {
            $all = array_values($listeners["eloquent.$event: $class"] ?? []); $ended = false;
            foreach ($all as $at=>$listener) {
                $where = is_string($listener) ? $listener : ($listener instanceof Closure ? (static function (ReflectionFunction $one, string $root): string { return (str_starts_with((string)$one->getFileName(), $root) ? substr((string)$one->getFileName(), strlen($root)+1) : basename((string)$one->getFileName())).':'.$one->getStartLine(); })(new ReflectionFunction($listener), $this->root) : 'a callable');
                // What these packages keep in the cache is of the application's process, not of the database.
                if (is_string($listener) && str_starts_with($listener, 'Rennokki\\QueryCache\\FlushQueryCacheObserver@') || str_contains($where, 'RefreshesPermissionCache.php')) {
                    $this->skip($class, 'difference', 'cache', "$where: a row written here empties no cache");
                    continue;
                }
                // PHP never reaches it.
                if ($ended) { $this->skip($class, 'difference', $event, "$where never runs, in PHP or here: a listener before it returns something"); continue; }
                if (is_string($listener) || $listener instanceof Closure) try {
                    $ended = $this->stops($m, $listener, $event, $at<count($all)-1);
                } catch (NoRust $e) {
                    $this->skip($class, 'events', $event, "$where: ".$e->getMessage());
                    continue;
                }
                if (isset(self::MOMENTS[$event]) && (is_string($listener) || $listener instanceof Closure)) {
                    try {
                        $this->uses = [];
                        foreach ($this->after($m, $listener, $event) as $moment=>$rust) $acts[$moment] = ($acts[$moment] ?? '').$rust;
                        $this->done('events after a write');
                        $this->good($class, 'events', $event, null, $where, $this->uses);
                    } catch (Throwable $e) {
                        $this->skip($class, 'events', $event, "$where: ".self::why($e));
                    }
                    continue;
                }
                if (is_string($listener) && isset($deeds[$event])) {
                    try {
                        $this->uses = [];
                        [$new, $old] = $this->observed($m, $listener, $event);
                        if ($this->wanted) throw new NoRust('it creates rows with a factory');
                        $deeds[$event][0] .= $new; $deeds[$event][1] .= $old;
                        $this->differs($class, $event, $listener);
                        $this->done('observers');
                        $this->good($class, 'events', $event, null, $listener, $this->uses);
                    } catch (Throwable $e) {
                        $this->skip($class, 'events', $event, "$listener: ".self::why($e));
                    }
                    continue;
                }
                if (!$listener instanceof Closure) {
                    $this->skip($class, 'events', $event, 'an observer: '.(is_string($listener) ? $listener : 'a callable'));
                    continue;
                }
                $function = new ReflectionFunction($listener);
                try {
                    $this->uses = [];
                    if (!isset($deeds[$event])) throw new NoRust('only what happens before a write is translated');
                    try {
                        $deeds[$event][0] .= $event==='creating' ? $this->filling($m, $function) : throw new NoRust($event);
                    } catch (NoRust) {
                        $closure = $this->closure($function);
                        $this->self = $class;
                        [$new, $old] = $this->bodies($m, $closure instanceof E\ArrowFunction ? [new T\Expression($closure->expr)] : $closure->stmts, $closure->params[0]->var->name, $event);
                        if ($this->wanted) throw new NoRust('it creates rows with a factory');
                        $deeds[$event][0] .= $new; $deeds[$event][1] .= $old;
                        $this->differs($class, $event, 'a closure');
                    }
                    $this->done('events');
                    $this->good($class, 'events', $event, null, $where, $this->uses);
                } catch (Throwable $e) {
                    $this->skip($class, 'events', $event, "$where: ".self::why($e));
                }
            }
        }
        // Eloquent says `saving` first. A row that changes says `updating` after it.
        $creating .= $deeds['saving'][0].($remote ? '' : $this->ids($m)).$deeds['creating'][0]; $updating .= $deeds['saving'][1].$deeds['updating'][1];
        foreach (['created_at'=>$m['model']->usesTimestamps() ? $m['model']->getCreatedAtColumn() : null,'updated_at'=>$m['model']->usesTimestamps() ? $m['model']->getUpdatedAtColumn() : null] as $stamp=>$column) {
            $field = $m['fields'][$column] ?? null;
            if (!$field || $field['type']!=='Timestamp') continue;
            $now = self::nowFor($field);
            if ($field['nullable']) $now = "Some($now)";
            $rust = "$name::".self::ident($field['field']);
            $creating .= "        if draft.get($rust).is_none() {\n            draft.set($rust, $now);\n        }\n";
            if ($stamp==='updated_at') $updating .= "        if !changes.has($rust) {\n            self.".self::ident($field['field'])." = $now;\n        }\n";
        }
        $ok = "        Ok(())\n"; $deleting = isset($acts['deleting']) && trim($acts['deleting'])!=='' ? "        Self::on_deleting(self.clone()).await\n" : '';
        $m['moments'] = $this->moments($m, $acts);
        foreach (array_keys($m['model']->getGlobalScopes()) as $scope) if ($scope!==SoftDeletingScope::class) $this->skip($class, 'difference', 'global scope', 'every query in PHP has the scope '.preg_replace('/^.*\\\\/', '', (string)$scope).', and none here');
        // By its key alone, a write of this row would reach others.
        if ($m['whole']!==null) {
            $refuses = '        Err(laravel::Error::msg('.quote($m['whole'] ? "a $name has no single key: change or delete it with this_row()" : "a $name has no key: ask for the rows to change or delete with query()")."))\n";
            [$updating, $deleting] = [[$refuses],$refuses];
        }
        $parts = array_filter([
            $creating==='' ? '' : "    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {\n$creating$ok    }\n",
            $updating==='' ? '' : (is_array($updating) ? "    async fn updating(&mut self, _changes: &Changes<Self>) -> laravel::Result<()> {\n{$updating[0]}    }\n" : "    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {\n$updating$ok    }\n"),
            $deleting==='' ? '' : "    async fn deleting(&self) -> laravel::Result<()> {\n$deleting    }\n",
        ]);
        if ($parts) $m['hooks'] = "impl Hooks for $name {\n".implode("\n", $parts)."}\n";
    }

    // The columns that a closure of the application gives to the model it receives.
    private function filling(array $m, ReflectionFunction $function): string
    {
        $closure = $this->closure($function);
        $this->self = $m['class'];
        return $this->fills($m, $closure instanceof E\ArrowFunction ? [new T\Expression($closure->expr)] : $closure->stmts, $closure->params[0]->var->name);
    }

    private function closure(ReflectionFunction $function): E\Closure|E\ArrowFunction
    {
        if (!$this->open((string)$function->getFileName())) throw new NoRust('of a package');
        $tree = $this->tree($function->getFileName());
        return (new NodeFinder)->findFirst($tree, fn(Node $node)=>($node instanceof E\Closure || $node instanceof E\ArrowFunction) && $node->getStartLine()===$function->getStartLine() && count($node->params)===1) ?? throw new NoRust('not a closure of the model');
    }

    private function fills(array $m, array $statements, string $model): string
    {
        $column = static fn(E $x)=>$x instanceof E\PropertyFetch && $x->var instanceof E\Variable && $x->var->name===$model && $x->name instanceof Node\Identifier ? (string)$x->name : null;
        $missing = function (string $name, bool $null) use ($m): string {
            $field = $m['fields'][$name] ?? throw new NoRust("$name is no column");
            // PHP also turns down what is there and is empty.
            if (!$null && !in_array($field['type'], ['Uuid','Timestamp','Date'], true)) throw new NoRust("whether a {$field['type']} is empty");
            return "draft.get({$m['name']}::".self::ident($field['field']).').'.($field['nullable'] ? 'is_none_or(Option::is_none)' : 'is_none()');
        };
        $rust = '';
        foreach ($statements as $statement) {
            if ($statement instanceof Node\Stmt\Nop) continue;
            if ($statement instanceof T\If_ && !$statement->else && !$statement->elseifs) {
                $test = $statement->cond;
                $name = match (true) {
                    $test instanceof E\Empty_, $test instanceof E\BooleanNot=>$column($test->expr),
                    ($test instanceof E\BinaryOp\Identical || $test instanceof E\BinaryOp\Equal) && $test->right instanceof E\ConstFetch && strtolower((string)$test->right->name)==='null'=>$column($test->left),
                    default=>null,
                } ?? throw new NoRust('a condition');
                $rust .= '        if '.$missing($name, $test instanceof E\BinaryOp)." {\n".preg_replace('/^/m', '    ', rtrim($this->fills($m, $statement->stmts, $model)))."\n        }\n";
                continue;
            }
            $set = $statement instanceof T\Expression ? $statement->expr : null;
            $name = $set instanceof E\Assign || $set instanceof E\AssignOp\Coalesce ? $column($set->var) : null;
            if ($name===null) throw new NoRust('it does more than fill columns');
            if (!isset($m['fields'][$name])) throw new NoRust("$name is no column");
            [$given, $others] = $this->taken($m, $name, $set->expr, []);
            if (is_string($given[1]) && preg_match('/\bfake\b/', $given[1])) throw new NoRust('a random value');
            if ($set instanceof E\AssignOp\Coalesce && $others) throw new NoRust("it sets $name, whose cast writes other columns, only when it has none");
            foreach ([$name=>$given]+$others as $to=>$one) $rust .= '        '.$this->write_($m, $m['fields'][$to], 'draft', $this->exact($m['fields'][$to], ...$one), $set instanceof E\AssignOp\Coalesce)."\n";
        }
        return $rust;
    }

    // draft.set() takes exactly the column's type.
    private function set(array $m, string $column, string $type, mixed $value, ?string $unless): string
    {
        $field = $m['fields'][$column] ?? throw new NoRust("$column is no column");
        if ($type==='const' && !is_scalar($value) && $value!==null && !$value instanceof BackedEnum) throw new NoRust('a default of several values');
        if ($type==='const' && $field['type']==='Json<Value>') $value = is_string($value) ? json_decode($value) : $value;
        $rust = $this->exact($field, $type, $value);
        $target = $m['name'].'::'.self::ident($field['field']);
        return $unless===null ? "        draft.set($target, $rust);\n" : "        if draft.get($target).$unless {\n            draft.set($target, $rust);\n        }\n";
    }

    // A value of exactly the column's type.
    private function exact(array $field, string $type, mixed $value): string
    {
        if (in_array($field['type'], ['PasswordHash','Encrypted<String>','Encrypted<Value>'], true)) throw new NoRust("a {$field['type']}");
        $rust = $this->fit($field, $type, $value);
        if ($rust==='None') return $field['nullable'] ? $rust : throw new NoRust("a null for {$field['column']}, which is never null");
        if ($type==='const' && $field['type']==='String' && !$field['enum']) $rust .= '.to_string()';
        $maybe = $field['nullable'] && ($type[0]==='?' || str_starts_with($type, 'column:?'));
        if ($field['type']==='Json<Value>' && !str_starts_with($type, 'column:')) $rust = $maybe ? "$rust.map(Json)" : "Json($rust)";
        return $field['nullable'] && !$maybe ? "Some($rust)" : $rust;
    }

    private function scope(array $m, string $rust, T\ClassMethod $method): string
    {
        $params = $method->params;
        $query = array_shift($params)?->var->name ?? throw new NoRust('no query');
        $body = $method->stmts ?? [];
        if (count($body)!==1 || !($body[0] instanceof T\Return_ || $body[0] instanceof T\Expression) || !$body[0]->expr) throw new NoRust('more than one statement');
        $types = [];
        foreach ($params as $param) {
            if ($param->default || $param->variadic || $param->type instanceof Node\NullableType) throw new NoRust('an optional parameter');
            $types[$param->var->name] = null;
        }
        $conditions = $this->conditions($m, $body[0]->expr, $query, $types);
        if ($this->led) throw new NoRust('it begins with an or');
        $list = [];
        foreach ($types as $name=>$type) $list[] = self::ident(Str::snake($name)).': '.($type ?? throw new NoRust("the parameter $name fits no column"));
        return '    pub fn '.self::ident($rust).'('.implode(', ', $list).") -> Condition {\n        ".implode("\n            & ", $conditions)."\n    }\n";
    }

    private bool $ored = false;      // whether the last conditions() had an `or` between its own wheres
    private bool $led = false;       // and whether it left out the one that it begins with

    // ->where(...)->whereNull(...) on the query, in order. SQL gives `and` more weight than `or`: a or b and c is a or (b and c).
    private bool $lifted = false;   // whether what conditions() wrote asks for the deleted, at any depth: Eloquent takes the scope off the whole query

    private function conditions(array $m, E $x, string $query, array &$types): array
    {
        $calls = [];
        for (;$x instanceof E\MethodCall;$x=$x->var) array_unshift($calls, $x);
        if (!$x instanceof E\Variable || $x->name!==$query || !$calls) throw new NoRust('it is not a chain of wheres');
        $groups = [[]]; $or = false;
        $add = static function (string $condition) use (&$groups, &$or): void {
            if ($or && $groups!==[[]]) $groups[] = [];
            $groups[array_key_last($groups)][] = $condition;
        };
        foreach ($calls as $call) {
            $name = $call->name instanceof Node\Identifier ? (string)$call->name : throw new NoRust('a dynamic method');
            if ($or=str_starts_with($name, 'orWhere')) $name = lcfirst(substr($name, 2));
            $args = [];
            foreach ($call->args as $arg) {
                if (!$arg instanceof Node\Arg || $arg->unpack || $arg->name) throw new NoRust('an unpacked or named argument');
                $args[] = $arg->value;
            }
            if ($name==='where' && count($args)===1 && ($args[0] instanceof E\Closure || $args[0] instanceof E\ArrowFunction)) {
                $body = $args[0] instanceof E\ArrowFunction ? $args[0]->expr : (count($args[0]->stmts)===1 && $args[0]->stmts[0] instanceof T\Expression || ($args[0]->stmts[0] ?? null) instanceof T\Return_ ? $args[0]->stmts[0]->expr : throw new NoRust('a closure of several statements'));
                $add('('.implode(' & ', $this->conditions($m, $body, $args[0]->params[0]->var->name, $types)).')');
                continue;
            }
            // where(['a'=>1, 'b'=>2]), whereBetween('a', [1, 2]) and whereKey(1).
            $many = null; $any = false;
            if ($name==='where' && count($args)===1 && $args[0] instanceof E\Array_ && !array_filter($args[0]->items, static fn($item)=>!$item?->key)) $many = array_map(static fn($item)=>[new Node\Identifier('where'),[$item->key,$item->value]], $args[0]->items) and $any = $or;
            if ($name==='whereBetween' && count($args)===2 && ($args[1] ?? null) instanceof E\Array_ && count($args[1]->items)===2) $many = [[new Node\Identifier('where'),[$args[0],new S\String_('>='),$args[1]->items[0]->value]],[new Node\Identifier('where'),[$args[0],new S\String_('<='),$args[1]->items[1]->value]]];
            if ($name==='whereKey' && count($args)===1) $many = [[new Node\Identifier('where'),[new S\String_($m['key']),$args[0]]]];
            if ($name==='whereNot' && count($args)===2) $many = [[new Node\Identifier('where'),[$args[0],new S\String_('!='),$args[1]]]];
            if ($name==='onlyTrashed' && $m['soft'] && $this->lifted = true) $many = [[new Node\Identifier('whereNotNull'),[new S\String_($m['soft'])]]];
            if ($many!==null) {
                $all = new E\Variable('query');
                foreach ($many as [$method,$given]) $all = new E\MethodCall($all, $method, array_map(static fn($one)=>new Node\Arg($one), $given));
                // orWhere([...]) gives its `or` to each of them.
                $add('('.implode($any ? ' | ' : ' & ', $this->conditions($m, $all, 'query', $types)).')');
                continue;
            }
            $kind = ['where'=>'Basic','whereNull'=>'Null','whereNotNull'=>'NotNull','whereIn'=>'In','whereNotIn'=>'NotIn'][$name] ?? throw new NoRust("it calls $name()");
            if (count($args)>(['Basic'=>3,'Null'=>1,'NotNull'=>1][$kind] ?? 2)) throw new NoRust("it calls $name() with a boolean or a not");
            // $query->getModel()->qualifyColumn('a') and $query->qualifyColumn('a') are 'a'.
            if (($args[0] ?? null) instanceof E\MethodCall && $args[0]->name instanceof Node\Identifier && (string)$args[0]->name==='qualifyColumn' && count($args[0]->args)===1) $args[0] = $args[0]->args[0]->value;
            $column = $this->constant($args[0] ?? throw new NoRust('no column'));
            if (!is_string($column)) throw new NoRust('a where of several columns');
            $column = self::bare($m, $column);
            $operator = count($args)===3 ? $this->constant($args[1]) : '=';
            // What a query binds has the format of the database, and not that of the model.
            $field = ['fine'=>false]+($m['fields'][$column] ?? throw new NoRust("it filters by $column, which is no column of {$m['table']}"));
            $write = function (E $value) use ($field, &$types): string {
                if ($value instanceof E\Variable && is_string($value->name) && array_key_exists($value->name, $types)) {
                    if ($field['type']==='Json<Value>') throw new NoRust('it compares JSON');
                    $type = $field['type']==='String' ? '&str' : $field['type'];
                    if ($types[$value->name]!==null && $types[$value->name]!==$type) throw new NoRust("the parameter {$value->name} fits two types");
                    $types[$value->name] = $type;
                    return self::ident(Str::snake($value->name));
                }
                if ($value instanceof E\FuncCall && $value->name instanceof Node\Name && class_basename((string)$value->name)==='now' && !$value->args && $field['type']==='Timestamp') return self::nowFor($field);
                if ($this->bound!==null && !$this->quietly($value)) return $this->fit(['nullable'=>false]+$field, ...$this->typed($value, $this->bound));
                return $this->literal($field, $this->constant($value));
            };
            if ($kind==='In' || $kind==='NotIn') {
                $list = $args[1] ?? throw new NoRust('no list');
                $condition = $list instanceof E\Array_ ? $this->condition($m, $kind, $column, '=', array_map(static fn($item)=>$item->value, $list->items), $write)
                    : $this->condition($m, $kind, $column, '=', $this->constant($list));
            } elseif ($kind==='Basic') {
                $value = $args[count($args)-1];
                try { $null = $this->constant($value)===null; } catch (NoRust) { $null = false; }
                // where('uuid', $x) of an $x that may be null asks for the rows without one.
                $may = !$null && $this->label && $this->bound!==null && $operator==='=' && !$this->quietly($value) ? $this->typed($value, $this->bound) : null;
                if ($may && (str_starts_with($may[0], 'column:?') || $may[0][0]==='?') && $field['type']!=='Json<Value>') {
                    $rust = $m['name'].'::'.self::ident($field['field']);
                    $condition = "match {$may[1]} { Some(value) => $rust.eq(".$this->fit(['nullable'=>false]+$field, $may[0][0]==='?' ? substr($may[0], 1) : 'column:'.substr($may[0], 8), 'value')."), None => $rust".($field['nullable'] ? '' : '.expr()').".is_null() }";
                } else $condition = $null ? $this->condition($m, in_array($operator, ['!=','<>'], true) ? 'NotNull' : 'Null', $column, '=', null) : $this->condition($m, $kind, $column, $operator, $value, $write);
            } else $condition = $this->condition($m, $kind, $column, '=', null);
            $add($condition);
        }
        $this->led = str_starts_with((string)$calls[0]->name, 'orWhere');
        $this->ored = count($groups)>1;
        return $this->ored ? ['('.implode(' | ', array_map(static fn($all)=>count($all)>1 ? '('.implode(' & ', $all).')' : $all[0], $groups)).')'] : $groups[0];
    }

    private function constant(E $x): mixed
    {
        try {
            return $this->constants->evaluateDirectly($x);
        } catch (NoRust $e) {
            throw $e;
        } catch (Throwable $e) {
            throw new NoRust('it needs PHP: '.strtok($e->getMessage(), "\n"));
        }
    }

    // --- Factories ----------------------------------------------------------

    // What a body of a factory leaves in these is not for another one, which may begin in the middle of it.
    private function bounded(Closure $write): mixed
    {
        $kept = [$this->self, $this->async, $this->eager, $this->siblings, $this->shared, $this->bound, $this->known, $this->needs, $this->gone, $this->from, $this->ended, $this->fixed, $this->plain, $this->unguarded, $this->derived, $this->outer, $this->taken, $this->within, $this->besides, $this->unseen, $this->leans, $this->touched, $this->left, $this->also, $this->rank, $this->twice];
        $this->gone = $this->from = $this->ended = $this->fixed = $this->plain = $this->derived = $this->outer = $this->taken = $this->besides = $this->unseen = $this->touched = $this->also = $this->rank = $this->twice = []; $this->left = false; $this->leans = null; $this->within = null; $this->unguarded = false;
        try {
            return $write();
        } finally {
            [$this->self, $this->async, $this->eager, $this->siblings, $this->shared, $this->bound, $this->known, $this->needs, $this->gone, $this->from, $this->ended, $this->fixed, $this->plain, $this->unguarded, $this->derived, $this->outer, $this->taken, $this->within, $this->besides, $this->unseen, $this->leans, $this->touched, $this->left, $this->also, $this->rank, $this->twice] = $kept;
        }
    }

    private array $defined = [];     // class => whether its definition is done, or is still being written

    // The definition of a factory, once: its states, which the definition of another may ask for, compute columns again as it does.
    private function defined(string $class): void
    {
        if (isset($this->defined[$class])) return;
        $this->defined[$class] = false;
        $this->bounded(fn()=>$this->definition($class));
        $this->defined[$class] = true;
    }

    // $issue = Issue::factory()->create(); of a definition, whose columns take what they need of that one row.
    private function rows(array &$body, array &$scope): array
    {
        $lines = ''; $names = $needs = []; $changed = self::changes($body, []);
        foreach ($body as $at=>$statement) {
            $set = $statement instanceof T\Expression && $statement->expr instanceof E\Assign ? $statement->expr : null; $on = $set?->expr;
            if (!$on instanceof E\MethodCall || !$on->name instanceof Node\Identifier || !in_array((string)$on->name, ['create','createOne'], true) || !$set->var instanceof E\Variable || !is_string($name=$set->var->name) || isset($changed[$name])) continue;
            for ($from = $on; $from instanceof E\MethodCall; $from = $from->var);
            if (!$from instanceof E\StaticCall || !$from->name instanceof Node\Identifier || (string)$from->name!=='factory') continue;
            [$async, $kept] = [$this->async, $this->needs]; [$this->async, $this->needs] = [true, []];
            try {
                [$type, $value] = $this->typed($on, $scope);
                if (!str_starts_with($type, 'model:')) continue;
                $needs = [...$needs,...$this->needs];
            } finally { [$this->async, $this->needs] = [$async, $kept]; }
            $local = $this->local($name, $scope); $names[] = $name;
            $lines .= "let $local = { {$this->clones($value, $scope)}crate::fake::row(async move { Ok($value) }) }; ";
            $scope[$name] = [$type,"$local.so_far().await?"];
            unset($body[$at]);
        }
        $body = array_values($body);
        return [$lines, $names, $needs];
    }

    private function definition(string $class): void
    {
        $m = &$this->models[$class];
        $methods = $this->making($class);
        $this->self = $this->makers[$class];
        $this->unguarded = true;
        try {
            $body = $methods['definition']->stmts ?? throw new NoRust('no definition');
            $scope = [];
            [$made, $rows, $made_needs] = $this->rows($body, $scope);
            $lines = '        '.$made.$this->statements(array_splice($body, 0, -1), $scope, 'definition', $early)."\n";
            foreach ($rows as $row) $this->skip($class, 'difference', $row, "the definition makes the row \$$row even when a test gives the columns that use it, and in Rust only when one does");
            if ($early) throw new NoRust('a definition with several returns');
            $array = ($body[0] ?? null) instanceof T\Return_ ? $this->whole($body[0]->expr, $this->makers[$class]) : null;
            if (!$array instanceof E\Array_) throw new NoRust('the definition returns no array');
            [$this->siblings, $this->shared, $this->needs, $this->async, $this->eager, $this->derived, $this->leans] = [[], [], [], false, false, [], []];
            try { [$columns, $needs, $more] = $this->attributes($m, $array, $scope); $shared = $this->shared; } finally { $this->siblings = null; }
            $lines .= $more; $needs = [...$needs,...$made_needs];
            $m['read'] = array_values(array_intersect($this->readings($methods), array_keys($columns)));
            $lines .= $this->share($m, $columns, array_values(array_unique([...array_keys($shared),...$m['read']]))).$this->leave($m, $m['read'], 'begin');
            $m['derived'] = $this->derived; $m['wrote'] = array_diff_key($this->besides, $this->rank); $m['gives'] = $this->definedOrder($columns); $m['leans'] = array_map(array_keys(...), $this->leans);
            foreach ($m['leans'] as $column=>$reads) $this->skip($class, 'difference', $column, "its cast reads what the definition gives to ".implode(' and ', $reads).': whoever gives '.(count($reads)>1 ? 'one of them' : 'it').' gives this one too');
            foreach (array_keys($m['derived']) as $column) $lines .= 'crate::fake::anew('.quote("{$m['name']}.$column").'); ';
            // PHP leaves a column that the definition does not give to the test, or to the database's error.
            $rest = false;
            foreach ($m['fields'] as $name=>$field) if (!$field['nullable'] && !$field['default'] && $name!==$m['key'] && !isset($columns[$name]) && !in_array($name, ['created_at','updated_at'], true)) $rest = true;
        } catch (Throwable $e) {
            $this->skip($class, 'factory', $class, self::why($e));
            return;
        } finally {
            $this->unguarded = false;
        }
        $rust = "    fn definition(fake: &mut Faker) -> impl IntoCreate<{$m['name']}> {\n        let _ = &fake;\n$lines        create!({$m['name']} {\n";
        foreach ($columns as [$field,$value]) $rust .= "            $field: $value,\n";
        $m['factory'] = ['definition'=>[$rust.'/*MARKS*/'.($rest ? "            ..\n" : '')."        })\n    }\n", $needs],'states'=>[],'withs'=>[]];
        [$m['factory']['withs'], $more] = $this->withs($m, array_map(Str::snake(...), array_keys($methods)));
        $m['factory']['definition'][1] = [...$needs,...$more];
    }

    private function factory(string $class): void
    {
        $m = &$this->models[$class];
        if (!isset($this->makers[$class])) return;
        $this->defined($class);
        if (!isset($m['factory'])) return;
        $this->self = $this->makers[$class];
        $methods = $this->making($class);
        foreach ($methods as $state=>$method) {
            if ($state==='definition' || !$method->isPublic()) continue;
            if ($state==='configure') { $this->bounded(function () use (&$m, $method): void { $this->configured($m, $method); }); continue; }
            $found = $this->translated($class, $state);
            if (is_string($found)) $this->skip($class, 'state', $state, $found);
        }
        foreach ($this->states[$class] ?? [] as $state=>$found) if (is_array($found)) $m['factory']['states'][$state] = $found;
    }

    // Whether a row has something else for a column than what the arrays of a factory gave it. A mutator runs later, with the write.
    private function recasts(array $m, string $name): bool
    {
        // The cast of another column that is given writes it, and PHP doesn't say that this one is set after that.
        foreach (array_keys($m['fields']) as $one) if ($one!==$name && in_array($name, $this->spills($m, $one), true) && (isset($this->rank[$one]) || in_array($one, $m['gives'] ?? [], true)) && $this->overtakes($m, $name, $one)!==true) return true;
        if ($this->rewrites($m, $name)) return true;
        $field = $m['fields'][$name]; $class = explode(':', (string)($m['model']->getCasts()[$name] ?? ''))[0];
        if (ucfirst($class)!==$class || !class_exists($class) || str_starts_with($class, 'Illuminate\\') || $field['enum'] || $this->mutates($m, $name)) return false;
        // What it leaves may change with the row.
        if ($this->reading($m, $name)!==[]) return true;
        $values = self::samples($field);
        foreach ($this->making($m['class']) as $method) foreach ((new NodeFinder)->findInstanceOf($method->stmts ?? [], Node\ArrayItem::class) as $item) if ($item->key && ($this->quietly($item->key)[0] ?? null)===$name) array_push($values, ...$this->quietly($item->value));
        $same = 0;
        foreach ($values as $value) {
            // One that it doesn't take is one that nothing gives.
            try { $row = $m['model']->newInstance(); $row->$name = $value; $stored = $row->getAttributes()[$name] ?? null; } catch (Throwable) { continue; }
            if ($field['type']==='Json<Value>' && is_string($stored) && !is_string($value)) $stored = json_decode($stored, true);
            if (is_bool($value) || is_bool($stored) ? (bool)$value!==(bool)$stored : (is_scalar($value) && is_scalar($stored) ? (string)$value!==(string)$stored : $value!==$stored)) return true;
            $same++;
        }
        return !$same;
    }

    // The columns that the states of a factory read from what was given before them.
    private function readings(array $methods): array
    {
        $found = [];
        foreach ($methods as $name=>$method) foreach ($name==='definition' ? [] : (new NodeFinder)->find($method->stmts ?? [], static fn(Node $node)=>($node instanceof E\Closure || $node instanceof E\ArrowFunction) && $node->params && (!$node->params[0]->type || $node->params[0]->type instanceof Node\Identifier && (string)$node->params[0]->type==='array')) as $closure)
            foreach ((new NodeFinder)->find($closure instanceof E\ArrowFunction ? [$closure->expr] : $closure->stmts, static fn(Node $node)=>$node instanceof E\ArrayDimFetch && $node->var instanceof E\Variable && $node->var->name===$closure->params[0]->var->name && $node->dim instanceof S\String_) as $read) $found[$read->dim->value] = true;
        return array_keys($found);
    }

    // Keeps the values of some columns where the states that come after find them.
    private function leave(array $m, array $names, string $how = 'leave'): string
    {
        return implode('', array_map(static fn($name)=>"crate::fake::$how(".quote("{$m['name']}.$name").", &{$name}_kept); ", $names));
    }

    // [...parent::definition(), ...] and array_merge(parent::definition(), [...]) as one array.
    private function whole(E $x, string $factory): ?E
    {
        if ($x instanceof E\StaticCall && $x->class instanceof Node\Name && strtolower((string)$x->class)==='parent' && (string)$x->name==='definition') {
            $parent = get_parent_class($factory) ?: '';
            $body = $this->mine($parent) ? $this->methods($parent)['definition']->stmts ?? [] : [];
            return count($body)===1 && $body[0] instanceof T\Return_ ? $this->whole($body[0]->expr, (new ReflectionMethod($parent, 'definition'))->getDeclaringClass()->name) : throw new NoRust('the definition of its parent is more than an array');
        }
        $parts = $x instanceof E\Array_ ? null : ($x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array(class_basename((string)$x->name), ['array_merge','array_replace'], true) ? array_map(static fn($arg)=>$arg->value, $x->args) : null);
        if ($parts!==null) return $this->whole(new E\Array_(array_map(static fn($one)=>new Node\ArrayItem($one, null, false, [], true), $parts)), $factory);
        if (!$x instanceof E\Array_) return $x;
        $items = []; $flat = false;
        foreach ($x->items as $item) {
            $inner = $item?->unpack ? $this->whole($item->value, $factory) : null;
            if ($inner instanceof E\Array_) { array_push($items, ...$inner->items); $flat = true; } else $items[] = $item;
        }
        // The last one of a key is the one that counts, in the place of the first. One that uses a local may need what is between them.
        $last = [];
        foreach ($items as $at=>$item) if ($item?->key && ($key=$this->quietly($item->key))) {
            if (isset($last[$key[0]])) {
                if ($this->hasEffects([$items[$last[$key[0]]]->value], $factory)) throw new NoRust("it gives {$key[0]} twice, and the first value does something else too");
                if ((new NodeFinder)->findFirstInstanceOf($item->value, E\Variable::class)) { unset($items[$last[$key[0]]]); $items[$at] = $item = clone $item; $item->setAttribute('again', true); }
                else { $items[$last[$key[0]]] = $item; unset($items[$at]); continue; }
            }
            $last[$key[0]] = $at;
        }
        return !$flat && count($items)===count($x->items) ? $x : new E\Array_(array_values($items));
    }

    // The columns of a definition in the order in which PHP has them. What only a cast wrote is there from that cast on.
    private function definedOrder(array $columns): array
    {
        $places = array_intersect_key($this->rank, $columns);
        foreach (array_diff_key($columns, $places) as $one=>$_) $places[$one] = isset($this->besides[$one]) ? ($places[$this->besides[$one]] ?? INF)+0.5 : INF;
        asort($places);
        return array_keys($places);
    }

    private array $givers = [];
    private array $spills = [];

    // The calls of the chain on $this that a method of a factory returns: a state is nothing else.
    private function chain(?T\ClassMethod $method): array
    {
        $last = array_last($method->stmts ?? []); $calls = [];
        for ($x=$last instanceof T\Return_ ? $last->expr : null;$x instanceof E\MethodCall;$x=$x->var) array_unshift($calls, $x);
        return $x instanceof E\Variable && $x->name==='this' ? $calls : [];
    }

    // What each state([...]) of a method gives to a row: [[column, ...], ...], in their order.
    private function arrays(string $class, T\ClassMethod $method): array
    {
        $found = [];
        foreach ($this->chain($method) as $call) if ($call->name instanceof Node\Identifier && (string)$call->name==='state') {
            $array = $call->args[0]->value ?? null;
            if ($array instanceof E\ArrowFunction) $array = $array->expr;
            elseif ($array instanceof E\Closure) $array = ($last=array_last($array->stmts)) instanceof T\Return_ ? $last->expr : null;
            if ($array instanceof E\Array_ && $names=array_intersect($this->laid($array, $this->makers[$class]), array_keys($this->models[$class]['fields']))) $found[] = array_values(array_unique($names));
        }
        return $found;
    }

    // What the state([...]) of these calls of a chain give, and those of the states that they are.
    private function yielded(string $class, array $calls): array
    {
        $found = [];
        foreach ($calls as $call) {
            $methods = (string)$call->name==='state' ? [new T\ClassMethod('state', ['stmts'=>[new T\Return_(new E\MethodCall(new E\Variable('this'), 'state', $call->args))]])] : $this->lineage($class, (string)$call->name);
            foreach ($methods as $method) array_push($found, ...array_merge(...$this->arrays($class, $method)));
        }
        return $found;
    }

    // The keys that the for() of a state give, and those of the states that it calls.
    private function fathers(string $class, E\MethodCall $state): array
    {
        $found = [];
        foreach ($state->name instanceof Node\Identifier ? $this->lineage($class, (string)$state->name) : [] as $method) foreach ($this->chain($method) as $call)
            if ($call->name instanceof Node\Identifier && (string)$call->name==='for' && isset($call->args[1])) foreach ($this->models[$class]['relations'] as $relation)
                if (isset($relation['foreign']) && $relation['name']===$this->constant($call->args[1]->value)) $found[] = $relation['foreign'];
        return $found;
    }

    // Those of all the methods of a factory, apart from its definition.
    private function givers(string $class): array
    {
        return $this->givers[$class] ??= array_merge(...array_values(array_map(fn($method)=>$this->arrays($class, $method), array_diff_key($this->making($class), ['definition'=>true]))));
    }

    // A state and the ones that it calls.
    private function lineage(string $class, string $state, array &$found = []): array
    {
        $method = $this->making($class)[$state] ?? null;
        if (!$method || isset($found[$state])) return $found;
        $found[$state] = $method;
        foreach ($this->chain($method) as $call) if ($call->name instanceof Node\Identifier) $this->lineage($class, (string)$call->name, $found);
        return $found;
    }

    // The other columns that the cast of one writes: it returns them by their names.
    private function spills(array $m, string $name): array
    {
        return $this->spills[$m['class']][$name] ??= (function () use ($m, $name): array {
            $class = explode(':', (string)($m['model']->getCasts()[$name] ?? ''))[0];
            if (ucfirst($class)!==$class || !class_exists($class) || str_starts_with($class, 'Illuminate\\')) return [];
            try {
                $set = new ReflectionMethod((new ReflectionMethod(Model::class, 'resolveCasterClass'))->invoke($m['model'], $name), 'set');
                $node = (new NodeFinder)->findFirst($this->tree((string)$set->getFileName()), static fn(Node $one): bool => $one instanceof T\ClassMethod && (string)$one->name==='set' && $one->getEndLine()===$set->getEndLine());
            } catch (Throwable) { return []; }
            // Only what set() returns: the keys inside of a value of it are no columns.
            $found = $seen = []; $sets = (new NodeFinder)->findInstanceOf($node->stmts ?? [], E\Assign::class);
            $add = static function (?Node $key) use (&$found, $m): void { if ($key instanceof S\String_ && isset($m['fields'][$key->value])) $found[$key->value] = true; };
            $keys = static function (?Node $x) use (&$keys, &$seen, $add, $sets): void {
                if ($x instanceof E\Array_) foreach ($x->items as $item) $item?->unpack ? $keys($item->value) : $add($item?->key);
                elseif ($x instanceof E\Ternary) { $keys($x->if); $keys($x->else); }
                elseif ($x instanceof E\BinaryOp\Coalesce || $x instanceof E\BinaryOp\Plus) { $keys($x->left); $keys($x->right); }
                elseif ($x instanceof E\Match_) foreach ($x->arms as $arm) $keys($arm->body);
                elseif ($x instanceof E\Assign) $keys($x->expr);
                elseif ($x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array(class_basename((string)$x->name), ['array_merge','array_replace','array_filter'], true)) foreach ($x->args as $arg) $keys($arg->value);
                elseif ($x instanceof E\Variable && is_string($x->name) && !isset($seen[$x->name])) {
                    $seen[$x->name] = true;
                    foreach ($sets as $set) if ($set->var instanceof E\Variable && $set->var->name===$x->name) $keys($set->expr);
                    elseif ($set->var instanceof E\ArrayDimFetch && $set->var->var instanceof E\Variable && $set->var->var->name===$x->name) $add($set->var->dim);
                }
            };
            $inner = [];
            foreach ((new NodeFinder)->findInstanceOf($node->stmts ?? [], E\Closure::class) as $closure) foreach ((new NodeFinder)->findInstanceOf($closure->stmts, T\Return_::class) as $return) $inner[$return->getStartFilePos()] = true;
            foreach ((new NodeFinder)->findInstanceOf($node->stmts ?? [], T\Return_::class) as $return) if (!isset($inner[$return->getStartFilePos()])) $keys($return->expr);
            return array_keys(array_diff_key($found, [$name=>true]));
        })();
    }

    // Whether PHP sets $one after $other. Null: this array doesn't say it.
    private function overtakes(array $m, string $one, string $other): ?bool
    {
        // What only the cast of another one writes is not given.
        $place = array_diff_key(array_flip($m['gives'] ?? []), $m['wrote'] ?? []);
        return match (true) {
            isset($place[$one], $place[$other])=>$place[$one]>$place[$other], isset($place[$one])=>false, isset($place[$other])=>true,
            isset($this->rank[$one], $this->rank[$other])=>$this->rank[$one]>$this->rank[$other], default=>null,
        };
    }

    // The columns that the cast of $name finds in a row of a factory. PHP merges the definition, the states and what create() is given before
    // it sets any, and each keeps the place where it was first given: a column that comes after is not there yet.
    private function before(string $class, string $name, array $here): array
    {
        $m = $this->models[$class]; $reads = $this->reading($m, $name);
        if ($reads===[]) return [];
        $reads ??= array_diff(array_keys($m['fields']), [$name]);
        if (!isset($m['gives'])) return $reads;
        $place = array_flip($m['gives']); $givers = array_flip(array_merge(...$this->givers($class)));
        return array_values(array_filter($reads, fn(string $one): bool => match (true) {
            isset($place[$one])=>$place[$one]<($place[$name] ?? INF),
            isset($place[$name])=>false,
            isset($this->rank[$one], $this->rank[$name])=>$this->rank[$one]<$this->rank[$name],
            default=>array_key_exists($one, $here) || isset($givers[$one]),
        }));
    }

    // A state, or create(), gives these columns. The cast of a column runs once in PHP, with what all of them gave: here it runs with
    // what this one gives, so who gives a column gives the ones that go with it.
    private function leaning(string $class, array $columns): void
    {
        $m = $this->models[$class]; $givers = $this->givers($class); $all = $columns+array_flip($m['gives'] ?? array_keys($m['fields']))+array_flip(array_merge(...$givers));
        $own = $this->rank ? array_intersect_key($columns, $this->rank) : $columns; $told = $own+array_diff_key(array_flip($m['gives'] ?? []), $m['wrote'] ?? [])+array_flip(array_merge(...$givers));
        foreach (array_keys(array_intersect_key($all, $m['fields'])) as $name) {
            // Its cast writes another column, which PHP sets before or after it: the last one stays.
            foreach ($this->spills($m, (string)$name) as $other) if (isset($told[$other]) && (isset($own[$name]) || isset($own[$other]))) {
                $after = $this->overtakes($m, $other, (string)$name);
                if ($after===null || $after!==(isset($own[$name], $own[$other]) ? ($this->rank[$other] ?? -1)>($this->rank[$name] ?? -1) : isset($own[$other]))) throw new NoRust('it gives '.(isset($own[$other]) ? $other : $name).", and the cast of $name writes $other");
            }
            $reads = $this->reading($m, (string)$name);
            if ($reads===[] || $reads===null && ($this->regardless[$m['class']][(string)$name] ?? false)) continue;
            $how = $reads===null ? 'may read' : 'reads'; $before = $this->before($class, (string)$name, $columns);
            // What a cast wrote is what this one finds: a state that gives that column gives it after.
            if ($first=array_intersect($before, array_keys($m['wrote'] ?? []))) {
                if (isset($columns[$name])) throw new NoRust("it gives $name, whose cast $how ".current($first).', which another cast writes before');
                $before = array_diff($before, $first);
            }
            // What the cast of another column writes is set with that one, wherever it is.
            if (!isset($columns[$name]) && $found=array_intersect([...$before,...array_intersect(array_keys($this->besides), $reads ?? array_keys($m['fields']))], array_keys($columns))) throw new NoRust('it gives '.current($found).", which the cast of $name $how");
            if (!isset($columns[$name])) continue;
            if ($lacks=array_diff($before, array_keys($columns))) throw new NoRust("it gives $name, whose cast $how ".current($lacks).', which is not given beside it');
            // Neither is in the definition: the first that gives them says their order, and all have to say the same.
            $tied = array_diff(array_intersect($reads ?? array_keys($m['fields']), array_keys($columns)), [$name], $m['gives'] ?? []);
            if ($tied && !in_array($name, $m['gives'] ?? [], true)) {
                $order = array_values(array_intersect(array_keys($this->rank), $these=[$name,...$tied]));
                foreach ($givers as $gives) if (($one=array_values(array_intersect($gives, $these))) && $one!==$order) throw new NoRust("it gives $name, whose cast $how ".current($tied).', and another state gives '.current($one));
            }
        }
    }

    private array $rank = [];        // the columns of the array that is being written => their place in it
    private array $twice = [];       // the ones that it gives more than once

    // The place of each column of an array, with those of the arrays that it unpacks. PHP keeps the place of the first and the value of the last.
    private function ranked(E\Array_ $x): void
    {
        [$this->rank, $this->twice] = [[], []];
        foreach ($this->laid($x) as $name) if (isset($this->rank[$name])) $this->twice[$name] = true; else $this->rank[$name] = count($this->rank);
    }

    private function laid(E\Array_ $x, ?string $of = null, array $inside = []): array
    {
        $names = [];
        foreach ($x->items as $item) {
            if ($item?->unpack) {
                $call = $item->value; $name = ($call instanceof E\MethodCall || $call instanceof E\StaticCall) && $call->name instanceof Node\Identifier ? (string)$call->name : '';
                if ($name==='' || isset($inside[$name]) || !method_exists($of ??= $this->self, $name)) continue;
                $last = array_last($this->parse((new ReflectionMethod($of, $name))->getFileName())[$name]->stmts ?? []);
                if ($last instanceof T\Return_ && $last->expr instanceof E\Array_) $names = [...$names,...$this->laid($last->expr, $of, $inside+[$name=>true])];
            } elseif ($item?->key && is_string($name=$this->quietly($item->key)[0] ?? null)) array_push($names, $name, ...($item->getAttribute('again') ? [$name] : []));
        }
        return $names;
    }

    // What the row has before each column is set, to run the casts with it.
    private function seen(array $field, string $name, E $x): void
    {
        if (($known=$this->quietly($x)) && ($known[0]===null || is_scalar($known[0]) || $known[0] instanceof BackedEnum) && $field['type']!=='Json<Value>') { $this->plain[$name] = $known[0]; unset($this->unseen[$name]); }
        else { unset($this->plain[$name]); $this->unseen[$name] = true; }
    }

    private function ahead(E\Array_ $x): void
    {
        $fields = $this->models[$this->within]['fields'];
        foreach ($x->items as $item) if ($item?->key && is_string($name=$this->quietly($item->key)[0] ?? null) && isset($fields[$name])) $this->seen($fields[$name], $name, $item->value);
    }

    // A column that the cast of another one wrote.
    private function written(array $m, string $name, mixed $value, string $by): void
    {
        $this->besides[$name] ??= $by;
        if ($this->within===null && is_scalar($value) && !isset($m['model']->getCasts()[$name]) && !$this->mutates($m, $name)) { $this->plain[$name] = $value; unset($this->unseen[$name]); }
        else { unset($this->plain[$name]); $this->unseen[$name] = true; }
    }

    // The columns that are computed from the ones that change here: they are computed again.
    private function again(array &$m, array &$columns): string
    {
        $lines = '';
        foreach ($m['derived'] ?? [] as $column=>[$php,$reads]) {
            if (isset($columns[$column]) || !array_intersect($reads, array_keys($columns)) || array_diff($reads, array_keys($columns))) continue;
            [$this->siblings, $this->shared] = [array_intersect_key($m['fields'], $columns), []];
            try {
                $value = $this->later($m, $m['fields'][$column], $php, [], $columns);
                $lines .= $this->share($m, $columns, $reads);
                $columns[$column] = [self::ident($m['fields'][$column]['field']), $value];
            } finally {
                [$this->siblings, $this->shared] = [null, []];
            }
        }
        return $lines;
    }

    // The row of a state with what it $gives, and with what is computed from that, unless a state before it gave that one.
    private function row(array $m, array $columns, array $gives): string
    {
        $row = 'row'; $rest = '';
        foreach ($columns as $column=>[$field,$value]) {
            if ($value==='None') $value = 'None::<'.$m['fields'][$column]['type'].'>';
            if (isset($gives[$column])) $row .= "\n                    .$field($value)";
            else $rest .= "let row = if crate::fake::gave(".quote("{$m['name']}.$column").") { row } else { row.$field($value) };\n                ";
        }
        return $rest==='' ? $row : "let row = $row;\n                {$rest}row";
    }

    // with_subscription_id(...): the column and what the definition computes from it alone.
    private function withs(array &$m, array $states): array
    {
        $made = $needs = [];
        foreach (array_unique(array_merge(...array_map(static fn($one)=>count($one[1])===1 ? array_values($one[1]) : [], array_values($m['derived'])))) as $column) {
            $field = $m['fields'][$column]; $name = "with_$column";
            if (in_array($name, $states, true)) continue;
            $columns = [$column=>[self::ident($field['field']),'value.clone()']];
            $this->needs = [];
            try { $lines = $this->again($m, $columns); } catch (NoRust) { continue; }
            $needs = [...$needs,...$this->needs];
            $also = array_diff(array_keys($columns), [$column]);
            if (!$also) continue;
            $type = $field['nullable'] ? "Option<{$field['type']}>" : $field['type'];
            $made[$column] = "\n    /// Gives `$column`, and computes `".implode('`, `', $also)."` from it.\n    pub fn $name(self, value: impl Into<$type>) -> Self {\n        let value: $type = value.into();\n        self.state(move |row, fake| {\n                let _ = &fake;\n                $lines\n                ".$this->row($m, $columns, [$column=>true])."\n            })\n    }\n";
        }
        $this->needs = [];
        return [$made, $needs];
    }

    // The marks of created(): a column that others are computed from goes through its with_.
    private function placed(string $rust): string
    {
        do $rust = preg_replace_callback('~/\*<(\d+):([^:]+):(\w+)\*/(.*?)/\*\[\1\*/(\.[\w#]+\()(.*?)\)/\*\]\1\*/~s', fn($m)=>isset($this->models[$m[2]]['factory']['withs'][$m[3]]) ? ".with_{$m[3]}({$m[6]}){$m[4]}" : "{$m[4]}{$m[5]}{$m[6]})", $rust, -1, $count); while ($count);
        return $rust;
    }

    // A state of a factory, translated once: other states ask whether it waits for the database.
    private array $called = [];      // class => state => whether the calls that are written wait for it

    private function translated(string $class, string $state): array|string
    {
        if (isset($this->states[$class][$state])) return $this->states[$class][$state];
        $method = $this->making($class)[$state] ?? null;
        if (!$method) return $this->states[$class][$state] = 'no such state';
        $this->states[$class][$state] = 'it calls itself';
        $this->defined($class);
        $found = null; $why = '';
        foreach ([false,true] as $waits) {
            try {
                $found = $this->bounded(function () use ($class, $state, $method, $waits): array {
                    [$this->self, $this->async, $this->eager, $this->siblings, $this->shared, $this->bound, $this->needs, $this->unguarded, $this->within] = [$this->makers[$class], $waits, false, null, [], null, [], null, $class];
                    return $this->state($this->models[$class], $state, $method, $waits);
                });
                break;
            } catch (Throwable $e) {
                // The second time it goes further, or stops at the same place.
                $why = self::why($e);
            }
        }
        $found ??= $why;
        // Who asked for it while it was not known wrote its call already.
        if ($this->defined[$class] && is_array($found) && isset($this->called[$class][$state]) && $this->called[$class][$state]!==$found[2]) $found = 'it waits for the database, and a definition that it asks for asks for it';
        // The definition asks for another factory that asks for this state: what it computes is not known yet, so it is written again.
        if ($this->defined[$class]) $this->states[$class][$state] = $found; else unset($this->states[$class][$state]);
        return $found;
    }

    // A state is one chain on $this: state([...]) and other states of the factory. PHP's default arguments
    // go to its documentation, as Rust has none.
    private function state(array &$m, string $state, T\ClassMethod $method, bool $waits): array
    {
        $body = $method->stmts ?? [];
        $last = array_pop($body);
        if (!$last instanceof T\Return_ || !$last->expr) throw new NoRust('it does not end in a chain of states');
        $needs = [];
        [$scope, $params, $owned, $defaults] = $this->parameters($method->params, $method->stmts ?? []);
        $this->taken = ['row','fake']; $this->touched = [];
        foreach ($this->making($m['class']) as $one) foreach (self::writes($one->stmts ?? []) as [$closure, $_, $own]) if ($own) $this->touched[$closure->getStartFilePos()] = true;
        if (array_intersect(array_map(static fn($param)=>$param->var->name, $method->params), $this->taken)) throw new NoRust('a parameter called $row or $fake');
        $calls = [];
        for ($x=$last->expr;$x instanceof E\MethodCall;$x=$x->var) array_unshift($calls, $x);
        if (!$x instanceof E\Variable || $x->name!=='this' || !$calls) throw new NoRust('it is not a chain of states');
        $given = $scope !== [];
        // Its statements: before the chain, or inside its only state([...]) when Faker is there.
        $before = $this->statements($body, $scope, $state, $early); $inside = '';
        if ($early) throw new NoRust('a state with several returns');
        if (preg_match('/\bfake\b/', $before)) {
            if (count(array_filter($calls, static fn($call)=>(string)$call->name==='state'))!==1) throw new NoRust('random values that several states share');
            [$before, $inside] = ['', $before];
        }
        // PHP gives the keys of for() before every state, whatever their order.
        $fors = $yields = $after = $moved = [];
        foreach ($calls as $at=>$call) {
            $parent = count($call->args)===2 && $call->args[0]->value instanceof E\Variable ? $call->args[0]->value : null;
            if (!$call->name instanceof Node\Identifier || (string)$call->name!=='for' || !$parent || !str_starts_with($scope[$parent->name][0] ?? '', 'model:')) continue;
            foreach ($m['relations'] as $relation) if ($relation['name']===$this->constant($call->args[1]->value) && isset($relation['foreign'])) {
                if ($inside!=='' && !array_any($method->params, static fn($param)=>$param->var->name===$parent->name)) throw new NoRust('random values that several states share');
                $key = $relation['foreign']; $others = $this->making($m['class']); unset($others[$state]);
                if (in_array($key, [...array_merge(...$this->givers($m['class'])),...$this->readings($others)], true)) $yields[$key] = true;
                // What reads the key has to see this one: it is a column that a state gives. A key that is computed itself stops being.
                $read = isset($m['derived'][$key]) || in_array($key, array_merge($m['read'] ?? [], ...array_column($m['derived'] ?? [], 1)), true);
                $one = $read ? new E\MethodCall(new E\Variable('this'), 'state', [new Node\Arg(new E\Array_([new Node\ArrayItem(new E\PropertyFetch($parent, $relation['owner']), new S\String_($key))]))], ['for'=>true]) : $call;
                // Another state of the chain has a for() of its own: the last one wins, so this one goes after it.
                $place = array_find_key(array_reverse(array_slice($calls, 0, $at, true), true), fn($other)=>in_array($key, $this->fathers($m['class'], $other), true));
                if ($place===null) $fors[] = $one;
                else {
                    if (in_array($key, $this->yielded($m['class'], array_slice($calls, 0, $at)), true) || in_array($key, $this->readings($this->lineage($m['class'], (string)$calls[$place]->name)), true)) throw new NoRust("for() gives $key, and a state before it has a for() too and gives or reads it");
                    $after[$place][] = $one;
                }
                $moved[$at] = true;
                break;
            }
        }
        $rest = [];
        foreach ($calls as $at=>$call) array_push($rest, ...(isset($moved[$at]) ? [] : [$call]), ...($after[$at] ?? []));
        $calls = [...$fors,...$rest];
        if ($before!=='') $owned .= "        $before\n";
        $chain = ''; $stale = false; $links = [];
        foreach ($calls as $at=>$call) {
            $links[] = strlen($chain);
            $name = $call->name instanceof Node\Identifier ? (string)$call->name : throw new NoRust('a dynamic method');
            if ($name==='afterCreating') {
                $chain .= $this->callback($m, $call->args[0]->value, $scope, $stale);
                $needs = [...$needs,...$this->needs]; $this->needs = [];
                continue;
            }
            if ($name==='recycle' && count($call->args)===1 && $call->args[0]->value instanceof E\Variable && str_starts_with($scope[$call->args[0]->value->name][0] ?? '', 'model:')) {
                $chain .= "\n            .recycle(&".preg_replace('/\.clone\(\)$/', '', $scope[$call->args[0]->value->name][1]).')';
                continue;
            }
            if ($name==='for' && count($call->args)===2 && $call->args[0]->value instanceof E\Variable && str_starts_with($scope[$call->args[0]->value->name][0] ?? '', 'model:')) {
                foreach ($m['relations'] as $relation) if ($relation['name']===$this->constant($call->args[1]->value) && isset($relation['foreign'])) {
                    $this->rank = []; $this->leaning($m['class'], [$relation['foreign']=>true]);
                    $chain .= "\n            .state(move |row, _| row.".self::ident($relation['field']).'(&'.preg_replace('/\.clone\(\)$/', '', $scope[$call->args[0]->value->name][1]).'))';
                    continue 2;
                }
            }
            if ($name!=='state') {
                [$written, $need] = $this->stated($m['class'], $call, $scope);
                $chain .= "\n            $written"; $needs[] = $need;
                continue;
            }
            $array = count($call->args)===1 ? $call->args[0]->value : throw new NoRust('state() without its array');
            $given_ = null;
            if (($array instanceof E\ArrowFunction || $array instanceof E\Closure) && $this->reads($array)) {
                // fn (array $attributes) => ['ends_at'=>$attributes['starts_at']...]: what the definition and the states before it gave.
                $given_ = $array->params[0]->var->name;
                $body_ = $array instanceof E\ArrowFunction ? [new T\Return_($array->expr)] : $array->stmts;
                $reads = (new NodeFinder)->find($body_, static fn(Node $node)=>$node instanceof E\Variable && $node->name===$given_);
                $dims = (new NodeFinder)->find($body_, static fn(Node $node)=>$node instanceof E\ArrayDimFetch && $node->dim && $node->var instanceof E\Variable && $node->var->name===$given_);
                if (count($reads)!==count($dims) || isset($array->params[1]) && (new NodeFinder)->findFirst($body_, static fn(Node $node)=>$node instanceof E\Variable && $node->name===$array->params[1]->var->name)) throw new NoRust('it reads all the attributes');
                $end = array_pop($body_);
                if (!$end instanceof T\Return_ || !$end->expr instanceof E\Array_) throw new NoRust('it is not an array');
                // Each value is a closure of its own, which the row waits for, with the statements before it.
                $items = [];
                foreach ($end->expr->items as $item) {
                    if (!$item?->key) throw new NoRust('an array without keys');
                    $uses = (new NodeFinder)->findFirst([...$body_,$item->value], static fn(Node $node)=>$node instanceof E\Variable && $node->name===$given_);
                    $items[] = $uses && !$this->quietly($item->value) ? new Node\ArrayItem(new E\Closure(['params'=>[$array->params[0]],'stmts'=>[...$body_,new T\Return_($item->value)]]), $item->key) : $item;
                }
                $array = new E\Array_($items);
                $this->siblings = array_intersect_key($m['fields'], array_flip($m['read'] ?? [])); $this->shared = [];
            }
            // What PHP evaluates once, before any row. A closure of several statements does too here.
            $this->eager = $waits; $here = $scope;
            // Only what is in a closure waits for Model::unguarded().
            $unguarded = $this->unguarded; $this->unguarded = $array instanceof E\ArrowFunction || $array instanceof E\Closure;
            try {
            if ($array instanceof E\ArrowFunction) [$array, $this->eager] = [$array->expr, false];
            elseif ($array instanceof E\Closure) {
                $statements = $array->stmts;
                $return = array_pop($statements);
                if ($statements && !$waits) throw new NoRust('it is not an array');
                if ($statements) {
                    $own = $this->lent($array, $array->stmts, $here, $outer);
                    if ($outer) throw new NoRust('a closure that changes $'.key($outer).' of its state');
                    $owned .= "        $own".$this->statements($statements, $here, $state, $early)."\n"; $given = true;
                    if ($early) throw new NoRust('a state with several returns');
                    // Its locals are beside those of the state: another closure cannot take their names.
                    foreach (array_diff_key($here, $scope) as $name_=>$local) if (!str_ends_with($name_, ' ') && $local[0]!=='const') $scope[(++$this->labels).' '] = $local;
                }
                else $this->eager = false;
                $array = $return instanceof T\Return_ ? $return->expr : null;
            }
            if (!$array instanceof E\Array_) throw new NoRust('it is not an array');
            $this->left = $given_!==null;
            try { [$columns, $more, $lines] = $this->attributes($m, $array, $here); } finally { $this->left = false; if ($given_!==null) $this->siblings = null; }
            } finally { $this->unguarded = $unguarded; }
            $needs = [...$needs,...$more];
            if ($given_!==null) {
                foreach (array_keys($this->shared) as $name_) $lines = "let {$name_}_left = crate::fake::left::<".($m['fields'][$name_]['nullable'] ? "Option<{$m['fields'][$name_]['type']}>" : $m['fields'][$name_]['type']).'>('.quote("{$m['name']}.$name_").'); '.$lines;
                $this->shared = []; $given = true;
            }
            // Columns that a later state may read.
            if ($again_ = array_values(array_intersect(array_keys($columns), $m['read'] ?? []))) $lines .= $this->share($m, $columns, $again_).$this->leave($m, $again_);
            if ($this->eager) foreach ($columns as $column=>[$field,$value]) if (str_contains($value, '.await')) {
                $owned .= "        let {$column}_given = $value;\n";
                $columns[$column][1] = "{$column}_given.clone()"; $given = true;
            }
            $this->eager = false;
            // A state that changes what another column is computed from computes that one again.
            $this->leaning($m['class'], $columns);
            foreach (array_keys(array_intersect_key($m['derived'] ?? [], $columns)) as $column) $lines .= 'crate::fake::give('.quote("{$m['name']}.$column").'); ';
            $gives = $columns; $lines .= $this->again($m, $columns);
            $row = $this->row($m, $columns, $gives);
            $chain .= "\n            .state(".($given || $before!=='' ? 'move ' : '')."|row, fake| {\n                let _ = &fake;\n                ".($call->getAttribute('for') ? '' : $inside)."$lines\n                $row\n            })";
        }
        $chain = $this->linked($chain, $links, $scope); $owned = self::mutable($owned);
        $doc = $defaults ? '    /// PHP\'s defaults: `'.str_replace("\n", ' ', implode('`, `', $defaults))."`.\n" : '';
        if ($stale) $doc .= "    /// It changes the row after creating it: `refresh()` the model to see it.\n";
        foreach ($this->lends($m['class'], $method) as $name=>$_) $doc .= '    /// It changes `'.self::ident(Str::snake($name))."` too: `refresh()` it to see it.\n";
        $needs = [...$needs,...$this->needs]; $this->needs = [];
        $visible = $method->isPublic() ? 'pub ' : ''; $name = self::ident(Str::snake($state)); $params = implode(', ', ['self',...$params]);
        foreach ($yields as $column=>$_) $this->skip($m['class'], 'difference', $state, "after another state that gives or reads $column, the $column of its for() comes later than in PHP, which sets it before every state");
        if ($waits) return ["\n$doc    {$visible}async fn $name($params) -> laravel::Result<Self> {\n$owned        Ok(self$chain)\n    }\n", $needs, true];
        return ["\n$doc    {$visible}fn $name($params) -> Self {\n$owned        self$chain\n    }\n", $needs, false];
    }

    // The rows of these statements that update() changes.
    private static function mutable(string $rust): string
    {
        preg_match_all('/(?<![\w.])((?:r#)?\w+)\.(?:update|refresh|as_mut|iter_mut)\(\)/', $rust, $names);
        foreach (array_unique($names[1]) as $name) $rust = preg_replace("/\b(let) $name\b(?= =|:)/", "$1 mut $name", $rust);
        return $rust;
    }

    // Each closure of a chain takes what it uses: what a later one uses too is cloned for it.
    private function linked(string $chain, array $links, array $scope): string
    {
        $later = '';
        foreach (array_reverse($links) as $at) {
            $link = substr($chain, $at); $chain = substr($chain, 0, $at);
            $shared = array_filter($scope, fn($one)=>!preg_match('/^\??(int|bool|float|uuid|enum:.*)$/', $one[0]) && $this->clones($later, [$one])!=='');
            if (preg_match('/^\s+\.(state|after_creating)\((?=move \|)/', $link, $head) && $clones=$this->clones($link, $shared)) $link = $head[0]."{\n                $clones\n                ".substr($link, strlen($head[0]), -1)."\n            })";
            $later = $link.$later;
        }
        return $chain.$later;
    }

    private array $touched = [];     // where the callbacks of a factory that change their own row are
    private ?array $moved = null;    // the classes of the captured rows that a callback of any factory changes, and * when it is not known

    // The rows that the callbacks inside this node change: [the callback, the name, whether it is its own row].
    private static function writes(array $nodes): array
    {
        $found = [];
        foreach ((new NodeFinder)->find($nodes, static fn(Node $node): bool => $node instanceof E\MethodCall && $node->name instanceof Node\Identifier && (string)$node->name==='afterCreating') as $call) {
            $closure = $call->args[0]->value ?? null;
            if ($closure instanceof E\Closure || $closure instanceof E\ArrowFunction) foreach (self::changed($closure) as $name=>$own) $found[] = [$closure,$name,$own];
        }
        return $found;
    }

    // The rows that a callback changes: their names, and whether each is its own.
    private static function changed(E\Closure|E\ArrowFunction $closure): array
    {
        $finder = new NodeFinder; $lists = $found = [];
        $own = $closure->params ? $closure->params[0]->var->name : null;
        $taken = $closure instanceof E\Closure ? array_map(static fn($use)=>$use->var->name, $closure->uses) : null;
        foreach ($finder->findInstanceOf([$closure], T\Foreach_::class) as $each) if ($each->expr instanceof E\Variable && $each->valueVar instanceof E\Variable) $lists[$each->valueVar->name] = $each->expr->name;
        foreach ($finder->find([$closure], static fn(Node $node): bool => $node instanceof E\MethodCall && $node->name instanceof Node\Identifier && (string)$node->name==='update') as $write) if ($write->var instanceof E\Variable && is_string($name=$lists[$write->var->name] ?? $write->var->name)) {
            if ($name===$own || $taken===null || in_array($name, $taken, true)) $found[$name] = $name===$own;
        }
        return $found;
    }

    // PHP's closures share the object of a row, and here each has its own copy: one that changes in a callback is read again in
    // the others, whatever each state calls it.
    private function moved(): array
    {
        if ($this->moved!==null) return $this->moved;
        $this->moved = [];
        foreach (array_keys($this->makers) as $class) foreach ($this->making($class) as $method) foreach (self::writes($method->stmts ?? []) as [$_, $name, $own]) if (!$own) {
            $type = array_find($method->params, static fn($param)=>$param->var->name===$name)?->type;
            if ($type instanceof Node\NullableType) $type = $type->type;
            $this->moved[$type instanceof Node\Name && isset($this->models[(string)$type]) ? (string)$type : '*'] = true;
        }
        return $this->moved;
    }

    // The parameters whose row a state changes, by itself or by another state that it asks for.
    private function lends(string $class, T\ClassMethod $method, array $seen = []): array
    {
        $names = array_map(static fn($param)=>$param->var->name, $method->params); $found = [];
        foreach (self::writes($method->stmts ?? []) as [$_, $name, $own]) if (!$own && in_array($name, $names, true)) $found[$name] = true;
        $seen[(string)$method->name] = true;
        foreach ((new NodeFinder)->findInstanceOf($method->stmts ?? [], E\MethodCall::class) as $call) {
            $state = $call->name instanceof Node\Identifier ? (string)$call->name : ''; $other = $this->making($class)[$state] ?? null;
            if (!$other || isset($seen[$state])) continue;
            $theirs = $this->lends($class, $other, $seen);
            foreach ($call->args as $at=>$arg) if ($arg instanceof Node\Arg && $arg->value instanceof E\Variable && in_array($arg->value->name, $names, true)) {
                $name = $arg->name ? (string)$arg->name : ($other->params[$at] ?? null)?->var->name;
                if ($name!==null && isset($theirs[$name])) $found[$arg->value->name] = true;
            }
        }
        return $found;
    }

    // ->afterCreating(function (X $x) { ... })
    private function callback(array $m, E $x, array $scope, bool &$stale): string
    {
        if (!$x instanceof E\Closure && !$x instanceof E\ArrowFunction) throw new NoRust('it calls afterCreating()');
        $model = $x->params ? $x->params[0]->var->name : 'row';
        // $otherPet and $other_pet are two names in PHP.
        $taken = $this->taken; $this->taken = []; $local = $this->local($model, $scope); $this->taken = $taken;
        $inner = [$model=>['model:'.$m['class'],"$local.clone()"]]+$scope;
        $kept = [$this->async, $this->unguarded, $this->plain, $this->gone, $this->from, $this->ended, $this->fixed]; [$this->async, $this->unguarded, $this->plain] = [true, null, []];
        // A closure that takes nothing knows only its row, whatever the state calls that name.
        if ($x instanceof E\Closure && !$x->uses) $this->gone = $this->from = $this->ended = $this->fixed = [];
        try {
            $statements = $x instanceof E\Closure ? $x->stmts : [new T\Expression($x->expr)];
            $own = $this->lent($x, $statements, $inner, $outer, $model);
            if ($outer) throw new NoRust('a closure that changes $'.key($outer).' of its state');
            $body = $own.$this->statements($statements, $inner, 'afterCreating', $returned);
        } finally {
            [$this->async, $this->unguarded, $this->plain, $this->gone, $this->from, $this->ended, $this->fixed] = $kept;
        }
        if ($returned) throw new NoRust('it returns something after creating');
        // The rows of a list that it takes, which another loop goes over again.
        foreach ($scope as $one) if (str_starts_with((string)$one[0], 'list:model:')) $body = preg_replace('/(\bfor (?:r#)?\w+ in )('.preg_quote($one[1], '/').') \{/', '$1$2.iter_mut() {', $body);
        $changes = str_contains($body, "$local.update()"); $stale = $stale || $changes;
        // Its row hides what the state calls the same.
        $outside = array_diff_key($scope, [$model=>true]);
        $clones = $this->clones($body, $outside); $again = $marks = ''; $written = self::changed($x);
        // Reads a row again only when a callback that ran has changed it: PHP's object doesn't know what others write.
        $each = function (string $kind, string $class, string $row, bool $marks): string {
            $one = $kind==='' ? $row : 'row'; $m = $this->models[$class]; $at = quote($m['name']).", &$one.".self::ident($m['fields'][$m['key']]['field'] ?? 'id');
            $do = $marks ? "crate::fake::change($at); " : "if crate::fake::changed($at) { $one.refresh().await?; } ";
            return match ($kind) { '?'=>'if let Some(row) = '.$row.($marks ? '.as_ref()' : '.as_mut()')." { $do} ", 'list:'=>'for row in '.$row.($marks ? '.iter()' : '.iter_mut()')." { $do} ", default=>$do };
        };
        foreach ($outside as $of_=>$one) if (preg_match('/^(\?|list:)?model:(.+)$/', (string)$one[0], $of) && array_intersect_key($this->moved(), ['*'=>true,$of[2]=>true]) && $this->clones($body, [$one])!=='') {
            $row = preg_replace('/\.clone\(\)$/', '', $one[1]);
            $again .= $each($of[1], $of[2], $row, false);
            if (isset($written[$of_])) $marks .= $each($of[1], $of[2], $row, true);
        }
        $key = self::ident($m['fields'][$m['key']]['field'] ?? 'id'); $name = preg_quote($local, '/');
        $reads = static fn(string $but): bool => preg_match("/(?<![\\w.])$name\\b/", preg_replace("/(?<![\\w.])$name(\\.clone\\(\\))?\\.($key\\b$but)/", '', $body))===1;
        // The state itself may come twice, and an update() to what this one still has writes nothing.
        if (array_diff_key($this->touched, [$x->getStartFilePos()=>true]) ? $reads('') : $changes && $reads('|update\(\)')) $again .= $each('', $m['class'], $local, false);
        if ($changes) $marks .= $each('', $m['class'], $local, true);
        $body = $again.$marks.$body; $changes = $changes || str_contains($again, "$local.refresh()");
        return "\n            .after_creating(".($scope ? 'move ' : '')."|".($changes ? 'mut ' : '')."$local| {\n                ".self::mutable("{$clones}async move {\n                    $body\n                    Ok(())\n                }")."\n            })";
    }

    // ->paid($at) on a factory: its Rust, and the state it needs.
    private function stated(string $class, E\MethodCall $call, array $scope): array
    {
        $name = $call->name instanceof Node\Identifier ? (string)$call->name : throw new NoRust('a dynamic method');
        $method = $this->making($class)[$name] ?? null;
        if (!$method) throw new NoRust("it calls $name()");
        $given = [];
        foreach ($call->args as $at=>$arg) {
            if (!$arg instanceof Node\Arg || $arg->unpack) throw new NoRust('an unpacked argument');
            if ($arg->name) $at = array_search((string)$arg->name, array_map(static fn($param)=>$param->var->name, $method->params), true);
            $given[$at] = $arg->value;
        }
        $args = [];
        foreach ($method->params as $at=>$param) {
            $value = $given[$at] ?? $param->default ?? throw new NoRust("$name() without an argument");
            $null = $param->type instanceof Node\NullableType; $type = $null ? $param->type->type : $param->type;
            if ($type instanceof Node\UnionType || (string)($type instanceof Node\Name ? $type : '')===Model::class) {
                [$found, $rust] = $this->typed($value, $scope);
                $args[] = $found==='morph' ? "$rust.clone()" : (str_starts_with($found, 'model:') ? "&$rust" : throw new NoRust("an argument of $name()"));
                continue;
            }
            $type = $type instanceof Node\Name || $type instanceof Node\Identifier ? (string)$type : throw new NoRust("the type of an argument of $name()");
            [$found, $rust] = $this->typed($value, $scope);
            if (enum_exists($type)) {
                $this->enum($type);
                $rust = $found==='const' && $rust instanceof $type ? $this->enums[$type].'::'.self::variant($rust->name) : ($found==="enum:$type" ? $rust : (str_starts_with($found, '?') && $found==="?enum:$type" && $null ? $rust : ($found==='const' && $rust===null && $null ? 'None' : throw new NoRust("an argument of $name()"))));
            } elseif (isset($this->models[$type])) $rust = match (true) { $found==="model:$type"=>"&$rust", $null && $found==="?model:$type"=>preg_replace('/\.clone\(\)$/', '', $rust).'.as_ref()', $null && $found==='const' && $rust===null=>'None', default=>throw new NoRust("an argument of $name()") };
            elseif ($found==='const' && $rust===null && $null) { $args[] = 'None'; continue; }
            elseif ($found==='const' && match ($type) { 'string'=>is_string($rust), 'int'=>is_int($rust), 'bool'=>is_bool($rust), 'float'=>is_int($rust) || is_float($rust), default=>false }) $rust = match ($type) { 'string'=>quote($rust).($null ? '.to_string()' : ''), 'float'=>var_export((float)$rust, true), default=>var_export($rust, true) };
            elseif (ltrim($found, '?')!==(['string'=>'str','int'=>'int','bool'=>'bool','float'=>'float'][$type] ?? '') && $found!=='null') throw new NoRust("an argument of $name()");
            elseif ($type==='float' && $found==='int') $rust = "$rust as f64";
            $args[] = $null && $rust!=='None' && $found[0]!=='?' ? "Some($rust)" : $rust;
        }
        $found = $this->translated($class, $name);
        $waits = is_array($found) && $found[2];
        $this->called[$class][$name] = $waits;
        if ($waits && !$this->async) throw new NoRust("$name() waits for the database");
        return ['.'.self::ident(Str::snake($name)).'('.implode(', ', $args).')'.($waits ? '.await?' : ''), [$class,$name]];
    }

    // [column => [field, value], the factories and states that they need]
    private function attributes(array &$m, E\Array_ $array, array $scope, bool $beside = false): array
    {
        $columns = $needs = []; $lines = '';
        if (!$beside) { [$this->plain, $this->unseen, $this->besides] = [[], [], []]; $this->ranked($array); }
        if ($this->within!==null) $this->ahead($array);
        foreach ($array->items as $item) {
            if ($item?->unpack) {
                [$found, $more, $before] = $this->spread($m, $item->value, $scope);
                $columns = [...$columns,...$found]; $needs = [...$needs,...$more]; $lines .= $before;
                continue;
            }
            if (!$item?->key) throw new NoRust('an array without keys');
            // 'sub_total' => $subTotal = ..., which the next columns use.
            if ($item->value instanceof E\Assign) {
                $lines .= $this->statement($item->value, $scope, [], 'definition');
                $item = new Node\ArrayItem($item->value->var, $item->key);
            }
            $name = $this->constant($item->key);
            $field = $m['fields'][$name] ?? throw new NoRust("$name is no column");
            unset($columns[$name]);
            $this->seen($field, $name, $item->value);
            try {
                if ($parent = $this->parent($item->value, $scope)) {
                    [$class, $value, $more, $owner] = $parent;
                    if (!isset($this->makers[$class])) throw new NoRust("$class has no factory");
                    $columns[$name] = [self::ident($this->parentField($m, $name, $class, $owner)), $value];
                    $needs = [...$needs,...$more];
                } else {
                    $async = $this->async;
                    $this->async = false;
                    try { $this->also = []; $typed = $this->cast($m, $name, $item->value, $scope) ?? $this->typed($item->value, $scope); $also = $this->also; $fit = $typed===['const',null] && !$field['nullable'] ? null : $this->fit($field, ...$typed); } finally { $this->async = $async; }
                    if (str_contains((string)$fit, '.so_far().await')) throw new NoRust('it waits for a row');
                    // A null that the column refuses is a column that the test must give.
                    if ($fit===null) continue;
                    $columns[$name] = [self::ident($field['field']), $fit];
                    foreach ($also as $other=>$one) { $more = $m['fields'][$other] ?? throw new NoRust("$other is no column"); unset($columns[$other]); $columns[$other] = [self::ident($more['field']), $this->fit($more, 'const', $more['type']==='Json<Value>' && is_string($one) ? json_decode($one) : $one)]; $this->written($m, $other, $one, $name); }
                }
            } catch (NoRust $e) {
                $count = count($this->needs);
                try {
                    $columns[$name] = [self::ident($field['field']), $this->later($m, $field, $item->value, $scope, $columns)];
                } catch (NoRust $later) {
                    $this->needs = array_slice($this->needs, 0, $count);
                    $said = str_contains($later->getMessage(), 'attributes') || strlen($later->getMessage())<strlen($e->getMessage()) && !str_starts_with($e->getMessage(), 'no relation gives') ? $later->getMessage() : $e->getMessage();
                    throw new NoRust("$name: $said");
                }
            }
            if ($this->siblings!==null) $this->siblings[$name] = $field;
        }
        $needs = [...$needs,...$this->needs]; $this->needs = [];
        return [$columns, $needs, $lines];
    }

    private bool $left = false;      // whether it reads what was given before a state, and not what the row ends up with
    private array $needs = [];
    private array $inside = [];
    private int $marks = 0;
    private array $plain = [];       // the constants that this array gave before, which a cast may read
    private array $derived = [];     // column => [its PHP, the columns that it reads]

    // A value that a row waits for: a closure that creates other rows or asks for them.
    private function later(array $m, array $field, E $x, array $scope, array $columns): string
    {
        [$async, $shared, $bound, $siblings, $unguarded] = [$this->async, $this->shared, $this->bound, $this->siblings, $this->unguarded];
        [$this->async, $this->shared] = [true, []];
        if ($x instanceof E\ArrowFunction || $x instanceof E\Closure) $this->unguarded = true;
        try {
            if ($parent = $this->parent($x, $scope)) {
                [$class, $value, $more, $owner] = $parent;
                array_push($this->needs, ...$more);
                $fields = $this->models[$class]['fields']; $key = $this->models[$class]['key'];
                $owner ??= $field['type']==='Uuid' && $fields[$key]['type']!=='Uuid' && isset($fields['uuid']) ? 'uuid' : $key;
                [$type, $value] = ['column:'.($fields[$owner]['nullable'] ? '?' : '').$fields[$owner]['type'], "crate::models::$value.create().await?.".self::ident($fields[$owner]['field'])];
            } elseif ($x instanceof E\BinaryOp\Coalesce && ($parent=$this->parent($x->right, $scope))) {
                // X::query()->value('id') ?? X::factory()
                [$class, $value, $more, $owner] = $parent;
                array_push($this->needs, ...$more);
                [$left, $asked] = $this->typed($x->left, $scope);
                $key = $this->models[$class]['fields'][$owner ?? $this->models[$class]['key']];
                if ($left!=='column:?'.$key['type']) throw new NoRust("a $left or the key of a {$this->models[$class]['name']}");
                [$type, $value] = ['column:'.$key['type'],"match $asked { Some(value) => value, None => crate::models::$value.create().await?.".self::ident($key['field']).' }'];
            } elseif ($x instanceof E\ArrowFunction || $x instanceof E\Closure) {
                if ($this->reads($x)) {
                    if ($this->siblings===null || $this->eager) throw new NoRust('it reads the attributes');
                    $scope = [$x->params[0]->var->name=>['attributes','']]+$scope;
                }
                [$type, $value] = $x instanceof E\ArrowFunction ? $this->typed($x->expr, $scope) : $this->block($x->stmts, $scope, 'a closure');
            } else [$type, $value] = $this->cast($m, $field['column'], $x, $scope) ?? $this->typed($x, $scope);
            // `create()` of a factory leaves a row: its key is what a column takes.
            $rust = $this->exact($field, $type, $value);
            if ($this->eager) return $rust;
            $before = $this->clones($rust, $scope); $inside = '';
            foreach ($this->shared as $name=>$_) {
                $before .= 'let '.self::ident($name)." = {$name}_".($this->left ? 'left' : 'kept').'.clone(); ';
                $inside .= 'let '.self::ident($name).' = '.self::ident($name).($this->left ? '.so_far().await?; ' : '.get('.quote("{$field['field']} of a {$m['name']} is computed from its {$name}: give both, or use with_{$name}()").').await?; ');
            }
            $rust = "crate::fake::later(async move { {$inside}Ok({$rust}) })";
            $shared += $this->shared;
            if ($this->shared) $this->derived[$field['field']] = [$x, array_keys($this->shared)];
            return $before==='' ? $rust : "{ $before$rust }";
        } finally {
            [$this->async, $this->shared, $this->bound, $this->siblings, $this->unguarded] = [$async, $shared, $bound, $siblings, $unguarded];
        }
    }

    // The columns that others are computed from keep a copy of what the row ends up with.
    private function share(array $m, array &$columns, array $shared): string
    {
        $lines = '';
        foreach ($shared as $name) {
            [$field, $value] = $columns[$name];
            $own = $m['fields'][$name];
            // A parent that others are computed from is created here, so that they know its key.
            if ($field!==self::ident($own['field'])) {
                $key = null;
                foreach ($m['relations'] as $relation) if (self::ident($relation['field'])===$field && $relation['foreign']===$name) $key = $this->models[$relation['model']]['fields'][$relation['owner']]['field'];
                $rust = "$value.create().await?.".self::ident($key ?? throw new NoRust("the parent of $name"));
                $value = 'crate::fake::later(async move { Ok('.($own['nullable'] ? "Some($rust)" : $rust).') })';
                $this->skip($m['class'], 'difference', $name, 'its factory computes other columns from it, so recycle() does not reach it');
            }
            $type = $own['nullable'] ? "Option<{$own['type']}>" : $own['type'];
            $lines .= "        let ({$name}_given, {$name}_kept) = crate::fake::shared::<$type>(".($value==='None' ? "None::<{$own['type']}>" : $value).");\n";
            $columns[$name] = [self::ident($own['field']), "{$name}_given"];
        }
        return $lines;
    }

    // `let x = x.clone();` for each variable that a closure takes with it.
    private function clones(string $rust, array $scope): string
    {
        $lines = '';
        foreach ($scope as [$type, $value]) {
            if ($type==='const' || $type==='attributes' || !is_string($value) || !preg_match('/^(?:r#)?\w+/', $value, $name)) continue;
            if (preg_match('/(?<![\w.])'.preg_quote($name[0], '/').'\b/', $rust)) $lines .= "let {$name[0]} = {$name[0]}.clone(); ";
        }
        return $lines;
    }

    // What async code asks the database, as [type, Rust].
    private function asked(E $x, array $scope): ?array
    {
        if (($x instanceof E\PropertyFetch || $x instanceof E\NullsafePropertyFetch) && $x->name instanceof Node\Identifier && !($x->var instanceof E\Variable && !isset($scope[$x->var->name]))) {
            // $account->latestAddress: the first row of that relation.
            if ($x->var instanceof E\Variable && str_starts_with($scope[$x->var->name][0], 'model:') && in_array((string)$x->name, array_column($this->models[substr($scope[$x->var->name][0], 6)]['relations'], 'name'), true)) {
                if (($relation=$this->built(substr($scope[$x->var->name][0], 6))[(string)$x->name]) instanceof R\Relation && self::defaulted($relation)) throw new NoRust("it reads {$x->name}, which gives a default when there is none");
                return $this->asked(new E\MethodCall(new E\MethodCall($x->var, $x->name), 'first'), $scope);
            }
            if ($x->var instanceof E\Variable && $x instanceof E\PropertyFetch) return null;
            [$type, $value] = $this->typed($x->var, $scope);
            if ((string)$x->name==='value' && in_array(ltrim(substr($type, 7), '?'), $this->enums, true) && str_starts_with($type, 'column:')) return [$type, $value];
            $maybe = $type[0]==='?';
            if (!str_starts_with(ltrim($type, '?'), 'model:')) return null;
            if ($shown=$this->shown($this->models[substr(ltrim($type, '?'), 6)], (string)$x->name, $maybe ? null : $value)) return $shown;
            $field = $this->models[substr(ltrim($type, '?'), 6)]['fields'][(string)$x->name] ?? throw new NoRust("{$x->name} is no column");
            $column = self::ident($field['field']); $of = $this->models[substr(ltrim($type, '?'), 6)];
            if (!$maybe) return ['column:'.($field['nullable'] ? '?' : '').$field['type'], $this->showsDay($of, $field, "$value.$column".(str_ends_with($value, '.await?') ? '' : '.clone()'), $field['nullable'])];
            return ['column:?'.$field['type'], $this->showsDay($of, $field, "$value.".($field['nullable'] ? 'and_then' : 'map')."(|row| row.$column)", true)];
        }
        $calls = $extra = []; $relation = $parent = null;
        for ($at=$x;$at instanceof E\MethodCall && $at->name instanceof Node\Identifier;$at=$at->var) array_unshift($calls, $at);
        $first = $calls[0] ?? null; $relation = null;
        if ($at instanceof E\StaticCall && $at->class instanceof Node\Name && $at->name instanceof Node\Identifier) {
            $class = in_array(strtolower((string)$at->class), ['self','static'], true) ? $this->self : (string)$at->class;
            // \Database\Factories\XFactory::new()
            if ((string)$at->name==='new' && ($one=array_search($class, $this->makers, true))!==false) { $class = $one; $at = new E\StaticCall(new Node\Name\FullyQualified($one), 'factory', $at->args); }
            if (!isset($this->models[$class])) return null;
            if ((string)$at->name==='factory') return $calls && !$at->args ? $this->created($class, $calls, $scope) : null;
            array_unshift($calls, new E\MethodCall(new E\Variable('query'), $at->name, $at->args));
            $where = [];
            // A method of the model's own is not a query.
            if (method_exists($class, (string)$at->name) && (new ReflectionMethod($class, (string)$at->name))->getDeclaringClass()->name===$class) return null;
        } elseif ($at instanceof E\Variable && isset($scope[$at->name]) && str_starts_with($scope[$at->name][0], 'model:') && $first) {
            $class = substr($scope[$at->name][0], 6);
            $value = preg_replace('/\.clone\(\)$/', '', $scope[$at->name][1]);
            if ((string)$first->name==='update' && count($calls)===1) {
                $this->may_change($value);
                if ($value==='found') throw new NoRust('it changes a row that may not be there, and returns something');
                if ($this->idle($value, 'update()', $class)) throw new NoRust('it keeps what update() gives of a row that is deleted before it');
                $columns = $this->setters($class, $this->given($class, $first->args[0]->value, $scope, 'fill', array_keys($this->models[$class]['fields'])));
                $this->notes($class, 'update()');
                // What it gives may come from the row itself, which is changing.
                $own = 'old_'.(++$this->labels); $columns = self::instead($value, $own, $columns, $reads);
                return ['done', $reads ? "{ let $own = $value.clone(); $value.update()$columns.await? }" : "$value.update()$columns.await?"];
            }
            $method = (string)$first->name;
            $relation = in_array($method, array_column($this->models[$class]['relations'], 'name'), true) && method_exists($class, $method) ? R\Relation::noConstraints(static fn()=>(new $class)->$method()) : null;
            $parent = [$this->models[$class],$value];
            if ($relation instanceof R\HasOneOrMany) [$class, $where] = [$relation->getRelated()::class, [[$relation->getForeignKeyName(), $this->models[$class]['fields'][$relation->getLocalKeyName()], "$value.".self::ident($this->models[$class]['fields'][$relation->getLocalKeyName()]['field']).'.clone()'],...($relation instanceof R\MorphOneOrMany ? [[$relation->getMorphType(), null, $relation->getMorphClass()]] : [])]];
            elseif ($relation instanceof R\BelongsTo) [$class, $where] = [$relation->getRelated()::class, [[$relation->getOwnerKeyName(), $this->models[$class]['fields'][$relation->getForeignKeyName()], "$value.".self::ident($this->models[$class]['fields'][$relation->getForeignKeyName()]['field']).'.clone()']]];
            elseif ($relation && ($made=array_values(array_filter($this->models[$class]['relations'], static fn($one)=>$one['name']===$method && $one['model'] && isset($one['method']) && !isset($one['attribute']) && str_contains($one['method'], '-> Builder<')))[0] ?? null)) [$base, $class, $where] = ["$value.".self::ident($made['field']).'()', $made['model'], []];
            else return null;
            if ($relation instanceof R\HasOne && $relation->isOneOfMany()) throw new NoRust('one of many');
            if (!isset($base)) foreach ($relation->getQuery()->getQuery()->wheres as $asked) $extra[] = $this->whereOf($this->models[$class], $asked);
            array_shift($calls);
        } else return null;
        if (!$calls) return null;
        $m = $this->models[$class] ?? throw new NoRust("$class is not generated");
        // X::query()->create(...) is X::create(...).
        while (count($calls)>1 && (string)$calls[0]->name==='query' && !$calls[0]->args) array_shift($calls);
        $last = array_pop($calls); $end = (string)$last->name;
        // Where its rows are and go: with the row whose relation it is.
        $from = "crate::models::{$m['name']}::query()"; $near = $parent ? $this->beside($parent[0], $m, $parent[1], $from) : $from;
        // The columns that tie a row to this one. Only a relation of its children gives them to a new row, over what the array gives.
        $keys = $own = [];
        foreach ($where as [$column, $of, $value]) $keys[$column] = $of ? ['column:'.($of['nullable'] ? '?' : '').$of['type'], $value] : ['const',$value];
        if ($relation instanceof R\HasOneOrMany) foreach ($keys as $column=>$typed) $own[$column] = $this->fit($m['fields'][$column] ?? throw new NoRust("$column is no column"), ...$typed);
        // withAttributes() of the relation: what the row lacks once it has the array.
        $pending = $relation && !isset($base) ? $relation->getQuery()->pendingAttributes : [];
        $new = function (E|null ...$arrays) use ($m, $class, $scope, $own, $pending, $relation, $from, $near): string {
            $sets = [];
            foreach ($arrays as $array) if ($array) $sets = [...$sets,...$this->given($class, $array, $scope, 'fill', array_keys($sets))];
            $sets = [...$sets,...$own];
            if ($pending && !$own) throw new NoRust('a relation that gives attributes to its rows');
            foreach ($pending as $column=>$value) if (!isset($sets[$column]) && !array_key_exists($column, $m['model']->getAttributes())) {
                if ($this->mutates($m, $column) || class_exists(explode(':', (string)($m['model']->getCasts()[$column] ?? ''))[0]) && !$value instanceof BackedEnum) throw new NoRust("its relation gives $column");
                $sets[$column] = $this->fit($m['fields'][$column] ?? throw new NoRust("$column is no column"), 'const', $value);
            }
            $this->notes($class, 'create()');
            return ($near===$from ? "crate::models::{$m['name']}" : $near).($near===$from ? '::' : '.').'create()'.$this->setters($class, $sets).'.await?';
        };
        if ($own && !$calls && in_array($end, ['save','saveMany'], true)) {
            // $contact->address()->save(Address::factory()->make([...]))
            if ($pending) throw new NoRust('a relation that gives attributes to its rows');
            $made = [];
            for ($at=$last->args[0]->value;$at instanceof E\MethodCall;$at=$at->var) array_unshift($made, $at);
            $make = array_pop($made);
            if (!$at instanceof E\StaticCall || (string)$at->class!==$class || (string)$at->name!=='factory' || $at->args || (string)$make?->name!=='make') throw new NoRust("it calls $end()");
            $times = null;
            foreach ($made as $key=>$call) if ((string)$call->name==='count') { $times = $this->typed($call->args[0]->value, $scope); unset($made[$key]); }
            [$type, $row] = $this->created($class, [...$made,new E\MethodCall($make->var, 'create', $make->args)], $scope, $own);
            if ($times===['const',1] || $times===null) return ['done',$row];
            return ['done', "for _ in 0..{$times[1]} { $row; }"];
        }
        if ($end==='create' && isset($base)) return null;
        if ($end==='create') return $calls ? null : ['model:'.$class, $new($last->args[0]->value ?? null)];
        // The conditions.
        // A relation that says withTrashed() begins with them all.
        $all = $relation && in_array(SoftDeletingScope::class, $relation->getQuery()->removedScopes(), true);
        $trashed = $all; $order = ''; $chain = new E\Variable('query'); $filters = $extra;
        foreach ($where as [$column, $of, $value]) $filters[] = $of ? $m['name'].'::'.self::ident($m['fields'][$column]['field']).'.eq('.$this->fit(['nullable'=>false]+$m['fields'][$column], ...$keys[$column]).')' : $this->condition($m, 'Basic', $column, '=', $value);
        if (in_array($end, ['find','findOrFail'], true)) { $calls[] = new E\MethodCall($last->var, 'whereKey', $last->args); $end = $end==='find' ? 'first' : 'firstOrFail'; }
        if ($end==='firstOrCreate') {
            if (isset($base) || $calls) throw new NoRust('firstOrCreate() of a query');
            foreach ($last->args[0]->value->items ?? throw new NoRust('firstOrCreate() without its array') as $item) $calls[] = new E\MethodCall($last->var, 'where', [new Node\Arg($item->key),new Node\Arg($item->value)]);
        }
        foreach ($calls as $call) {
            $name = (string)$call->name;
            if ($name==='query') continue;
            if (in_array($name, ['withoutGlobalScopes','withoutGlobalScope','withTrashed'], true)) {
                $asks = $this->trashing($name, $call->args, $trashed);
                // withTrashed(false) leaves its condition where it is, whatever comes after it. A relation without deleted rows has it.
                if ($name==='withTrashed' && !$asks && $m['soft'] && ($all || !isset($base))) { $chain = new E\MethodCall($chain, 'whereNull', [new Node\Arg(new S\String_($m['soft']))]); $asks = true; }
                $trashed = $asks;
                continue;
            }
            if ($name==='onlyTrashed') $trashed = true;
            // laravel-rust has no row locks.
            if ($this->label && in_array($name, ['sharedLock','lockForUpdate'], true)) { $this->unlocked = true; continue; }
            if (($by=$this->ordering($m, $name, $call->args))!==null) { $order .= $by; continue; }
            $chain = new E\MethodCall($chain, $name==='whereKey' ? 'where' : $call->name, $name==='whereKey' ? [new Node\Arg(new S\String_($m['key'])),...$call->args] : $call->args);
        }
        // It deletes without the scope of the soft deletes.
        if ($end==='forceDelete') $trashed = true;
        [$bound, $lifted] = [$this->bound, $this->lifted]; $this->bound = $scope; $this->lifted = false; $types = [];
        try { if (!$chain instanceof E\Variable) { $asks = $this->conditions($m, $chain, 'query', $types); if (($this->ored || $this->led) && ($where || $extra || isset($base))) throw new NoRust('an or beside what the relation asks for'); $filters = [...$filters,...$asks]; } $trashed = $trashed || $this->lifted; } finally { [$this->bound, $this->lifted] = [$bound, $lifted]; }
        if ($m['soft'] && $trashed && isset($base) && !$all) throw new NoRust('it asks for deleted rows through a relation that leaves them out');
        if ($m['soft'] && !$trashed && ($all || !isset($base))) $filters[] = $m['name'].'::'.self::ident($m['fields'][$m['soft']]['field']).'.is_null()';
        $query = ($base ?? $near).($filters ? '.filter('.implode(' & ', $filters).')' : '').$order;
        if ($end==='value') {
            $field = $m['fields'][$this->constant($last->args[0]->value)] ?? throw new NoRust('no such column');
            $this->shown($m, $field['column'], null);
            return ['column:?'.$field['type'], $this->showsDay($m, $field, "$query.first().await?.".($field['nullable'] ? 'and_then' : 'map').'(|row| row.'.self::ident($field['field']).')', true)];
        }
        return match ($end) {
            'first'=>['?model:'.$class, "$query.first().await?"], 'firstOrFail','sole'=>['model:'.$class, "$query.first_or_fail().await?"],
            'exists'=>['bool', "$query.first().await?.is_some()"], 'doesntExist'=>['bool', "$query.first().await?.is_none()"],
            'max','min'=>($this->moment!==null || $this->async) && ($by=$m['fields'][$this->constant($last->args[0]->value)] ?? null) && in_array($by['type'], ['i16','i32','i64'], true) ? ['?int', "$query.$end({$m['name']}::".self::ident($by['field']).").await?.map(i64::from)"] : null,
            'count'=>$this->moment!==null && !$last->args ? ['int', "i64::try_from($query.count().await?).unwrap_or(i64::MAX)"] : null,
            'get'=>$this->moment!==null ? ['list:model:'.$class, "$query.get().await?"] : null,
            'delete'=>$m['soft'] ? ($this->moment!==null ? ['done', $this->trashes($m, $query)] : throw new NoRust('a soft delete')) : ['done', "$query.delete().await?"],
            'forceDelete'=>$this->moment!==null ? ['done', "$query.delete().await?"] : null,
            'update'=>['done', "$query.update()".$this->setters($class, $this->given($class, $last->args[0]->value, $scope)).'.await?'],
            'firstOrCreate'=>['model:'.$class, "match $query.first().await? { Some(row) => row, None => ".$new($last->args[0]->value, $last->args[1]->value ?? null).' }'],
            default=>null,
        };
    }

    // The columns that an array gives to a row of a model: column => Rust, in the order in which PHP sets them. What PHP does with them is `fill`
    // (what may be filled, and its casts), `set` (its casts alone, as a factory does) or `query` (nothing of the model).
    // A mutator runs in the hook of the write that takes the value.
    private function given(string $class, E $x, array $scope, string $how = 'query', array $over = []): array
    {
        if (!$x instanceof E\Array_) throw new NoRust('columns that are no array');
        $m = $this->models[$class]; $sets = [];
        $kept = [$this->plain, $this->also, $this->unseen, $this->leans, $this->within, $this->besides, $this->rank, $this->twice]; [$this->plain, $this->unseen, $this->leans, $this->within, $this->besides, $this->rank, $this->twice] = [[], array_fill_keys($over, true), null, $how==='set' ? $class : null, [], [], []];
        try {
            if ($how==='set') { $this->ranked($x); $this->ahead($x); }
            foreach ($x->items as $item) {
                if (!$item?->key || $item->unpack) throw new NoRust('an unpacked array');
                $name = (string)$this->constant($item->key);
                if ($how==='fill' && !$this->fillable($m, $name)) continue;
                $field = $m['fields'][$name] ?? throw new NoRust("$name is no column");
                unset($sets[$name]);
                if ($how==='query') { $sets[$name] = $this->fit(['fine'=>false]+$field, ...$this->typed($item->value, $scope)); continue; }
                [$typed, $others] = $this->taken($m, $name, $item->value, $scope);
                $sets[$name] = $this->fit($field, ...$typed);
                $this->seen($field, $name, $item->value);
                foreach ($others as $other=>$one) { unset($sets[$other]); $sets[$other] = $this->fit($m['fields'][$other], ...$one); $this->written($m, $other, $one[1], $name); }
            }
            if ($how==='set') $this->leaning($class, $sets);
        } finally {
            [$this->plain, $this->also, $this->unseen, $this->leans, $this->within, $this->besides, $this->rank, $this->twice] = $kept;
        }
        return $sets;
    }

    // The calls that give those columns. The marks tell the ones that a factory computes others from.
    private function setters(string $class, array $sets, ?string &$marks = null): string
    {
        $rust = '';
        foreach ($sets as $name=>$value) {
            $field = $this->models[$class]['fields'][$name];
            $set = '.'.self::ident($field['field']).'('.($value==='None' ? "None::<{$field['type']}>" : $value).')';
            if ($marks!==null) { $mark = ++$this->marks; $marks .= "/*<$mark:$class:$name*/"; $set = "/*[$mark*/$set/*]$mark*/"; }
            $rust .= $set;
        }
        return $rust;
    }

    // What a model takes for a value that is given to a column, before its mutator: [[type, Rust], the other columns that the cast writes].
    private function taken(array $m, string $name, E $x, array $scope): array
    {
        if ($this->mutates($m, $name) && !isset($m['setters'][$name])) throw new NoRust("it gives $name, whose mutator is not translated");
        $this->also = [];
        $typed = $this->cast($m, $name, $x, $scope) ?? $this->typed($x, $scope);
        $others = [];
        foreach ($this->also as $other=>$one) {
            $more = $m['fields'][$other] ?? throw new NoRust("$other is no column");
            $others[$other] = ['const',$more['type']==='Json<Value>' && is_string($one) ? json_decode($one) : $one];
        }
        $this->also = [];
        return [$typed,$others];
    }

    private ?bool $unguarded = false; // whether PHP runs this inside Model::unguarded(), as the definition of a factory. Null: a state, which only does when a definition asks for it

    // Whether fill() takes a column. What it leaves out in silence is left out here too.
    private function fillable(array $m, string $name): bool
    {
        if ($this->unguarded || $m['model']->isFillable($name)) return true;
        if ($this->unguarded===null) throw new NoRust("it gives $name, which a {$m['name']} takes only when the definition of a factory asks for this state");
        if ($m['model']->totallyGuarded() || Model::preventsSilentlyDiscardingAttributes()) throw new NoRust("it gives $name, which a {$m['name']} does not let be filled");
        return false;
    }

    // The functions that only give a value, or random ones.
    private const array HARMLESS = ['fake','now','today','bcrypt','str','collect','config','env','trans','__','trans_choice','route','url','asset','rand','mt_rand','random_int','random_bytes','uniqid','bin2hex','ucwords','lcfirst','nl2br',
        'number_format','floor','ceil','intdiv','fmod','date','gmdate','mktime','time','microtime','strtotime','str_replace','str_contains','str_starts_with','str_ends_with','strlen','mb_strlen','mb_substr','strrev','ltrim','rtrim','join','array_map',
        'array_filter','array_rand','array_combine','array_slice','array_sum','array_reverse','array_key_first','array_key_last','array_is_list','in_array','intval','floatval','strval','boolval','is_null','json_decode','base64_encode','crc32','serialize',
        'data_get','head','last','value','filled','blank','class_basename','e'];

    // What only asks the database, in a chain on a model.
    private const string READS = '/^(?:query|on|(?:or)?where\w*|has|doesntHave|with\w*|onlyTrashed|select|orderBy\w*|latest|oldest|inRandomOrder|limit|take|skip|first|firstOrFail|firstWhere|find|findOrFail|sole|value|count|exists|doesntExist|pluck|max|min|sum|avg|get|all|getKey|random|last|toArray)$/i';

    // Whether PHP does something when it evaluates this, besides having a value. A closure only waits, as a factory does until it creates.
    // $class: the one of self::. $body: what this is the code of a method, whose variables end with it.
    private function hasEffects(array $nodes, string $class, bool $body = false, array $seen = []): bool
    {
        // A closure waits when it is the value, or when a factory has it. Whatever else takes one may call it, as map() does.
        $waits = $within = [];
        $finder = new NodeFinder;
        $all = static fn(Node $one): array => $finder->find($one instanceof E\Closure ? $one->stmts : [$one->expr], static fn(Node $inner): bool => true);
        $isClosure = static fn(Node $one): bool => $one instanceof E\Closure || $one instanceof E\ArrowFunction;
        $waiting = array_filter($nodes, $isClosure);
        foreach ($finder->findInstanceOf($nodes, E\MethodCall::class) as $one) {
            for ($on=$one->var;$on instanceof E\MethodCall;$on=$on->var) {}
            if ($on instanceof E\StaticCall && $on->name instanceof Node\Identifier && (string)$on->name==='factory') foreach ($one->args as $arg) if ($arg instanceof Node\Arg) array_push($waiting, ...$finder->find([$arg->value], $isClosure));
        }
        foreach ($waiting as $one) foreach ($all($one) as $inner) $waits[spl_object_id($inner)] = true;
        foreach ($finder->find($nodes, $isClosure) as $one) foreach ($all($one) as $inner) $within[spl_object_id($inner)] = true;
        foreach ($finder->find($nodes, static fn(Node $one): bool => $one instanceof E\CallLike || $one instanceof E\Assign || $one instanceof E\AssignOp || $one instanceof E\PostInc || $one instanceof E\PreInc || $one instanceof E\PostDec || $one instanceof E\PreDec) as $one) {
            if (isset($waits[spl_object_id($one)])) continue;
            if (!$one instanceof E\CallLike) {
                // static::$password ??= Hash::make('password')
                if (($body || isset($within[spl_object_id($one)])) && $one->var instanceof E\Variable || $one instanceof E\AssignOp\Coalesce && $one->var instanceof E\StaticPropertyFetch) continue;
                return true;
            }
            if ($one instanceof E\New_ && $one->class instanceof Node\Name && is_a((string)$one->class, DateTimeInterface::class, true)) continue;
            $names = $calls = [];
            for ($on=$one;$on instanceof E\MethodCall || $on instanceof E\NullsafeMethodCall || $on instanceof E\PropertyFetch || $on instanceof E\NullsafePropertyFetch;$on=$on->var) {
                $names[] = $name = $on->name instanceof Node\Identifier ? (string)$on->name : '';
                if ($on instanceof E\MethodCall || $on instanceof E\NullsafeMethodCall) $calls[] = $name;
            }
            if ($on instanceof E\FuncCall && $on->name instanceof Node\Name && in_array(class_basename((string)$on->name), [...self::PURE,...self::HARMLESS], true)) continue;
            if ($on instanceof E\Variable && $on->name==='this' && in_array('faker', $names, true)) continue;
            $method = null;
            if ($on instanceof E\StaticCall && $on->class instanceof Node\Name && $on->name instanceof Node\Identifier) {
                $type = (string)$on->class; $calls[] = $name = (string)$on->name;
                if (in_array($type, [Str::class,Illuminate\Support\Arr::class,Illuminate\Support\Number::class,Illuminate\Support\Facades\Hash::class], true) || is_a($type, DateTimeInterface::class, true)) continue;
                if (enum_exists($type) && in_array($name, ['cases','from','tryFrom'], true)) continue;
                if ($name==='factory' && !preg_grep('/^(create|make|raw|lazy)|^$/', $names)) continue;
                $type = match (strtolower($type)) { 'self','static'=>$class, 'parent'=>get_parent_class($class) ?: '', default=>$type };
                if (is_subclass_of($type, Model::class) && !preg_grep(self::READS, $calls, PREG_GREP_INVERT) && !array_filter($calls, static fn($call)=>method_exists($type, $call) && !method_exists(Model::class, $call))) continue;
                if (count($calls)===1) $method = [$type,$name];
            } elseif ($on instanceof E\Variable && $on->name==='this' && count($calls)===1 && count($names)===1) $method = [$class,$calls[0]];
            // One of the application does what its body does.
            if ($method && method_exists(...$method) && $this->mine($own=(new ReflectionMethod(...$method))->getDeclaringClass()->name)) {
                if (isset($seen[$key="$own::{$method[1]}"])) continue;
                $stmts = $this->methods($own)[(new ReflectionMethod(...$method))->name]->stmts ?? null;
                if ($stmts!==null && !$this->hasEffects($stmts, $method[0], true, $seen+[$key=>true])) continue;
            }
            return true;
        }
        return false;
    }

    // X::factory()->state()->create([...])
    private function created(string $class, array $calls, array $scope, array $own = []): ?array
    {
        $end = array_pop($calls); $marks = ''; $sets = $arrays = [];
        if (!in_array((string)$end->name, ['create','createOne'], true)) return null;
        $rust = "crate::models::{$this->models[$class]['name']}::factory()";
        $this->needs[] = [$class,'definition'];
        if (isset($this->makers[$class])) $this->defined($class);
        foreach ($calls as $at=>$call) {
            if ((string)$call->name==='state' && ($call->args[0]->value ?? null) instanceof E\Array_) { $arrays[] = $call->args[0]->value; continue; }
            [$written, $need] = $this->stated($class, $call, $scope);
            $rust .= $written; $this->needs[] = $need;
            // What an array gives is written after every state: one that comes later in PHP and gives it too would lose.
            $later = [];
            foreach (array_slice($calls, $at+1) as $one) if ((string)$one->name==='state' && ($one->args[0]->value ?? null) instanceof E\Array_) $later = [...$later,...$this->laid($one->args[0]->value)];
            if (($end->args[0]->value ?? null) instanceof E\Array_) $later = [...$later,...$this->laid($end->args[0]->value)];
            $sooner = array_merge(...array_map(fn($one)=>$this->laid($one), $arrays)); $gives = [];
            foreach ($methods=$this->lineage($class, (string)$call->name) as $method) $gives = [...$gives,...array_merge(...$this->arrays($class, $method))];
            foreach ($gives as $one) $gives = [...$gives,...$this->spills($this->models[$class], $one)];
            if ($lost=array_diff(array_intersect($sooner, $gives), $later)) throw new NoRust((string)$call->name.'() comes after an array and gives '.current($lost).' too');
            if ($lost=array_intersect($sooner, $this->readings($methods))) throw new NoRust((string)$call->name.'() comes after an array and reads '.current($lost));
        }
        if ($end->args) $arrays[] = $end->args[0]->value;
        // They are one row: a column keeps the place of the first that gives it, with the value of the last.
        $items = [];
        foreach ($arrays as $array) {
            if (!$array instanceof E\Array_) throw new NoRust('columns that are no array');
            foreach ($array->items as $item) {
                if (!$item?->key || $item->unpack) throw new NoRust('an unpacked array');
                $name = (string)$this->constant($item->key);
                if (isset($items[$name]) && $this->hasEffects([$items[$name]->value], $this->self ?? '')) throw new NoRust("it gives $name twice, and the first value does something else too");
                $items[$name] = $item;
            }
        }
        if ($items) $sets = $this->given($class, new E\Array_(array_values($items)), $scope, 'set');
        if ($own) { $rank = $this->rank; $this->rank = []; try { $this->leaning($class, $own); } finally { $this->rank = $rank; } }
        // What a relation gives to the row comes after all.
        $sets = $this->setters($class, [...$sets,...$own], $marks);
        return ["model:$class", "$rust$marks.create()$sets.await?"];
    }

    // ...$this->others(): the columns of the array that a method returns.
    private function spread(array &$m, E $x, array $scope): array
    {
        $own = $x instanceof E\MethodCall && $x->var instanceof E\Variable && $x->var->name==='this' || $x instanceof E\StaticCall && in_array((string)$x->class, ['self','static'], true);
        if (!$own || !method_exists($this->self, $name=(string)$x->name)) throw new NoRust('an unpacked array');
        $method = new ReflectionMethod($this->self, $name);
        $node = $this->parse($method->getFileName())[$name];
        $inner = [];
        foreach ($node->params as $at=>$param) $inner[$param->var->name] = $this->typed($x->args[$at]->value ?? $param->default ?? throw new NoRust("$name() without an argument"), $scope);
        $body = $node->stmts;
        $last = array_pop($body);
        if (!$last instanceof T\Return_ || !$last->expr instanceof E\Array_) throw new NoRust("it unpacks $name()");
        if (array_intersect_key(self::changes($body, $inner), $inner)) throw new NoRust("it unpacks $name(), which changes what it receives");
        $lines = $this->statements($body, $inner, $name, $early);
        if ($early) throw new NoRust("it unpacks $name()");
        [$columns, $needs, $more] = $this->attributes($m, $last->expr, $inner, true);
        return [$columns, $needs, $lines.$more];
    }

    // The field that a parent's factory goes to. A polymorphic key has none: it gets one, which refers to that parent alone.
    private function parentField(array &$m, string $name, string $class, ?string $by): string
    {
        $loose = null;
        foreach ($m['relations'] as $relation) {
            if ($relation['foreign']!==$name || $relation['model']!==$class) continue;
            if (!str_contains($relation['attribute'], 'filter')) return $relation['field'];
            $loose ??= $relation['field'];
        }
        if ($loose) return $loose;
        $parent = $this->models[$class]; $foreign = $m['fields'][$name];
        $owner = $by && ($parent['fields'][$by]['type'] ?? null)===$foreign['type'] ? $by : (isset($m['fields'][substr($name, 0, -3).'_type']) && $parent['fields'][$parent['key']]['type']!==$foreign['type'] ? 'uuid' : $parent['key']);
        if (($parent['fields'][$owner]['type'] ?? null)!==$foreign['type'] || !$this->present($class, $owner)) throw new NoRust("no relation gives $name its $class");
        $field = preg_replace('/_(id|uuid)$/', '', $name).'_'.Str::snake($parent['name']);
        if (isset($m['fields'][$field]) || in_array($field, array_column($m['relations'], 'field'), true)) throw new NoRust("no relation gives $name its $class");
        $options = ['foreign_key = '.quote($foreign['field'])];
        if ($owner!==$parent['key']) $options[] = 'owner_key = '.quote($parent['fields'][$owner]['field']);
        $m['relations'][] = ['name'=>$field,'field'=>$field,'attribute'=>'belongs_to('.implode(', ', $options).')','type'=>'BelongsTo<'.($foreign['nullable'] ? "Option<{$parent['name']}>" : $parent['name']).'>','model'=>$class,'foreign'=>$name,'owner'=>$owner];
        return $field;
    }

    // X::factory()->state(), as the value of a relation.
    private function parent(E $x, array $scope): ?array
    {
        if ($x instanceof E\ArrowFunction && !$x->params) $x = $x->expr;
        // (string) X::factory()->create()->uuid is that parent too.
        $made = $x instanceof E\Cast ? $x->expr : $x; $owner = null;
        if ($made instanceof E\PropertyFetch && $made->name instanceof Node\Identifier && in_array((string)$made->name, ['id','uuid'], true) || $made instanceof E\MethodCall && (string)$made->name==='getKey') { $owner = $made instanceof E\PropertyFetch ? (string)$made->name : null; $made = $made->var; }
        if ($made!==$x && $made instanceof E\MethodCall && (string)$made->name==='create' && !$made->args) $x = $made->var;
        $calls = [];
        for (;$x instanceof E\MethodCall;$x=$x->var) array_unshift($calls, $x);
        if (!$x instanceof E\StaticCall || !$x->class instanceof Node\Name || !$x->name instanceof Node\Identifier || (string)$x->name!=='factory' || $x->args || !isset($this->models[$class=(string)$x->class])) return null;
        [$rust, $needs] = [$this->models[$class]['name'].'::factory()', [[$class,'definition']]];
        foreach ($calls as $call) {
            [$written, $need] = $this->stated($class, $call, $scope);
            $rust .= $written; $needs[] = $need;
        }
        return [$class, $rust, $needs, $owner];
    }

    // A PHP expression as [type, Rust]. The type `const` carries the PHP value itself.
    private function typed(E $x, array $scope): array
    {
        $this->reads_again($x, $scope);
        $known = $this->known;
        $this->known = array_map(static fn($value)=>$value[1], array_filter($scope, static fn($value)=>$value[0]==='const'));
        try {
            [$type, $value] = $this->expression($x, $scope);
            // Faker is only there while a factory builds a row; elsewhere each value asks for it.
            if (!$this->async || $type==='const' || $type==='attributes') return [$type,$value];
            if ($type==='pick') [$type, $value] = ['str','fake.pick(&['.implode(', ', array_map(quote(...), $value)).']).to_string()'];
            if (str_starts_with($type, 'decimal:')) [$type, $value] = $this->number($type);
            if (preg_match('/(?<![\w:|])fake\b(?!::)/', (string)preg_replace('/crate::fake::faker\(\|fake\| (?:[^()]|(\((?:[^()]|(?1))*\)))*\)/', '', $value))) $value = "crate::fake::faker(|fake| $value)";
            return [$type,$value];
        } finally {
            $this->known = $known;
        }
    }

    private function expression(E $x, array $scope): array
    {
        try {
            return ['const', $this->constant($x)];
        } catch (NoRust $e) {
            if ($this->label && ($found=$this->ofRow($x, $scope))) return $found;
            $why = $e->getMessage();
        }
        // fake()->sentence is fake()->sentence().
        if ($x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier) {
            $on = $x->var instanceof E\MethodCall && $x->var->name instanceof Node\Identifier && in_array((string)$x->var->name, ['unique','optional'], true) ? $x->var->var : $x->var;
            if ($on instanceof E\FuncCall && $on->name instanceof Node\Name && class_basename((string)$on->name)==='fake' || $on instanceof E\PropertyFetch && $on->name instanceof Node\Identifier && (string)$on->name==='faker') return $this->typed(new E\MethodCall($x->var, $x->name), $scope);
        }
        // What the database and the configuration say now, but for what is secret.
        // The environment of the tests, whatever the one that writes the models.
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && class_basename((string)$x->name)==='config' && count($x->args)===1 && $this->quietly($x->args[0]->value)===['app.env']) return ['const','testing'];
        if ($x instanceof E\StaticCall && $x->class instanceof Node\Name && class_basename((string)$x->class)==='Schema' && $x->name instanceof Node\Identifier && in_array((string)$x->name, ['hasTable','hasColumn'], true)) return ['const',Illuminate\Support\Facades\Schema::{(string)$x->name}(...array_map(fn($arg)=>$this->constant($arg->value), $x->args))];
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && class_basename((string)$x->name)==='config' && $x->args && is_string($key=$this->quietly($x->args[0]->value)[0] ?? null) && !preg_match('/key|secret|password|token|salt|credential/i', $key) && (is_scalar($set=config($key)) || $set===null && (config()->has($key) || isset($x->args[1])))) return $set===null && !config()->has($key) ? $this->typed($x->args[1]->value, $scope) : ['const',$set];
        // static::$frozen ?: ..., of a property that nothing has set.
        if (($x instanceof E\Ternary && !$x->if || $x instanceof E\BinaryOp\Coalesce) && ($on=$x instanceof E\Ternary ? $x->cond : $x->left) instanceof E\StaticPropertyFetch && $on->class instanceof Node\Name && $on->name instanceof Node\VarLikeIdentifier) {
            if ($this->first($on, $this->self)===[null]) return $this->typed($x instanceof E\Ternary ? $x->else : $x->right, $scope);
        }
        if ($x instanceof E\Clone_) return $this->typed($x->expr, $scope);
        // A comparison is a value too.
        if (($x instanceof E\BooleanNot || $x instanceof E\Instanceof_ || $x instanceof E\Isset_ || $x instanceof E\Empty_ || $x instanceof E\BinaryOp && in_array($x->getOperatorSigil(), ['&&','||','===','!==','==','!=','<','<=','>','>='], true)
            || $x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array(class_basename((string)$x->name), ['is_null','blank','filled'], true)) && !isset($this->inside[spl_object_id($x)])) {
            $this->inside[spl_object_id($x)] = true;
            try { $test = $this->condition_($x, $scope); } finally { unset($this->inside[spl_object_id($x)]); }
            return in_array($test, ['true','false'], true) ? ['const',$test==='true'] : ['bool',$test];
        }
        if ($x instanceof E\ArrowFunction && !$this->reads($x)) return $this->typed($x->expr, $scope);
        if ($x instanceof E\Closure && !$this->reads($x)) foreach ($x->uses as $use) if ($use->byRef && isset(self::changes($x->stmts, $scope)[$use->var->name])) throw new NoRust('a closure that changes $'.$use->var->name.' of whoever gives it');
        if ($x instanceof E\Closure && !$this->reads($x)) return $this->block($x->stmts, $scope, 'a closure');
        $no = fn(?string $because = null)=>throw new NoRust($because ?? (new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($x));
        $text = function (E $x) use ($scope): string {
            [$type, $value] = $this->typed($x, $scope);
            return match ($type) { 'key'=>"$value.uuid.to_string()", 'const'=>is_scalar($value) ? quote((string)$value).'.to_string()' : throw new NoRust('text from a '.get_debug_type($value)), 'pick'=>'fake.pick(&['.implode(', ', array_map(quote(...), $value)).']).to_string()', 'str'=>$value, 'column:?i16','column:?i32','column:?i64'=>"$value.map(|value| value.to_string()).unwrap_or_default()", 'int','uuid','column:Uuid','column:String','column:i64','column:i32','column:Decimal','decimal'=>"$value.to_string()", 'date'=>"$value.to_string()", 'column:Date'=>"$value.to_string()", 'column:?String'=>"$value.unwrap_or_default()", 'column:?Uuid'=>"$value.map(|value| value.to_string()).unwrap_or_default()", default=>str_starts_with($type, 'enum:') || str_starts_with($type, 'column:') && in_array(substr($type, 7), $this->enums, true) ? "crate::fake::text(&$value)" : (str_starts_with($type, 'column:?') && in_array(substr($type, 8), $this->enums, true) ? "$value.map(|value| crate::fake::text(&value)).unwrap_or_default()" : throw new NoRust("text from a $type")) };
        };
        // match (true): one condition after another.
        if ($x instanceof E\Match_ && $this->quietly($x->cond)===[true]) {
            $chain = null;
            foreach (array_reverse($x->arms) as $arm) {
                if ($arm->conds===null) { $chain = $arm->body; continue; }
                $test = array_reduce(array_slice($arm->conds, 1), static fn($all, $one)=>new E\BinaryOp\BooleanOr($all, $one), $arm->conds[0]);
                $chain = new E\Ternary($test, $arm->body, $chain ?? throw new NoRust('a match that throws'));
            }
            return $this->typed($chain, $scope);
        }
        if ($x instanceof E\Match_) {
            [$type, $value] = $this->typed($x->cond, $scope);
            $enum = str_starts_with($type, 'enum:') ? substr($type, 5) : null;
            if (!$enum && !in_array($type, ['str','int'], true)) $no();
            $arms = []; $rest = null; $asked = $type;
            foreach ($x->arms as $arm) {
                $found = $arm->body instanceof E\Throw_ ? null : $this->typed($arm->body, $scope);
                if ($arm->conds===null) { $rest = $found ?? ['const',null]; continue; }
                $cases = array_map(function (E $cond) use ($enum): string {
                    $case = $this->constant($cond);
                    if ($enum && !$case instanceof BackedEnum) $case = $enum::from($case);
                    return $case instanceof BackedEnum ? $this->enum($enum).'::'.self::variant($case->name) : (is_int($case) ? "{$case}_i64" : quote((string)$case));
                }, $arm->conds);
                $arms[implode(' | ', $cases)] = $found ?? throw new NoRust('a match that throws');
            }
            if ($rest) $arms['_'] = $rest;
            // Lists to pick from: slices.
            if (!array_filter($arms, static fn($one)=>$one[0]!=='const' || !is_array($one[1]) || !array_is_list($one[1]) || array_filter($one[1], static fn($item)=>!is_string($item)))) {
                $type = 'picks'; $written = array_map(static fn($one)=>'&['.implode(', ', array_map(quote(...), $one[1])).'][..]', $arms);
            } else [$type, $written] = $this->same($arms);
            $on = $type!=='' && str_ends_with($value, '.clone()') && !$enum ? substr($value, 0, -8).'.as_str()' : ($asked==='str' && preg_match('/\.to_(?:string|(?:ascii_)?(?:lowercase|uppercase)|owned)\(\)$|^crate::fake::cut\(/', $value) ? $value.'.as_str()' : $value);
            return [$type, "match $on { ".implode(', ', array_map(static fn($case, $value)=>"$case => $value", array_keys($written), $written)).' }'];
        }
        // What a method of an enum says of each case.
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && ($on=$this->case($x->var, $scope))) {
            $enum = $on[0]; $says = [];
            foreach ($enum::cases() as $case) {
                try { $says[$case->name] = $case->{(string)$x->name}(...array_map(fn($arg)=>$this->constant($arg->value), $x->args)); } catch (NoRust $e) { throw $e; } catch (Throwable) { $no(); }
            }
            $count = array_count_values(array_map(static fn($one)=>json_encode($one), $says)); arsort($count);
            $rest = array_key_first($count); $arms = [];
            foreach ($says as $case=>$one) if (json_encode($one)!==$rest) $arms[$this->enum($enum).'::'.self::variant($case)] = ['const',$one]; else $other = ['const',$one];
            if (!$arms) return $other;
            $arms['_'] = $other;
            [$type, $written] = array_filter($says, is_array(...)) ? ['json',array_map(static fn($one)=>'json!('.self::json($one[1]).')', $arms)] : $this->same($arms);
            return [$type, "match {$on[1]} { ".implode(', ', array_map(static fn($case, $value)=>"$case => $value", array_keys($written), $written)).' }'];
        }
        if ($x instanceof E\NullsafeMethodCall && $x->var instanceof E\PropertyFetch && ($found=$this->typed($x->var, $scope)) && str_starts_with($found[0], 'column:?') && in_array(substr($found[0], 8), $this->enums, true)) {
            $there = self::fresh($scope);
            [$type, $value] = $this->typed(new E\MethodCall(new E\Variable('its value'), $x->name, $x->args), ['its value'=>['column:'.substr($found[0], 8),$there]]+$scope);
            if ($type!=='const' && $type[0]!=='?') return ["?$type", "{$found[1]}.map(|$there| $value)"];
        }
        if ($x instanceof E\UnaryMinus) { [$type, $value] = $this->typed($x->expr, $scope); return in_array($type, ['int','float'], true) ? [$type, "-$value"] : $no(); }
        if ($x instanceof E\ArrayDimFetch && $x->dim && !($x->var instanceof E\Variable && ($scope[$x->var->name][0] ?? '')==='attributes')) {
            $list = $this->quiet($x->var);
            if ($x->dim instanceof E\FuncCall && class_basename((string)$x->dim->name)==='array_rand' && is_array($list) && $list==$this->quiet($x->dim->args[0]->value)) return $this->picked(array_values($list)) ?? $no();
            $index = $this->typed($x->dim, $scope);
            // A list by name: ['ES'=>'EUR', ...][$country]
            $names = is_array($list) ? $list : ($this->label && ($found=$this->typed($x->var, $scope))[0]==='const' && is_array($found[1]) ? $found[1] : null);
            if ($names && !array_is_list($names) && !array_filter($names, static fn($one)=>!is_string($one)) && !array_filter(array_keys($names), is_int(...)) && $index[0]!=='const') {
                $arms = '';
                foreach ($names as $key=>$one) $arms .= quote($key).' => '.quote($one).'.to_string(), ';
                return ['str','match '.$text($x->dim).".as_str() { {$arms}other => panic!(\"no `{other}` in the list\") }"];
            }
            $at = $index[0]==='int' ? "usize::try_from({$index[1]}).expect(\"an index\")" : ($index[0]==='const' && is_int($index[1]) && $index[1]>=0 ? (string)$index[1] : $no());
            if (is_array($list) && array_is_list($list) && $list && !array_filter($list, static fn($one)=>!is_string($one))) return ['str','['.implode(', ', array_map(quote(...), $list))."][$at].to_string()"];
            $of = $this->typed($x->var, $scope);
            if ($of[0]==='const' && is_string($of[1]) || $of[0]==='str') return ['str', ($of[0]==='const' ? quote($of[1]) : preg_replace('/\.clone\(\)$/', '', $of[1])).".chars().nth($at).map(String::from).unwrap_or_default()"];
            $no();
        }
        if ($x instanceof E\New_ && $x->class instanceof Node\Name && is_subclass_of((string)$x->class, JsonSerializable::class) && str_starts_with((string)$x->class, 'App\\')) return $this->data($x, $scope);

        if ($x instanceof E\Variable) return is_string($x->name) && isset($scope[$x->name]) ? $scope[$x->name] : $no();
        // $attributes['sent_at'] in a definition: what the row ends up with for that column.
        if ($x instanceof E\ArrayDimFetch && $x->dim && $x->var instanceof E\Variable && ($scope[$x->var->name][0] ?? '')==='attributes') {
            $name = $this->constant($x->dim);
            $field = $this->siblings[$name] ?? throw new NoRust("it reads $name, which the definition does not give before");
            // PHP gives a closure what the array says; the row has what its cast stored.
            if (($class=array_search($this->self, $this->makers, true))!==false && $this->recasts($this->models[$class], $name)) throw new NoRust("it reads $name, which a cast changes");
            $this->shared[$name] = true;
            return ['column:'.($field['nullable'] ? '?' : '').$field['type'], self::ident($name).'.clone()'];
        }
        if ($this->async && ($found=$this->asked($x, $scope))) return $found;
        if ($x instanceof E\AssignOp\Coalesce) {
            if ($x->var instanceof E\StaticPropertyFetch) {
                $first = $this->first($x->var, $this->self, $x) ?? throw new NoRust('it reads a static property that something else sets');
                if ($first!==[null]) return ['const',$first[0]];
            }
            $found = $this->typed($x->expr, $scope);
            // static::$password ??= Hash::make('password'): the rows that PHP makes have the same hash.
            if ($found[0]==='password' && getenv('LARAVEL_TEST_MODELS_EVENTS')==='php' && $x->var instanceof E\StaticPropertyFetch && ($class=self::holder($x->var, $this->self))) {
                return ['password',"crate::backend::password($found[1], ".quote("$class::{$x->var->name}").')'];
            }
            return $found;
        }
        if ($x instanceof E\Cast\String_) {
            $found = $this->typed($x->expr, $scope);
            return str_starts_with($found[0], 'found:') || in_array($found[0], ['uuid','column:Uuid','column:String','str'], true) || $this->async && in_array($found[0], ['column:?Uuid','column:?String'], true) ? $found : ['str', $text($x->expr)];
        }
        if ($x instanceof E\BinaryOp\Coalesce && $this->async && !isset($this->inside[spl_object_id($x)])) {
            // A closure cannot wait: a match can.
            $this->inside[spl_object_id($x)] = true;
            try { [$type, $rust] = $this->expression($x, $scope); } finally { unset($this->inside[spl_object_id($x)]); }
            return [$type, is_string($rust) && preg_match('/^(.*?)\.unwrap_or_else\(\|\| (.*\.await.*)\)$/s', $rust, $parts) ? "match {$parts[1]} { Some(value) => value, None => {$parts[2]} }" : $rust];
        }
        if ($x instanceof E\BinaryOp\Coalesce) {
            [$left, $right] = [$this->typed($x->left, $scope), $this->typed($x->right, $scope)];
            if ($left===['const',null]) return $right;
            if ($left[0]==='str') return $left;
            if ($left[0]==='?str' && $right[0]==='?str') return ['?str',"{$left[1]}.or_else(|| {$right[1]})"];
            if ($left[0]==='?json' && $right[0]==='const' && is_array($right[1])) return ['json',"{$left[1]}.unwrap_or_else(|| json!(".self::json($right[1]).'))'];
            if ($left[0]==='?str' && in_array($right[0], ['str','uuid'], true)) return ['str',"{$left[1]}.unwrap_or_else(|| ".$text($x->right).')'];
            if (str_starts_with($left[0], '?enum:') && $right[0]==='const' && $right[1] instanceof BackedEnum) return [substr($left[0], 1), "{$left[1]}.unwrap_or(".$this->enum($right[1]::class).'::'.self::variant($right[1]->name).')'];
            if (str_starts_with($left[0], '?found:') || $left[0][0]==='?' && str_starts_with($right[0], 'found:')) $no();
            if (str_starts_with($left[0], 'column:') && $left[0][7]!=='?') return $left;
            if (str_starts_with($left[0], 'column:?')) {
                $type = substr($left[0], 8);
                if ($right===['const',null]) return $left;
                if ($type==='Timestamp' && $right[0]==='zoned') return ["column:$type", "{$left[1]}.unwrap_or_else(|| crate::dates::stored(&{$right[1]}))"];
                if ($right[0]==="column:?$type") return [$left[0], "{$left[1]}.or({$right[1]})"];
                if ($right[0]==="column:$type") return [$right[0], "{$left[1]}.unwrap_or({$right[1]})"];
                if ($type==='String' && ($right[0]==='str' || $right[0]==='const' && is_string($right[1]))) return ['str',"{$left[1]}.unwrap_or_else(|| ".$text($x->right).')'];
                if (in_array($type, ['i16','i32','i64'], true) && $right[0]==='int') return ['int', "{$left[1]}.map(i64::from).unwrap_or({$right[1]})"];
                if (in_array($type, ['i16','i32','i64'], true) && is_int($right[1])) return ["column:$type", "{$left[1]}.unwrap_or({$right[1]})"];
                $no();
            }
            if ($left[0][0]!=='?') $no();
            $type = substr($left[0], 1);
            if (str_starts_with($type, 'model:') && $right[0]===$type && str_contains($right[1], '.await')) return [$type, "match {$left[1]} { Some(row) => row, None => {$right[1]} }"];
            if ($right[0]==='const') return [$type, $type==='str' ? "{$left[1]}.unwrap_or_else(|| ".$text($x->right).')' : (in_array($type, ['int','bool'], true) && is_scalar($right[1]) ? "{$left[1]}.unwrap_or(".var_export($right[1], true).')' : $no())];
            return $right[0]===$type ? [$type, "{$left[1]}.unwrap_or_else(|| {$right[1]})"] : $no();
        }
        if ($x instanceof E\Cast\Int_) { $found = $this->typed($x->expr, $scope); return in_array($found[0], ['int','column:i64','column:i32'], true) || str_starts_with($found[0], 'found:') ? ($found[0]==='column:i32' ? ['int',"i64::from({$found[1]})"] : ($found[0]==='column:i64' ? ['int',$found[1]] : $found)) : ($found[0]==='str' ? ['int',"crate::fake::whole(&{$found[1]})"] : ($found[0]==='float' ? ['int',"({$found[1]}) as i64"] : $no())); }
        if ($x instanceof E\Cast\Bool_ && ($found=$this->typed($x->expr, $scope)) && in_array($found[0], ['bool','column:bool','int','column:i64'], true)) return ['bool',str_contains($found[0], 'bool') ? $found[1] : "({$found[1]}) != 0"];
        if ($x instanceof E\PropertyFetch && $x->var instanceof E\Variable && $x->name instanceof Node\Identifier && isset($scope[$x->var->name])) {
            [$type, $rust] = $scope[$x->var->name];
            if (str_starts_with($type, 'enum:') && (string)$x->name==='value') return [$type, $rust];
            if ($type==='morph' && (string)$x->name==='uuid') return ['uuid',"$rust.uuid"];
            if ($type==='morph' && (string)$x->name==='id' && !array_filter($scope[$x->var->name][2] ?? ['*'], fn($one)=>$one==='*' || isset($this->models[$one]['fields']['uuid']) || $this->models[$one]['fields'][$this->models[$one]['key']]['type']!=='Uuid')) return ['uuid',"$rust.uuid"];
            // Only a model with a number for its key has one here; PHP asks which model it is first.
            if ($type==='morph' && (string)$x->name==='id') return ['?int',"$rust.id"];
            if ($type==='zoned' && in_array((string)$x->name, ['year','month','day'], true)) return ['int',"i64::from($rust.{$x->name}())"];
            if (str_starts_with($type, 'model:')) {
                if ($shown=$this->shown($this->models[substr($type, 6)], (string)$x->name, preg_replace('/\.clone\(\)$/', '', $rust))) return $shown;
                $field = $this->models[substr($type, 6)]['fields'][(string)$x->name] ?? $no();
                return ['column:'.($field['nullable'] ? '?' : '').$field['type'], $this->showsDay($this->models[substr($type, 6)], $field, "$rust.".self::ident($field['field']).'.clone()', $field['nullable'])];
            }
        }
        if ($x instanceof E\NullsafePropertyFetch && $x->var instanceof E\Variable && (string)$x->name==='value' && str_starts_with($scope[$x->var->name][0] ?? '', '?enum:')) return $scope[$x->var->name];
        if (($x instanceof E\PropertyFetch || $x instanceof E\NullsafePropertyFetch) && $x->name instanceof Node\Identifier && ($x->var instanceof E\PropertyFetch || $x->var instanceof E\MethodCall)) {
            [$type, $value] = $this->typed($x->var, $scope);
            if ((string)$x->name==='value' && (str_starts_with($type, 'enum:') || str_starts_with($type, 'column:') && in_array(ltrim(substr($type, 7), '?'), $this->enums, true))) return [$type, $value];
            if (in_array($type, ['column:?Json<Value>','column:Json<Value>'], true) && $x->var instanceof E\PropertyFetch && $x->var->var instanceof E\Variable && str_starts_with($scope[$x->var->var->name][0] ?? '', 'model:')) {
                // A field of the data object that its cast makes.
                $data = explode(':', (string)($this->models[substr($scope[$x->var->var->name][0], 6)]['model']->getCasts()[(string)$x->var->name] ?? ''))[0];
                if (!is_subclass_of($data, 'Spatie\\LaravelData\\Data') || !property_exists($data, (string)$x->name)) $no();
                $property = new ReflectionProperty($data, (string)$x->name);
                foreach ([...$property->getAttributes(),...(new ReflectionClass($data))->getAttributes()] as $attribute) if (str_contains($attribute->getName(), 'Map')) $no();
                $value = preg_replace('/\.clone\(\)$/', '', $value);
                $field = ($type==='column:?Json<Value>' ? "$value.as_ref().and_then(|data| data.get(" : "$value.get(").quote((string)$x->name).')'.($type==='column:?Json<Value>' ? ')' : '');
                return match ($property->getType() instanceof ReflectionNamedType ? $property->getType()->getName() : '') {
                    'string'=>['?str',"$field.and_then(Value::as_str).map(String::from)"], 'int'=>['?int',"$field.and_then(Value::as_i64)"], 'bool'=>['?bool',"$field.and_then(Value::as_bool)"],
                    'array'=>['?json',"$field.filter(|value| !value.is_null()).cloned()"], default=>$no(),
                };
            }
        }
        if ($x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier && in_array((string)$x->name, ['year','month','day'], true) && !$x->var instanceof E\Variable && ($on=$this->typed($x->var, $scope))[0]==='zoned') return ['int',"i64::from({$on[1]}.{$x->name}())"];
        if ($x instanceof E\Ternary && !$x->if) {
            // `?:` also turns down an empty text and "0".
            [$left, $right] = [$this->typed($x->cond, $scope), $this->typed($x->else, $scope)];
            return $left[0]==='str' && $right===['const',null] ? ['?str',"Some({$left[1]}).filter(|text| !text.is_empty() && text != \"0\")"] : $no();
        }
        if ($x instanceof E\Ternary && ($narrow=$this->narrowed($x->cond, $scope)) && $this->folded($x->cond, $scope)===null) {
            [$there, $gone] = $narrow[2] ? [$x->if,$x->else] : [$x->else,$x->if];
            [$type, $written] = $this->same([$this->typed($there, $narrow[1]), $this->typed($gone, $scope)]);
            return $written[1]==='None' && str_starts_with($written[0], 'Some(') ? [$type, "{$narrow[0]}.map(|{$narrow[3]}| ".substr($written[0], 5, -1).')'] : [$type, "match {$narrow[0]} { Some({$narrow[3]}) => { {$written[0]} } None => { {$written[1]} } }"];
        }
        if ($x instanceof E\Ternary) {
            if (($known=$this->folded($x->cond, $scope))!==null) return $this->typed($known ? $x->if : $x->else, $scope);
            $condition = $this->condition_($x->cond, $scope);
            [$type, $written] = $this->same([$this->typed($x->if, $scope), $this->typed($x->else, $scope)]);
            return [$type, "if $condition { {$written[0]} } else { {$written[1]} }"];
        }
        if ($x instanceof E\BinaryOp\Mod) {
            [$left, $right] = [$this->typed($x->left, $scope), $this->typed($x->right, $scope)];
            return $left[0]==='int' && ($right[0]==='int' || is_int($right[1])) ? ['int',"({$left[1]} % {$right[1]})"] : $no();
        }
        if ($x instanceof E\BinaryOp\Concat || $x instanceof Node\Scalar\InterpolatedString) {
            $format = ''; $values = []; $parts = [];
            if ($x instanceof E\BinaryOp\Concat) {
                for ($at=$x;$at instanceof E\BinaryOp\Concat;$at=$at->left) array_unshift($parts, $at->right);
                array_unshift($parts, $at);
            } else foreach ($x->parts as $part) $parts[] = $part instanceof Node\InterpolatedStringPart ? new S\String_($part->value) : $part;
            foreach ($parts as $part) {
                [$type, $value] = $this->typed($part, $scope);
                if ($type==='const') $format .= strtr((string)$value, ['{'=>'{{','}'=>'}}']);
                elseif (in_array($type, ['str','int','uuid','date','column:Uuid','column:String','column:i64','column:i32','column:Decimal','decimal'], true)) { $format .= '{}'; $values[] = $value; }
                elseif ($type==='pick' || str_starts_with($type, 'enum:') || str_starts_with($type, 'column:')) { $format .= '{}'; $values[] = $text($part); }
                else throw new NoRust("text from a $type");
            }
            return ['str', 'format!('.implode(', ', [quote($format),...$values]).')'];
        }
        if ($x instanceof E\BinaryOp\Plus || $x instanceof E\BinaryOp\Minus || $x instanceof E\BinaryOp\Mul) {
            $sides = []; $kinds = [];
            foreach ([$x->left,$x->right] as $side) $kinds[] = $this->typed($side, $scope);
            if (array_filter($kinds, static fn($one)=>in_array($one[0], ['float','decimal','column:Decimal','column:f64'], true) || str_starts_with($one[0], 'decimal:') || $one[0]==='const' && is_float($one[1]))) return ['float','('.implode(' '.$x->getOperatorSigil().' ', array_map(fn($one)=>$this->real(...$one), $kinds)).')'];
            foreach ([$x->left,$x->right] as $side) { [$type, $value] = $this->typed($side, $scope); $sides[] = in_array($type, ['int','column:i64'], true) ? $value : ($type==='column:i32' ? "i64::from($value)" : ($type==='const' && is_int($value) ? "{$value}_i64" : $no())); }
            return ['int', '('.implode(' '.$x->getOperatorSigil().' ', $sides).')'];
        }
        if ($x instanceof E\BinaryOp\Div && !$this->quietly($x->right)) return ['float','('.$this->real(...$this->typed($x->left, $scope)).' / '.$this->real(...$this->typed($x->right, $scope)).')'];
        if ($x instanceof E\BinaryOp\Div && ($by=$this->quietly($x->right)) && is_numeric($by[0]) && $by[0]!=0) return ['float','('.$this->real(...$this->typed($x->left, $scope)).' / '.var_export((float)$by[0], true).')'];
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && ($x->var instanceof E\Variable && isset($scope[$x->var->name])) && in_array((string)$x->name, ['getAttribute','getKey'], true) && $scope[$x->var->name][0]==='morph') {
            // The column says which of its keys it holds.
            if ((string)$x->name==='getKey') return ['key',$scope[$x->var->name][1]];
            return $this->quietly($x->args[0]->value)===['uuid'] ? ['uuid',"{$scope[$x->var->name][1]}.uuid"] : $no();
        }
        if ($x instanceof E\Array_) {
            $list = array_is_list(array_map(static fn($item)=>$item?->key, $x->items)) && !array_filter($x->items, static fn($item)=>$item?->key);
            $written = [];
            foreach ($x->items as $item) {
                if (!$item || $item->unpack) $no('an unpacked array');
                [$type, $value] = $this->typed($item->value, $scope);
                $value = match (true) { $type==='const'=>self::json($value), $type==='json'=>str_starts_with($value, 'json!(') ? substr($value, 6, -1) : $value, in_array(ltrim($type, '?'), ['str','int','bool','uuid','float'], true) || str_starts_with(ltrim($type, '?'), 'enum:') || in_array($type, ['column:String','column:?String','column:Uuid','column:?Uuid'], true)=>$value, $type==='pick'=>$text($item->value), default=>throw new NoRust("a $type in JSON") };
                $written[] = $list ? $value : quote((string)$this->constant($item->key)).": $value";
            }
            return ['json', 'json!('.($list ? '[' : '{').implode(', ', $written).($list ? ']' : '}').')'];
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name) {
            $args = array_map(static fn($arg)=>$arg->value, $x->args);
            // Of what the application's own methods give as constants.
            if (in_array($pure=class_basename((string)$x->name), self::PURE, true) && $args && !array_filter($x->args, static fn($arg)=>$arg->unpack || $arg->name)) {
                try { $all = array_map(fn($arg)=>$this->typed($arg, $scope), $args); if (!array_filter($all, static fn($one)=>$one[0]!=='const')) return ['const',$pure(...array_column($all, 1))]; } catch (Throwable) {}
            }
            switch ($name = class_basename((string)$x->name)) {
                case 'now': return $args ? $no() : ['zoned','crate::dates::now()'];
                case 'today': return $args ? $no() : ['zoned','crate::dates::start_of_day(crate::dates::now())'];
                case 'date': return count($args)===1 && $this->constant($args[0])==='Y' ? ['int','i64::from(crate::dates::now().year())'] : $no();
                case 'intdiv':
                    [$left, $right] = [$this->typed($args[0], $scope), $this->typed($args[1], $scope)];
                    return $left[0]==='int' && ($right[0]==='int' || is_int($right[1])) ? ['int',"({$left[1]} / {$right[1]})"] : $no();
                case 'random_int': return is_int($from=$this->constant($args[0])) && is_int($to=$this->constant($args[1])) ? ['int',"fake.number::<i64>($from..=$to)"] : $no();
                case 'array_rand': return ($list=$this->constant($args[0])) && is_array($list) && count($args)===1 && array_is_list($list) ? ['int','fake.number::<i64>(0..='.(count($list)-1).')'] : $no();
                case 'strpos': case 'strrpos': return count($args)===2 && is_string($find=$this->quietly($args[1])[0] ?? null) ? ['?place', $text($args[0]).'.'.($name==='strpos' ? 'find' : 'rfind').'('.quote($find).').and_then(|at| i64::try_from(at).ok())'] : $no();
                case 'substr':
                    // What strpos() gives is false where there is none, and false is 0.
                    $at = array_map(function (E $arg) use ($scope, $no): string { [$type, $value] = $this->typed($arg, $scope); return $type==='const' && is_int($value) ? (string)$value : ($type==='int' ? $value : ($type==='?place' ? "$value.unwrap_or(0)" : $no())); }, array_slice($args, 1));
                    return ['str','crate::fake::cut(&'.$text($args[0]).', '.($at[0] ?? $no()).', '.(isset($at[1]) ? "Some({$at[1]})" : 'None').')'];
                case 'in_array':
                    $list = $this->constant($args[1]);
                    if (!is_array($list) || !$list || array_filter($list, static fn($one)=>!is_string($one))) $no();
                    return ['bool','['.implode(', ', array_map(quote(...), $list)).'].contains(&'.$text($args[0]).'.as_str())'];
                case 'str_replace': return is_string($gone=$this->constant($args[0])) && is_string($new=$this->constant($args[1])) ? ['str',$text($args[2]).'.replace('.quote($gone).', '.quote($new).')'] : $no();
                case 'method_exists':
                    [$type, $on] = $this->typed($args[0], $scope);
                    $on = $type==='const' && is_string($on) ? $on : (preg_match('/^(?:model|row):(.+)$/', $type, $of) ? $of[1] : $no());
                    return ['const',method_exists($on, (string)$this->constant($args[1]))];
                case 'get_class':
                    [$type] = $args ? $this->typed($args[0], $scope) : [''];
                    return preg_match('/^(?:model|row):(.+)$/', $type, $of) ? ['const',$of[1]] : $no();
                case 'rand': case 'mt_rand': return count($args)===2 && is_int($from=$this->constant($args[0])) && is_int($to=$this->constant($args[1])) ? ['int',"fake.number::<i64>($from..=$to)"] : $no();
                case 'tap':
                    // tap(X::factory()->create(), fn (X $x) => ...): that row, after what the closure does.
                    $does = $args[1] ?? null;
                    if (!$this->async || !$does instanceof E\ArrowFunction && !$does instanceof E\Closure || count($does->params)!==1) $no();
                    [$type, $value] = $this->typed($args[0], $scope);
                    if (!str_starts_with($type, 'model:')) $no();
                    $row = $does->params[0]->var->name; $local = $this->local($row, $scope);
                    $inner = [$row=>[$type,"$local.clone()"]]+$scope;
                    $lines = $this->statements($does instanceof E\Closure ? $does->stmts : [new T\Expression($does->expr)], $inner, 'tap', $returned);
                    if ($returned) $no();
                    return [$type,"{ let $local = $value; $lines$local }"];
                case 'bcrypt': return ['password', quote((string)$this->constant($args[0]))];
                case 'round':
                    [$type, $value] = $this->typed($args[0], $scope);
                    $places = isset($args[1]) ? $this->constant($args[1]) : 0;
                    return ['float','crate::fake::rounded('.$this->real($type, $value).", $places)"];
                case 'max': case 'min':
                    if (count($args)!==2) $no();
                    return ['float','('.$this->real(...$this->typed($args[0], $scope)).')'.".$name(".$this->real(...$this->typed($args[1], $scope)).')'];
                case 'time': return ['int','laravel::now().timestamp().as_second()'];
                case 'number_format':
                    [$places, $point, $between] = array_map(fn(int $at, mixed $else)=>isset($args[$at]) ? $this->constant($args[$at]) ?? $else : $else, [1,2,3], [0,'.',',']);
                    return ['str','crate::fake::grouped('.$this->real(...$this->typed($args[0], $scope)).', '.(int)$places.', '.quote((string)$point).', '.quote((string)$between).')'];
                case 'uniqid': return $args ? $no('uniqid() with a prefix') : ['str','crate::fake::hex(fake, 13)'];
                case 'sprintf':
                    // %s, %d and numbers with zeros before them, each with its argument. PHP ignores those that are left.
                    $format = $this->constant($args[0]); $values = []; $left = array_slice($args, 1);
                    if (preg_match('/^([^%]*)%0(\d+)([xX])([^%]*)$/', $format, $hex) && isset($args[1])) return ['str','format!('.quote(strtr($hex[1], ['{'=>'{{','}'=>'}}']).'{:0'.$hex[2].$hex[3].'}'.strtr($hex[4], ['{'=>'{{','}'=>'}}'])).', '.(($number=$this->typed($args[1], $scope))[0]==='int' ? $number[1] : $no()).')'];
                    $number = fn(E $arg, array $one)=>match (true) {
                        $one[0]==='const'=>$one[1]===null || is_scalar($one[1]) ? (int)$one[1].'_i64' : $no(),
                        in_array($one[0], ['column:?i64','column:?i32','column:?i16'], true)=>"{$one[1]}.map(i64::from).unwrap_or(0)",
                        in_array($one[0], ['str','column:String','column:?String'], true)=>'crate::fake::whole(&'.$text($arg).')',
                        default=>self::integer($one) ?? $no(),
                    };
                    $format = preg_replace_callback('/%(?:%|s|(?:0(\d+))?d)?|[{}]/', function (array $at) use (&$left, &$values, $number, $text, $scope, $no): string {
                        if ($at[0]==='%%' || $at[0]==='{' || $at[0]==='}') return $at[0]==='%%' ? '%' : $at[0].$at[0];
                        $arg = $at[0]==='%' ? $no() : array_shift($left) ?? $no();
                        $one = $this->typed($arg, $scope);
                        $values[] = str_ends_with($at[0], 'd') ? $number($arg, $one) : ($one[0]==='const' && ($one[1]===null || is_scalar($one[1])) ? quote((string)$one[1]) : $text($arg));
                        return isset($at[1]) ? "{:0$at[1]}" : '{}';
                    }, $format);
                    return ['str','format!('.implode(', ', [quote($format),...$values]).')'];
                case 'md5': case 'sha1': return ['str',$this->digest($name, $text($args[0]))];
                case 'basename': return ['str','std::path::Path::new(&'.$text($args[0]).').file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()'];
                case 'trim': case 'ltrim': case 'rtrim':
                    $how = ['trim'=>'trim_matches','ltrim'=>'trim_start_matches','rtrim'=>'trim_end_matches'][$name];
                    $marks = isset($args[1]) ? $this->constant($args[1]) : " \n\r\t\v\0";
                    if (!is_string($marks) || str_contains($marks, '..')) $no();
                    return ['str', $text($args[0]).($name==='trim' && !isset($args[1]) ? '.trim().to_string()' : ".$how(|mark| ".self::text_($marks).'.contains(mark)).to_string()')];
                case 'strip_tags': return count($args)===1 ? ['str','crate::fake::without_tags(&'.$text($args[0]).')'] : $no();
                case 'collect': return !$args ? ['const',[]] : $no();
                // Characters that a regular expression removes one by one: the ones it removes from the Latin alphabets.
                case 'preg_replace':
                    $patterns = (array)$this->constant($args[0]);
                    if (count($args)!==3 || $this->constant($args[1])!=='' || array_filter($patterns, static fn($pattern)=>!preg_match('~^(.)\[(?:\\\\.|[^\]\\\\])+\]\+?\1[iu]*$~u', $pattern))) $no();
                    $gone = '';
                    for ($code=0x20;$code<0x250;$code++) if (preg_replace($patterns, '', mb_chr($code))==='') $gone .= mb_chr($code);
                    return ['str','crate::fake::without(&'.$text($args[2]).', '.quote($gone).')'];
                case 'strtoupper': return ['str', $text($args[0]).'.to_ascii_uppercase()'];
                case 'strtolower': return ['str', $text($args[0]).'.to_ascii_lowercase()'];
                case 'mb_strtoupper': return ['str', $text($args[0]).'.to_uppercase()'];
                case 'mb_strtolower': return ['str', $text($args[0]).'.to_lowercase()'];
                case 'hash': return ['str',$this->digest((string)$this->constant($args[0]), $text($args[1]))];
                case 'str_pad':
                    if (count($args)<4 || !$args[3] instanceof E\ConstFetch || strtoupper((string)$args[3]->name)!=='STR_PAD_LEFT' && !str_ends_with(strtoupper((string)$args[3]->name), 'STR_PAD_LEFT') || strlen($fill=(string)$this->constant($args[2]))!==1) $no();
                    return ['str','format!('.quote('{:'.$fill.'>'.(int)$this->constant($args[1]).'}').', '.$text($args[0]).')'];
                case 'implode':
                    if (($list=$args[1] ?? null) instanceof E\Array_ && is_string($by=$this->quietly($args[0])[0] ?? null)) {
                        $format = $values = [];
                        foreach ($list->items as $item) { $known = $this->quietly($item->value); $format[] = $known ? strtr((string)$known[0], ['{'=>'{{','}'=>'}}']) : '{}'; if (!$known) $values[] = $text($item->value); }
                        return ['str','format!('.implode(', ', [quote(implode(strtr($by, ['{'=>'{{','}'=>'}}']), $format)),...$values]).')'];
                    }
                    // implode(', ', fake()->words(5))
                    $words = $args[1] ?? null;
                    if ($words instanceof E\MethodCall && $words->name instanceof Node\Identifier && (string)$words->name==='words' && count($words->args)<2 && is_string($by=$this->quietly($args[0])[0] ?? null)) return ['str','(0..'.(int)(isset($words->args[0]) ? $this->constant($words->args[0]->value) : 3).').map(|_| fake.word()).collect::<Vec<String>>().join('.quote($by).')'];
                    // implode(' ', array_map(fn () => fake()->word(), range(1, 3)))
                    $map = $args[1] ?? null;
                    if ($this->constant($args[0])===' ' && $map instanceof E\FuncCall && class_basename((string)$map->name)==='array_map' && $map->args[0]->value instanceof E\ArrowFunction && $map->args[1]->value instanceof E\FuncCall && class_basename((string)$map->args[1]->value->name)==='range') {
                        $each = $map->args[0]->value->expr;
                        if ($each instanceof E\MethodCall && (string)$each->name==='word' && $this->constant($map->args[1]->value->args[0]->value)===1) return ['str','fake.words('.(int)$this->constant($map->args[1]->value->args[1]->value).')'];
                    }
            }
            // A function that the application declares.
            foreach ([(string)$x->name,class_basename((string)$x->name)] as $function) if (function_exists($function) && ($at=new ReflectionFunction($function))->getFileName() && $this->own($at->getFileName())) {
                $node = (new NodeFinder)->findFirst($this->tree($at->getFileName()), static fn(Node $node)=>$node instanceof T\Function_ && $node->getStartLine()===$at->getStartLine());
                if (!$node || $this->depth>4) $no();
                $inner = [];
                foreach ($node->params as $place=>$param) $inner[$param->var->name] = $this->typed($args[$place] ?? $param->default ?? throw new NoRust("$function() without an argument"), $scope);
                ++$this->depth;
                try { return $this->block($node->stmts, $inner, $function); } finally { --$this->depth; }
            }
            $no();
        }
        if ($x instanceof E\StaticCall && $x->class instanceof Node\Name && $x->name instanceof Node\Identifier) {
            [$on, $name] = [class_basename((string)$x->class), (string)$x->name];
            $args = array_map(static fn($arg)=>$arg->value, $x->args);
            // An enum column is that case already.
            if (in_array($name, ['from','tryFrom'], true) && count($args)===1 && ($made=$this->case($args[0], $scope)) && $made[0]===(string)$x->class) return ['enum:'.$made[0],$made[1]];
            // A text that the row stores: PHP throws too when it is none of the cases.
            if ($name==='from' && count($args)===1 && is_a((string)$x->class, BackedEnum::class, true) && $args[0] instanceof E\Variable && ($text_=$this->typed($args[0], $scope))[0]==='column:String') return ['enum:'.$x->class,'serde_json::from_value::<'.$this->enum((string)$x->class).">({$text_[1]}.into()).expect(\"a case of ".$this->enum((string)$x->class).'")'];
            if ($on==='Str') return match ($name) {
                'uuid','uuid7','orderedUuid'=>['uuid', $name==='uuid' ? 'fake.uuid()' : 'laravel::str::uuid7()'],
                'random'=>['str', 'fake.alphanumeric('.($args ? (int)$this->constant($args[0]) : 16).')'], 'ulid'=>['str','fake.ulid().to_string()'],
                'upper'=>['str', $text($args[0]).'.to_uppercase()'], 'lower'=>['str', $text($args[0]).'.to_lowercase()'],
                'slug'=>count($args)===1 ? ['str', 'laravel::str::Str::slug(laravel::str::Str::ascii('.$text($args[0]).'.as_str()).as_str())'] : $no(), default=>$no(),
            };
            if (in_array($on, ['Carbon','CarbonImmutable'], true) && $name==='parse' && count($args)===1 && !$this->quietly($args[0])) return ['zoned','crate::dates::parse(&'.$text($args[0]).')'];
            if ($on==='Hash' && $name==='make' && isset($args[0])) return ['password', quote((string)$this->constant($args[0]))];
            if (isset($this->models[(string)$x->class]) && method_exists((string)$x->class, $name) && ($this->async || (new ReflectionMethod((string)$x->class, $name))->isStatic()) && !in_array($name, ['factory','query'], true) && (new ReflectionMethod((string)$x->class, $name))->getDeclaringClass()->name===(string)$x->class) return $this->inlined((string)$x->class, $name, $args, $scope) ?? $no();
            if (in_array($on, ['self','static'], true)) return $this->inlined($this->self, $name, $args, $scope) ?? $no();
            if ($found = $this->queried($x)) return $found;
            if ($this->mine((string)$x->class) && !is_subclass_of((string)$x->class, Model::class)) return $this->inlined((string)$x->class, $name, $args, $scope) ?? $no();
            $no();
        }
        if ($found = $this->queried($x)) return $found;
        // app(Service::class)->method(): its code, when it is only expressions.
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && $x->var instanceof E\FuncCall && $x->var->name instanceof Node\Name && class_basename((string)$x->var->name)==='app' && count($x->var->args)===1 && is_string($service=$this->quietly($x->var->args[0]->value)[0] ?? null) && class_exists($service) && $this->mine($service)) return $this->inlined($service, (string)$x->name, array_map(static fn($arg)=>$arg->value, $x->args), $scope) ?? $no();
        if (!$x instanceof E\MethodCall || !$x->name instanceof Node\Identifier) $no($why==='not a constant' ? null : $why);
        $name = (string)$x->name;
        if ($x->var instanceof E\Variable && $x->var->name==='this') return $this->inlined($this->self, $name, array_map(static fn($arg)=>$arg->value, $x->args), $scope) ?? $no();
        [$unique, $base] = ['fake', $x->var];
        if ($base instanceof E\MethodCall && (string)$base->name==='optional' && ($base->var instanceof E\FuncCall || $base->var instanceof E\PropertyFetch)) {
            [$type, $value] = $this->typed(new E\MethodCall($base->var, $x->name, $x->args), $scope);
            if ($type==='pick') [$type, $value] = ['str','fake.pick(&['.implode(', ', array_map(quote(...), $value)).']).to_string()'];
            if (str_starts_with($type, 'decimal:')) { try { [$type, $value] = $this->number($type); } catch (NoRust) { $type = 'float'; } }
            if (!in_array($type, ['str','int','bool','uuid','zoned','date','decimal','float'], true)) $no();
            return ["?$type", 'if fake.boolean('.(int)(100*($base->args ? $this->constant($base->args[0]->value) : 0.5)).") { Some($value) } else { None }"];
        }
        if ($base instanceof E\MethodCall && (string)$base->name==='unique') [$unique, $base] = ['fake.unique()', $base->var];
        if ($base instanceof E\FuncCall && $base->name instanceof Node\Name && class_basename((string)$base->name)==='fake' && !$base->args || $base instanceof E\PropertyFetch && (string)$base->name==='faker') return $this->faked($name, $unique, array_map(static fn($arg)=>$arg->value, $x->args), $scope) ?? $no();
        [$type, $value] = $this->typed($x->var, $scope);
        $args = array_map(fn($arg)=>$this->typed($arg->value, $scope), $x->args);
        if ($type==='uuid' && $name==='toString') return ['uuid',$value];
        if ($this->label && str_starts_with($type, '?model:') && $name==='getMorphClass') return ['const', $this->models[substr($type, 7)]['model']->getMorphClass()];
        if ($type==='morph' && $name==='getMorphClass') return ['str',"$value.kind.to_string()"];
        if (str_starts_with($type, 'model:')) {
            $on = $this->models[substr($type, 6)];
            if ($name==='getMorphClass') return ['const', $on['model']->getMorphClass()];
            if ($name==='getKey') return ['column:'.$on['fields'][$on['key']]['type'], "$value.".self::ident($on['fields'][$on['key']]['field']).'.clone()'];
        }
        if ($type==='column:Date' && ($name==='toDateString' || $name==='format' && $args[0]===['const','Y-m-d'])) return ['date',$value];
        if ($type!=='zoned') $no();
        if (preg_match('/^(add|sub)(Second|Minute|Hour|Day|Week|Month|Year)s?(NoOverflow)?$/', $name, $move)) {
            $count = $args[0] ?? ['const',1];
            $count = $count[0]==='int' ? $count[1] : ($count[0]==='const' && is_int($count[1]) ? "{$count[1]}_i64" : $no());
            [$function, $unit] = [['add'=>'plus','sub'=>'minus'][$move[1]], strtolower($move[2]).'s'];
            // Carbon's months and years overflow: a month after January 31 is March 3.
            if (in_array($unit, ['months','years'], true) && empty($move[3])) return ['zoned', "crate::dates::overflowing($value, ".($move[1]==='sub' ? '-' : '').$count.($unit==='years' ? ' * 12' : '').')'];
            return ['zoned',"$value.$function(laravel::time::ToSpan::$unit($count))"];
        }
        return match ($name) {
            'startOfDay'=>['zoned',"crate::dates::start_of_day($value)"], 'startOfMonth'=>['zoned',"crate::dates::start_of_day($value.first_of_month().expect(\"a month\"))"],
            'endOfMonth'=>['zoned',"$value.last_of_month().and_then(|day| day.end_of_day()).expect(\"a month\")"], 'endOfDay'=>['zoned',"$value.end_of_day().expect(\"a day\")"],
            'startOfWeek'=>['zoned',"crate::dates::start_of_week($value)"], 'endOfWeek'=>['zoned',"crate::dates::start_of_week($value).plus(laravel::time::ToSpan::days(6)).end_of_day().expect(\"a day\")"],
            'toIso8601String'=>['str',"$value.strftime(\"%Y-%m-%dT%H:%M:%S%:z\").to_string()"],
            'copy','clone','toImmutable'=>['zoned',$value], 'utc'=>['zoned',"$value.with_time_zone(laravel::time::tz::TimeZone::UTC)"], 'toDateString'=>['date',"$value.date()"],
            'format'=>match ($format = $args[0][0]==='const' ? $args[0][1] : null) {
                'Y-m-d'=>['date',"$value.date()"], 'Y-m'=>['str',"$value.strftime(\"%Y-%m\").to_string()"], 'Y-m-d H:i:s'=>['zoned',$value], 'H:i','H:i:s'=>['str',"$value.strftime(\"".['H:i'=>'%H:%M','H:i:s'=>'%H:%M:%S'][$format]."\").to_string()"], 'Y'=>['str',"$value.year().to_string()"], default=>$no(),
            },
            default=>$no(),
        };
    }

    // [enum, Rust] of an expression that is a case of an enum.
    private function case(E $x, array $scope): ?array
    {
        if (!($x instanceof E\Variable && $x->name!=='this') && !($x instanceof E\PropertyFetch && $x->var instanceof E\Variable)) return null;
        try { [$type, $value] = $this->typed($x, $scope); } catch (NoRust) { return null; }
        if (str_starts_with($type, 'enum:')) return [substr($type, 5), $value];
        $enum = str_starts_with($type, 'column:') ? array_search(substr($type, 7), $this->enums, true) : false;
        return $enum ? [$enum, preg_replace('/\.clone\(\)$/', '', $value)] : null;
    }

    // [value] of a constant, and [] of anything else.
    private function quietly(E $x): array
    {
        try { return [$this->constants->evaluateDirectly($x)]; } catch (Throwable) { return []; }
    }

    // Whether something of that type is this constant when Rust has none: null, or what strpos() gives of a text that is not there.
    private static function none(string $type, mixed $constant): bool
    {
        return $type==='?place' ? $constant===false : ($type[0]==='?' || str_starts_with($type, 'column:?')) && $constant===null;
    }

    // $x === null and is_string($x) on something that may be null: [the value, the scope where it is there, whether that is when the test holds].
    private function narrowed(E $x, array $scope): ?array
    {
        $yes = $x instanceof E\BinaryOp\NotIdentical;
        if (($yes || $x instanceof E\BinaryOp\Identical) && in_array($this->quietly($x->right), [[null],[false]], true)) $on = $x->left;
        elseif ($x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array(class_basename((string)$x->name), ['is_string','is_numeric'], true)) [$on, $yes] = [$x->args[0]->value, true];
        else return null;
        if (!$on instanceof E\Variable || !isset($scope[$on->name])) return null;
        [$type, $rust] = $scope[$on->name];
        if ($x instanceof E\BinaryOp && !self::none($type, $this->quietly($x->right)[0])) return null;
        $kind = $type==='?place' ? 'int' : ($type[0]==='?' ? substr($type, 1) : (str_starts_with($type, 'column:?') ? 'column:'.substr($type, 8) : null));
        $there = self::fresh($scope);
        // The locals that say the same of whoever does not know that it is there: null for one that cannot be written.
        $far = [...($scope[$on->name][3] ?? []),is_string($rust) && $type[0]==='?' && $type!=='?place' && preg_match('/^((?:r#)?\w+)(?:\.clone\(\))?$/', $rust, $local) ? $local[1] : null];
        if ($kind!==null && $x instanceof E\FuncCall && class_basename((string)$x->name)==='is_numeric') return in_array($kind, ['int','column:i64','column:i32'], true) ? [$rust, [$on->name=>[$kind,$there,false,$far]]+$scope, true, $there, $on->name] : null;
        if ($kind===null || ($x instanceof E\FuncCall && !in_array($kind, ['str','column:String','uuid','column:Uuid'], true) && !in_array(substr($kind, 7), $this->enums, true))) return null;
        return [$rust, [$on->name=>[$kind, in_array($kind, ['int','bool','uuid','float'], true) ? $there : "$there.clone()",false,$far]]+$scope, $yes, $there, $on->name];
    }

    // Whether a closure uses what Laravel gives it.
    private function reads(E\ArrowFunction|E\Closure $x): bool
    {
        $names = array_map(static fn($param)=>$param->var->name, $x->params);
        return $names && (new NodeFinder)->findFirst($x instanceof E\ArrowFunction ? [$x->expr] : $x->stmts, static fn(Node $node)=>$node instanceof E\Variable && in_array($node->name, $names, true))!==null;
    }

    // Several branches as one type: [type, their Rust].
    private function same(array $found): array
    {
        $plain = function (array $one): array {
            [$type, $value] = $one;
            if (!is_string($type) || !str_starts_with($type, 'column:')) return $one;
            $maybe = $type[7]==='?'; $kind = substr($type, $maybe ? 8 : 7);
            $enum = array_search($kind, $this->enums, true);
            $to = ['String'=>'str','Uuid'=>'uuid','i64'=>'int','bool'=>'bool','Json<Value>'=>null][$kind] ?? ($enum ? "enum:$enum" : null);
            return $to===null ? $one : [($maybe ? '?' : '').$to, $value];
        };
        if (array_filter($found, static fn($one)=>!str_starts_with((string)$one[0], 'column:'))) $found = array_map($plain, $found);
        $kinds = array_values(array_unique(array_filter(array_map(static fn($one)=>$one[0]==='const' ? ($one[1]===null ? null : (is_string($one[1]) ? 'str' : (is_int($one[1]) ? 'int' : (is_bool($one[1]) ? 'bool' : ($one[1] instanceof BackedEnum ? 'enum:'.$one[1]::class : throw new NoRust('branches of several values')))))) : ltrim($one[0], '?'), $found))));
        $null = array_filter($found, static fn($one)=>$one===['const',null] || $one[0][0]==='?')!==[];
        if ($kinds && !array_diff($kinds, ['str','pick','uuid'])) $kind = 'str';
        elseif (count($kinds)===1) $kind = $kinds[0];
        else throw new NoRust('branches of several types: '.implode(', ', $kinds));
        $written = array_map(function (array $one) use ($kind, $null): string {
            [$type, $value] = $one;
            if ($type==='const' && $value===null) return 'None';
            if ($type[0]==='?') return $type==='?uuid' && $kind==='str' ? "$value.map(|value| value.to_string())" : $value;
            $rust = match (true) {
                $type==='const' && $value instanceof BackedEnum=>$this->enum($value::class).'::'.self::variant($value->name),
                $type==='const' && is_string($value)=>quote($value).'.to_string()', $type==='const' && is_int($value)=>"{$value}_i64", $type==='const'=>var_export($value, true),
                $type==='pick'=>'fake.pick(&['.implode(', ', array_map(quote(...), $value)).']).to_string()', $type==='uuid' && $kind==='str'=>"$value.to_string()", default=>$value,
            };
            return $null ? "Some($rust)" : $rust;
        }, $found);
        return [($null ? '?' : '').$kind, $written];
    }

    private function ofRowQuietly(E $x, array $scope): ?array
    {
        try { return $this->ofRow($x, $scope); } catch (NoRust) { return null; }
    }

    // A condition whose answer the types already give.
    private function folded(E $x, array $scope): ?bool
    {
        if ($x instanceof E\BooleanNot) return ($known=$this->folded($x->expr, $scope))===null ? null : !$known;
        if ($x instanceof E\BinaryOp\BooleanAnd || $x instanceof E\BinaryOp\BooleanOr) {
            [$left, $right] = [$this->folded($x->left, $scope), $this->folded($x->right, $scope)];
            $stop = $x instanceof E\BinaryOp\BooleanOr;
            return $left===$stop || $right===$stop ? $stop : ($left===null || $right===null ? null : !$stop);
        }
        try {
            if ($x instanceof E\Instanceof_ && $x->class instanceof Node\Name) {
                [$type, $value] = $this->typed($x->expr, $scope);
                if ($type==='const' && $value===null) return false;
                if ($this->label && str_starts_with($type, 'row:')) return is_a(substr($type, 4), (string)$x->class, true);
                if (is_a((string)$x->class, DateTimeInterface::class, true) && in_array($type, ['zoned','column:Date','column:Timestamp'], true)) return true;
                if (is_a((string)$x->class, DateTimeInterface::class, true) && in_array($type, ['str','column:String','const'], true)) return false;
                if (str_starts_with($type, 'model:')) return is_a(substr($type, 6), (string)$x->class, true);
                if ((string)$x->class==='Stringable') return false;
                // A parameter that takes a model or its key is its key here.
                if (is_a((string)$x->class, Model::class, true) && in_array($type, ['column:i64','column:i32','column:Uuid','column:String'], true)) return false;
                if ($this->label && isset($this->enums[(string)$x->class]) && in_array($type, ['column:'.$this->enums[(string)$x->class],'column:?'.$this->enums[(string)$x->class]], true)) return true;
            }
            if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && count($x->args)===1 && in_array($test=class_basename((string)$x->name), ['is_string','is_scalar','is_int','is_numeric','is_array'], true)) {
                [$type, $value] = $this->typed($x->args[0]->value, $scope);
                if ($type==='const') return $test($value);
                return match ($type) { 'key'=>$test==='is_scalar' ?: null, 'str','pick'=>in_array($test, ['is_string','is_scalar'], true) ?: ($test==='is_numeric' ? null : false), 'uuid','column:Uuid','column:String'=>in_array($test, ['is_string','is_scalar'], true),
                    'column:Date'=>$test==='is_string',
                    'int','column:i64','column:i32'=>in_array($test, ['is_int','is_scalar','is_numeric'], true), default=>str_starts_with($type, 'column:') && in_array(substr($type, 7), $this->enums, true) ? ($test==='is_string' ?: null) : null };
            }
            if (($x instanceof E\BinaryOp\Identical || $x instanceof E\BinaryOp\NotIdentical) && $this->quietly($x->right)===[null]) {
                [$type, $value] = $this->typed($x->left, $scope);
                $null = $type==='const' ? $value===null : ($type[0]==='?' || str_starts_with($type, 'column:?') ? null : false);
                return $null===null ? null : $null===($x instanceof E\BinaryOp\Identical);
            }
        } catch (NoRust) {
            return null;
        }
        // What a hook knows of the application and of the row.
        if ($this->label && ($x instanceof E\MethodCall || $x instanceof E\StaticCall || $x instanceof E\PropertyFetch) && ($asked=$this->ofRowQuietly($x, $scope)) && $asked[0]==='const') return (bool)$asked[1];
        $known = $this->known;
        $this->known = array_map(static fn($value)=>$value[1], array_filter($scope, static fn($value)=>$value[0]==='const'));
        $found = $this->quietly($x);
        $this->known = $known;
        return $found ? (bool)$found[0] : null;
    }

    // [the object] that the application makes of constants, such as new Money(1250, 'EUR'), and [] of anything else.
    private function object(E $x): array
    {
        $args = [];
        if ($x instanceof E\Array_) {
            foreach ($x->items as $item) {
                if (!$item || $item->unpack || $item->key && !($key=$this->quietly($item->key))) return [];
                if (!($one=$this->quietly($item->value) ?: $this->object($item->value))) return [];
                if ($item->key) $args[$key[0]] = $one[0]; else $args[] = $one[0];
            }
            return [$args];
        }
        if (!$x instanceof E\New_ && !$x instanceof E\StaticCall || !$x->class instanceof Node\Name || !class_exists((string)$x->class) || is_subclass_of((string)$x->class, Model::class) || !str_contains((string)$x->class, '\\') || str_starts_with((string)$x->class, 'Illuminate\\')) return [];
        if ($x instanceof E\StaticCall && (!$x->name instanceof Node\Identifier || !$this->mine((string)$x->class) || !method_exists((string)$x->class, (string)$x->name) || !in_array((string)(new ReflectionMethod((string)$x->class, (string)$x->name))->getReturnType(), ['self','static',(string)$x->class], true))) return [];
        foreach ($x->args as $arg) {
            if (!$arg instanceof Node\Arg || $arg->unpack || !($one=$this->quietly($arg->value) ?: $this->object($arg->value))) return [];
            if ($arg->name) $args[(string)$arg->name] = $one[0]; else $args[] = $one[0];
        }
        try { return [$x instanceof E\New_ ? new ((string)$x->class)(...$args) : [(string)$x->class,(string)$x->name](...$args)]; } catch (Throwable) { return []; }
    }

    private array $also = [];        // the other columns that the last cast() writes
    private array $rewritten = [];

    // Values that a column may be given, to ask PHP what it does with them.
    private static function samples(array $field): array
    {
        $texts = ['  a B-é ',str_repeat('x y', 200),''];
        $values = match (true) {
            (bool)$field['enum']=>$field['enum']::cases(),
            default=>match ($field['type']) {
                'i16','i32','i64'=>[0,1,-7,250,12345], 'f32','f64'=>[0,1.5,-7.25,1234], 'Decimal'=>['0','1.50','-7.25','1234'], 'bool'=>[true,false],
                'Date'=>['2024-02-03'], 'Time'=>['04:05:06'], 'Timestamp'=>['2024-02-03 04:05:06'], 'Uuid'=>['0190b0a4-7c1e-7abc-8def-0123456789ab'],
                'Json<Value>','Encrypted<Value>'=>[[],['a'=>'  b C'],[1,'x'],'a B'], default=>$texts,
            },
        };
        return $field['nullable'] ? [...$values,null] : $values;
    }

    // Whether the setAttribute() of the model leaves another thing than Laravel's would for one of these values, as translations do: PHP says it.
    private function rewrites(array $m, string $name, ?array $values = null): bool
    {
        if (self::laravels($m['class'], 'setAttribute')) return false;
        if ($values===null && isset($this->rewritten[$m['class']][$name])) return $this->rewritten[$m['class']][$name];
        $field = $m['fields'][$name];
        $left = static function (Closure $set, mixed $value) use ($m, $name, $field): ?string {
            try {
                $row = $m['model']->newInstance(); $set($row, $value); $all = $row->getAttributes();
                // Each time it is another text.
                if (str_starts_with($field['type'], 'Encrypted') && isset($all[$name])) $all[$name] = [Model::class,$row->getAttribute($name)];
                foreach ($all as &$one) if (is_string($one) && password_get_info($one)['algo']) $one = ['hash',is_scalar($value) && password_verify((string)$value, $one)];
                return serialize($all);
            } catch (Throwable) { return null; }
        };
        $plain = new ReflectionMethod(Model::class, 'setAttribute');
        $differs = array_any($values ?? self::samples($field), static fn($value)=>$left(static fn(Model $row, mixed $value)=>$row->setAttribute($name, $value), $value)!==$left(static fn(Model $row, mixed $value)=>$plain->invoke($row, $name, $value), $value));
        return $values===null ? $this->rewritten[$m['class']][$name] = $differs : $differs;
    }

    private array $regardless = [];  // class => column => whether its cast stored the same beside any others, for all the values it was given

    // Whether a cast that is not followed stores the same for this value with other columns in the row, with others, and with none.
    private function alone(array $m, string $name, mixed $value): bool
    {
        $rest = array_diff_key($m['fields'], [$name=>true]);
        $left = static function (?int $which) use ($m, $name, $value, $rest): ?array {
            $given = [];
            if ($which!==null) foreach ($rest as $column=>$field) if ($samples=array_values(array_filter(self::samples($field), is_scalar(...)))) $given[$column] = $samples[$which%count($samples)];
            $row = $m['model']->newInstance();
            $row->setRawAttributes($given+$row->getAttributes());
            $before = $row->getAttributes();
            $row->$name = $value;
            $after = $row->getAttributes();
            return [$after[$name] ?? null,array_filter($after, static fn($one, $column)=>$column!==$name && (!array_key_exists($column, $before) || $before[$column]!==$one), ARRAY_FILTER_USE_BOTH)];
        };
        try { $none = $left(null); $alone = $none[1]===[] && $left(0)===$none && $left(1)===$none; } catch (Throwable) { $alone = false; }
        $this->regardless[$m['class']][$name] = $alone && ($this->regardless[$m['class']][$name] ?? true);
        return $alone;
    }

    private ?string $within = null;  // the model whose factory gives the columns, once its definition is written
    private array $besides = [];     // the columns that the casts of others wrote => the first that did
    private array $unseen = [];      // the ones that the row has and whose value is not known here
    private ?array $leans = null;    // column => the ones that its cast reads, in the definition of a factory

    // What a cast that is a class, or the model's own setAttribute(), stores for this value. Null when it is the value itself.
    private function cast(array $m, string $name, E $x, array $scope): ?array
    {
        $this->also = [];
        $typed = $this->casting($m, $name, $x, $scope);
        foreach ($this->also as $other=>$one) {
            // PHP stores it as it is, and the mutator would change it here.
            if ($this->mutates($m, (string)$other)) throw new NoRust("it gives $name, whose cast writes $other, which has a mutator");
            if (is_string($one) && preg_match('/mark-\d+-mark|9000000\d\d/i', $one) || is_int($one) && abs($one)>=900000000 && abs($one)<900000100) throw new NoRust("it gives $name, whose cast writes $other with it");
            if ($one==='null' && ($m['fields'][$other]['type'] ?? '')==='Json<Value>') throw new NoRust("it gives $name, whose cast writes a JSON null in $other");
        }
        return $typed;
    }

    private function casting(array $m, string $name, E $x, array $scope): ?array
    {
        $kind = $m['fields'][$name]['type']; $own = !self::laravels($m['class'], 'setAttribute');
        // Its cast is not asked: a mutator goes before it, and the others are laravel-rust's too.
        $apart = $this->mutates($m, $name) || str_starts_with($kind, 'Encrypted') || $m['fields'][$name]['enum'];
        if ($apart && !$own) return null;
        $class = explode(':', (string)($m['model']->getCasts()[$name] ?? ''))[0];
        // `datetime` is a class for PHP too.
        $is = ucfirst($class)===$class && class_exists($class);
        if (!$is && !$own) return null;
        $plain = array_diff_key($this->plain, [$name=>true]); $unseen = array_diff_key($this->unseen, $plain, [$name=>true]);
        if ($this->within!==null) {
            $before = array_flip($this->before($m['class'], $name, $plain+$unseen));
            $plain = array_intersect_key($plain, $before); $unseen = array_diff_key($before, $plain);
        }
        $stored = function (mixed $value) use ($m, $name, $plain, $unseen): mixed {
            $reads = $this->reading($m, $name);
            if ($reads===null && $this->alone($m, $name, $value)) $reads = [];
            // The value that stays and the place that it takes are of different items.
            if ($this->twice && $reads!==[] && $found=array_key_first(isset($this->twice[$name]) ? [$name=>true] : array_intersect_key($this->twice, $m['fields'], $reads===null ? $this->twice : array_flip($reads)))) throw new NoRust("it gives $found twice, and the cast of $name ".($reads===null ? 'may read' : 'reads').' another column');
            $of = static fn(array $columns): array => array_intersect_key($columns, $m['fields'], $reads===null ? $columns : array_flip($reads));
            if ($found=array_key_first($of($unseen))) throw new NoRust("it gives $name, whose cast ".($reads===null ? 'may read' : 'reads')." $found, which is not given beside it");
            if ($this->leans!==null && $found=$of($plain)) $this->leans[$name] = array_fill_keys(array_keys($found), true)+($this->leans[$name] ?? []);
            $row = $m['model']->newInstance();
            foreach ($plain as $column=>$known) $row->$column = $known;
            $before = $row->getAttributes(); $row->$name = $value; $after = $row->getAttributes();
            if ($value!==null && !array_key_exists($name, $after)) throw new NoRust('its cast stores it in another place');
            // A cast may write other columns too, such as the currency of an amount.
            foreach ($after as $column=>$one) if ($column!==$name && (!array_key_exists($column, $before) || $before[$column]!==$one)) $this->also[$column] = $one;
            return $after[$name] ?? null;
        };
        $value = $x instanceof E\Array_ ? $x : null;
        $known = $this->known;
        $this->known = array_map(static fn($one)=>$one[1], array_filter($scope, static fn($one)=>$one[0]==='const'));
        try {
            $found = $this->quietly($x) ?: $this->object($x);
            if ($own && $this->rewrites($m, $name, $found ?: null)) { if ($apart) throw new NoRust("it gives $name, which the model's own setAttribute() changes"); }
            elseif ($apart || !$is) return null;
            if ($found) {
                $json = $stored($found[0] instanceof stdClass ? json_decode(json_encode($found[0]), true) : $found[0]);
                if ($json===null) return ['const',null];
                if ($kind!=='Json<Value>') return is_scalar($json) ? ['const',$json] : null;
                // A JSON null is a value of the column, and not a column without one.
                return is_string($json) ? (trim($json)==='null' ? ['json','json!(null)'] : ['const',json_decode($json)]) : null;
            }
            // A null that only the run knows.
            if (!$value) {
                [$uses, $needs] = [$this->uses, $this->needs];
                try { $type = $this->typed($x, $scope)[0]; } catch (NoRust) { $type = ''; }
                [$this->uses, $this->needs] = [$uses, $needs];
                if (is_string($type) && ($type!=='' && $type[0]==='?' || str_starts_with($type, 'column:?'))) {
                    if ($stored(null)!==null || $this->also) throw new NoRust("it gives $name a value that may be null, for which its cast stores something");
                }
            }
            if ($kind!=='Json<Value>') {
                // What the cast leaves as it is, whatever the text: a short one, a long one and an empty one.
                $same = array_all(['  a B-é ',str_repeat('x y', 200),''], static function (string $text) use ($stored): bool { try { return $stored($text)===$text; } catch (Throwable) { return false; } });
                if ($same && $this->also) throw new NoRust('its cast writes other columns with it');
                if ($same) { $this->tried($m, $name, $class); return null; }
                $this->also = [];
                if (in_array($kind, ['i16','i32','i64'], true)) { foreach ([0,1,7,123456] as $number) if ((string)$stored($number)!==(string)$number) throw new NoRust('its cast changes it'); if ($this->also) throw new NoRust('its cast writes other columns with it'); $this->tried($m, $name, $class); return null; }
                if ($kind!=='String') throw new NoRust('its cast changes it');
                [$_, $json] = $this->data($x, $scope, $stored); $this->tried($m, $name, $class);
                return ['str',"$json.to_string()"];
            }
            if (!$value) { $found = $this->data($x, $scope, $stored); $this->tried($m, $name, $class); return $found; }
        } catch (NoRust $e) {
            throw $e;
        } catch (Throwable $e) {
            throw new NoRust('its cast needs PHP: '.trim(strtok($e->getMessage(), "\n")));
        } finally {
            $this->known = $known;
        }
        if (!$value) return null;
        $found = $this->data($value, $scope, $stored); $this->tried($m, $name, $class);
        return $found;
    }

    // Some values that a cast of the application leaves as they are say nothing of the others.
    private function tried(array $m, string $name, string $cast): void
    {
        if (!class_exists($cast) || str_starts_with($cast, 'Illuminate\\')) return;
        foreach (['create','update'] as $write) $this->skip($m['class'], 'difference', $write, "the application gives $name a value that is no constant: its cast ".class_basename($cast).' was asked in PHP for some values only');
    }

    // new XData(...) whose arguments are not constants: its JSON with them in their place.
    private function data(E $x, array $scope, ?Closure $stored = null): array
    {
        $values = []; $sign = 1;
        $given = function (E $value) use (&$given, &$values, &$sign, $scope): mixed {
            if (($known=$this->quietly($value))!==[]) return $known[0];
            if ($value instanceof E\PropertyFetch && (string)$value->name==='value' && ($case=$given($value->var)) instanceof BackedEnum) return $case->value;
            if ($value instanceof E\New_ && $value->class instanceof Node\Name) { $inner = []; foreach ($value->args as $arg) { $one = $given($arg->value); if ($arg->name) $inner[(string)$arg->name] = $one; else $inner[] = $one; } return new ((string)$value->class)(...$inner); }
            if ($value instanceof E\Array_) {
                $list = [];
                foreach ($value->items as $item) {
                    if (!$item || $item->unpack) throw new NoRust('an unpacked array');
                    if ($item->key) $list[$this->typed($item->key, $scope)[0]==='const' ? $this->typed($item->key, $scope)[1] : throw new NoRust('a key that is not constant')] = $given($item->value); else $list[] = $given($item->value);
                }
                return $list;
            }
            [$type, $rust] = $this->typed($value, $scope);
            if ($type==='const') return $rust;
            if ($type==='pick') [$type, $rust] = ['str','fake.pick(&['.implode(', ', array_map(quote(...), $rust)).'])'];
            if (str_starts_with($type, 'enum:')) { $mark = current(array_filter(substr($type, 5)::cases(), static fn($case)=>!isset($values[json_encode($case)]))); $values[json_encode($mark->value)] = $rust; return $mark; }
            $mark = match ($type) { 'str'=>' Mark-'.count($values).'-marK ', 'int'=>$sign*(900000000+count($values)), default=>throw new NoRust("a $type in a data object") };
            $values[json_encode($mark)] = $rust;
            return $mark;
        };
        try {
            $ask = static function () use ($given, $stored, $x): string {
                $made = $given($x);
                if ($stored) $made = json_decode($stored($made) ?? throw new NoRust('a data object that its cast does not store'));
                return json_encode($made, JSON_UNESCAPED_UNICODE|JSON_UNESCAPED_SLASHES|JSON_THROW_ON_ERROR|JSON_PRESERVE_ZERO_FRACTION);
            };
            $json = $ask();
            // Numbers are asked for below zero too.
            if ($stored && array_filter(array_keys($values), is_int(...))) {
                $first = $values; [$values, $sign] = [[],-1]; $also = $this->also; $this->also = [];
                // One that refuses them says nothing of the others.
                try { $other = $ask(); } catch (NoRust $e) { throw $e; } catch (Throwable) { $other = null; }
                $at = 0; $same = [[],[]];
                if ($other!==null) foreach (array_combine(array_keys($first), array_keys($values)) as $one=>$two) { $same[0][(string)$one] = $same[1][(string)$two] = '#'.$at++; }
                $values = $first; $others = $this->also; $this->also = $also;
                if ($other!==null && strtr(json_encode($also), $same[0])!==strtr(json_encode($others), $same[1])) throw new NoRust('its cast writes other columns, which change with what it is given');
                if ($other!==null && strtr($json, $same[0])!==strtr($other, $same[1])) throw new NoRust('a data object that changes its arguments');
            }
        } catch (NoRust $e) {
            throw $e;
        } catch (Throwable $e) {
            throw new NoRust('a data object that needs PHP: '.strtok($e->getMessage(), "\n"));
        }
        foreach ($values as $mark=>$_) if (substr_count($json, (string)$mark)!==1) throw new NoRust('a data object that changes its arguments');
        return ['json','json!('.strtr($json, $values).')'];
    }

    // The value that some statements return, as one Rust expression.
    private function block(array $statements, array $scope, string $name): array
    {
        // What it gives to a name that it received is not for whoever gave it.
        $lines = '';
        foreach (self::changes($statements, $scope) as $one=>$_) if (isset($scope[$one])) { [$owned, $scope[$one]] = $this->owned($one, $scope[$one]); $lines .= $owned; }
        $lines .= $this->statements($statements, $scope, $name, $returned);
        if (!$returned) throw new NoRust("it calls $name()");
        [$type, $value] = $returned;
        if ($lines==='') return $returned;
        return is_string($value) && $type!=='pick' ? [$type, "{ $lines$value }"] : throw new NoRust("it calls $name()");
    }

    // The variables that some statements give another value to: Rust says so where it declares them.
    private static function changes(array $statements, array $scope): array
    {
        $changed = $given = []; $finder = new NodeFinder;
        foreach ($finder->find($statements, static fn(Node $node)=>$node instanceof E\Assign || $node instanceof E\AssignOp || $node instanceof E\PostInc || $node instanceof E\PreInc || $node instanceof E\PostDec || $node instanceof E\PreDec) as $node) {
            if (!$node->var instanceof E\Variable || !is_string($name=$node->var->name)) continue;
            if (!$node instanceof E\Assign || isset($given[$name]) || isset($scope[$name])) $changed[$name] = true;
            $given[$name] = true;
        }
        return $changed;
    }

    // A local of its own for a value that statements change: its declaration, and what the scope says of it.
    private function owned(string $name, array $found): array
    {
        [$type, $value] = $found;
        if ($type==='const') {
            // No local of the caller is there.
            if (!is_int($value) && !is_string($value)) return ['',$found];
            [$type, $value] = is_int($value) ? ['int',"{$value}_i64"] : ['str',quote($value).'.to_string()'];
        }
        // Another row in the place of the caller's is refused, and one of another kind has a local of its own.
        if (!is_string($value) || !in_array(ltrim($type, '?'), ['int','bool','float','uuid','str','json','zoned'], true) && !preg_match('/^(\?|column:)?enum:|^column:/', $type)) return ['',[$type,$value,true]];
        $local = self::ident(Str::snake($name)).'_'.(++$this->labels);
        return ["let mut $local = $value; ",[$type, in_array($type, ['int','bool','uuid','float'], true) || str_starts_with(ltrim($type, '?'), 'enum:') ? $local : "$local.clone()"]];
    }

    // What the statements of a closure, or of another function, give to a name ends with them: one that they receive has a local of its own,
    // and one that the closure does not take is another variable. Only `use (&$x)` writes on what is there, which is what $outer gets.
    private function lent(?E $closure, array $statements, array &$scope, ?array &$outer, ?string $turn = null): string
    {
        $rust = ''; $outer = $uses = [];
        foreach ($closure instanceof E\Closure ? $closure->uses : [] as $use) $uses[$use->var->name] = $use->byRef;
        $params = array_map(static fn($param)=>$param->var->name, $closure?->params ?? []);
        foreach (self::changes($statements, $scope) as $name=>$_) {
            // The variable of a loop is one already, and the value that when() gives to its closure is the local of whoever calls it.
            if ($name===$turn) continue;
            if ($uses[$name] ?? false) {
                if (!isset($scope[$name]) || $scope[$name][0]==='const') throw new NoRust("a closure that changes \$$name of whoever gives it");
                $outer[$name] = $scope[$name];
            } elseif (isset($scope[$name]) && $closure instanceof E\Closure && !isset($uses[$name]) && !in_array($name, $params, true)) {
                // Its local is still taken, for whoever looks for a name.
                $scope["$name "] = $scope[$name]; unset($scope[$name]);
            } elseif (isset($scope[$name])) { [$owned, $scope[$name]] = $this->owned($name, $scope[$name]); $rust .= $owned; }
        }
        return $rust;
    }

    // A parameter by reference that a function changes changes what its caller has.
    private static function kept(array $params, array $statements): void
    {
        $names = array_map(static fn($param)=>$param->var->name, array_filter($params, static fn($param)=>$param->byRef));
        if ($names && ($changed=array_intersect($names, array_keys(self::changes($statements, array_flip($names)))))) throw new NoRust('it changes $'.current($changed).' of its caller');
    }

    private array $taken = [];       // the names that the closures of a state give to their row and to Faker

    // The local of a variable: its own name, unless what another variable is says that name.
    private function local(string $name, array $scope): string
    {
        unset($scope[$name]); $local = self::ident(Str::snake($name));
        if (in_array($local, $this->taken, true)) return $local.'_'.(++$this->labels);
        foreach ($scope as $one) if (is_string($one[1] ?? null) && preg_match('/(?<![\w.:#])'.preg_quote($local, '/').'(?!\w|::|\()/', $one[1])) return $local.'_'.(++$this->labels);
        return $local;
    }

    // The name that Rust gives to a value that is there. One inside another has a name of its own.
    private static function fresh(array $scope): string
    {
        $all = implode(' ', array_filter(array_column($scope, 1), is_string(...)));
        for ($name='found', $at=2;preg_match("/\b$name\b/", $all);++$at) $name = "found_$at";
        return $name;
    }

    // Statements that work on numbers and texts. What they return ends in $returned.
    private function statements(array $statements, array &$scope, string $name, ?array &$returned = null): string
    {
        $lines = ''; $returned = null; $finder = new NodeFinder;
        $changed = self::changes($statements, $scope);
        $refuses = static fn(T\If_ $if)=>!$if->else && !$if->elseifs && count($if->stmts)===1 && $if->stmts[0] instanceof T\Expression && $if->stmts[0]->expr instanceof E\Throw_;
        // A branch or a loop, which ends with what it declares.
        $inside = function (array $statements, array &$inner, ?array &$value) use (&$scope, $name): string {
            $outer = $this->outer; $this->outer = $scope;
            try { return $this->statements($statements, $inner, $name, $value); } finally { $this->outer = $outer; }
        };
        foreach ($statements as $at=>$statement) {
            if ($statement instanceof T\Nop) continue;
            if ($statement instanceof T\If_) {
                // A guard that refuses a row that is not there: the query itself refuses it.
                if ($refuses($statement) && str_starts_with(reset($scope)[0] ?? '', 'found:')) continue;
                $guarded = $refuses($statement) ? $finder->findFirst([$statement->cond], static fn(Node $node)=>$node instanceof E\Variable && str_starts_with($scope[$node->name][0] ?? '', 'column:?')) : null;
                if ($this->async && $guarded) {
                    $first = $guarded->name;
                    $scope[$first] = ['column:'.substr($scope[$first][0], 8), $scope[$first][1].'.ok_or_else(|| laravel::Error::msg("no row for the factory: has the database been seeded?"))?'];
                    continue;
                }
                $known = $this->folded($statement->cond, $scope);
                if ($known===false && !$statement->else && !$statement->elseifs) continue;
                if ($known===true) return $lines.$this->statements([...$statement->stmts,...array_slice($statements, $at+1)], $scope, $name, $returned);
                if ($statement->elseifs) throw new NoRust('an elseif');
                $condition = $this->condition_($statement->cond, $scope);
                $inner = $scope;
                $then = $inside($statement->stmts, $inner, $value);
                if ($value) {
                    // if (...) return a; and what follows it.
                    $inner = $scope;
                    // if ($x === null) return a; leaves an $x that is there.
                    $narrow = $this->narrowed($statement->cond, $scope);
                    if ($narrow && !$narrow[2]) $inner = $narrow[1];
                    $rest = [...($statement->else->stmts ?? []),...array_slice($statements, $at+1)];
                    $else = $this->statements($rest, $inner, $name, $other);
                    if (!$other) throw new NoRust("it calls $name()");
                    [$type, $written] = $this->same([$value,$other]);
                    $returned = [$type, $narrow && !$narrow[2] ? "match {$narrow[0]} { None => { $then{$written[0]} } Some(".(isset($changed[$statement->cond instanceof E\BinaryOp && $statement->cond->left instanceof E\Variable ? $statement->cond->left->name : '']) ? 'mut ' : '')."{$narrow[3]}) => { $else{$written[1]} } }" : "if $condition { $then{$written[0]} } else { $else{$written[1]} }"];
                    return $lines;
                }
                $inner = $scope;
                $else = $statement->else ? $inside($statement->else->stmts, $inner, $value) : '';
                if ($value) throw new NoRust("it calls $name()");
                $lines .= "if $condition { $then}".($statement->else ? " else { $else}" : '').' ';
                continue;
            }
            if ($statement instanceof T\For_ && count($statement->cond)===1) {
                foreach ($statement->init as $init) $lines .= $this->statement($init, $scope, $changed, $name);
                $condition = $this->condition_($statement->cond[0], $scope);
                $inner = $scope;
                $body = $inside($statement->stmts, $inner, $value);
                if ($value) throw new NoRust("it calls $name()");
                foreach ($statement->loop as $loop) $body .= $this->statement($loop, $inner, $changed, $name);
                $lines .= "while $condition { $body} ";
                continue;
            }
            // A number that was not given before, whose list Faker keeps.
            if ($statement instanceof T\Do_ && count($statement->stmts)===1 && ($set=$statement->stmts[0]->expr ?? null) instanceof E\Assign && $set->expr instanceof E\FuncCall && class_basename((string)$set->expr->name)==='random_int' && $statement->cond instanceof E\Isset_ && ($statements[$at+2] ?? null) instanceof T\Return_ && $statements[$at+2]->expr instanceof E\Variable && $statements[$at+2]->expr->name===$set->var->name) {
                [$from, $to] = array_map(fn($arg)=>$this->typed($arg->value, $scope), $set->expr->args);
                if (!is_int($from[1]) || !is_int($to[1])) throw new NoRust("it calls $name()");
                $returned = ['int',"fake.unique().number::<i64>({$from[1]}..={$to[1]})"];
                return $lines;
            }
            // A list of constants that a loop over constants builds.
            if ($statement instanceof T\Foreach_ && ($built=$this->laidOut($statement, $scope))) { $scope = $built; continue; }
            if ($this->async && $statement instanceof T\Return_ && !$statement->expr) { $lines .= 'return Ok(()); '; continue; }
            if ($statement instanceof T\Foreach_ && !$statement->keyVar && $statement->valueVar instanceof E\Variable && $statement->expr instanceof E\Variable && str_starts_with($scope[$statement->expr->name][0] ?? '', 'list:')) {
                $one = $this->local($statement->valueVar->name, $scope);
                $inner = [$statement->valueVar->name=>[substr($scope[$statement->expr->name][0], 5),"$one.clone()"]]+$scope;
                $body = $inside($statement->stmts, $inner, $value);
                if ($value) throw new NoRust("it calls $name()");
                $lines .= "for $one in {$scope[$statement->expr->name][1]} { $body} ";
                continue;
            }
            if ($statement instanceof T\Return_ && $statement->expr) {
                $returned = $this->typed($statement->expr, $scope);
                return $lines;
            }
            if (!$statement instanceof T\Expression) throw new NoRust("it calls $name()");
            $lines .= $this->statement($statement->expr, $scope, $changed, $name);
        }
        return $lines;
    }

    // The scope after foreach (range(1, 7) as $day) $week[$day] = [...], when all of it is constant.
    private function laidOut(T\Foreach_ $loop, array $scope): ?array
    {
        if ($loop->byRef || !$loop->valueVar instanceof E\Variable || $loop->keyVar && !$loop->keyVar instanceof E\Variable) return null;
        try {
            [$type, $list] = $this->typed($loop->expr, $scope);
            if ($type!=='const' || !is_array($list) || count($list)>1000) return null;
            foreach ($list as $key=>$value) {
                if ($loop->keyVar) $scope[$loop->keyVar->name] = ['const',$key];
                $scope[$loop->valueVar->name] = ['const',$value];
                foreach ($loop->stmts as $statement) {
                    $set = $statement instanceof T\Expression && $statement->expr instanceof E\Assign ? $statement->expr : null;
                    $at = $set?->var;
                    if (!$at instanceof E\ArrayDimFetch || !$at->var instanceof E\Variable || ($scope[$at->var->name][0] ?? '')!=='const' || !is_array($scope[$at->var->name][1])) return null;
                    [$type, $new] = $this->typed($set->expr, $scope);
                    $place = $at->dim ? $this->typed($at->dim, $scope) : null;
                    if ($type!=='const' || $place && $place[0]!=='const') return null;
                    if ($place) $scope[$at->var->name][1][$place[1]] = $new; else $scope[$at->var->name][1][] = $new;
                }
            }
            return $scope;
        } catch (NoRust) { return null; }
    }

    // $user->customers()->attach($customer), of a relation of many to many.
    private function attaches(E\MethodCall $x, array $scope): ?string
    {
        $does = ['attach'=>'attach','sync'=>'sync','syncWithoutDetaching'=>'attach_missing'][$x->name instanceof Node\Identifier ? (string)$x->name : ''] ?? null; $on = $x->var;
        if (!$does || !$on instanceof E\MethodCall || $on->args || !$on->name instanceof Node\Identifier || !$on->var instanceof E\Variable || !str_starts_with($type=$scope[$on->var->name][0] ?? '', 'model:') || !$x->args) return null;
        $m = $this->models[substr($type, 6)]; $relation = null;
        foreach ($m['relations'] as $one) if ($one['name']===(string)$on->name && str_starts_with($one['type'], 'BelongsToMany<')) $relation = $one;
        if (!$relation) return null;
        $pivot = $m['model']->{$relation['name']}();
        // A pivot of the application may hear of its rows.
        if ($pivot->getPivotClass()!==R\Pivot::class) throw new NoRust("{$relation['name']}() has a pivot of its own");
        $related = $this->models[$relation['model']]; $key = $related['fields'][$related['key']];
        $given = $x->args[0]->value; $items = $given instanceof E\Array_ ? $given->items : [null];
        $values = function (?E $x) use ($scope): array {
            if (!$x) return [];
            if (!$x instanceof E\Array_) throw new NoRust('columns of a pivot that are no array');
            $values = [];
            foreach ($x->items as $item) {
                if (!$item?->key || $item->unpack) throw new NoRust('columns of a pivot without their names');
                [$type, $value] = $this->typed($item->value, $scope);
                $values[(string)$this->constant($item->key)] = match (true) {
                    $type==='const' && ($value===null || is_bool($value))=>$value===null ? 'None::<String>' : var_export($value, true), $type==='const' && is_int($value)=>"{$value}_i64", $type==='const' && is_string($value)=>quote($value),
                    str_starts_with($type, 'column:') || in_array($type, ['int','bool','str','uuid'], true)=>$value, default=>throw new NoRust("a $type in a pivot"),
                };
            }
            return $values;
        };
        $all = $values($x->args[1]->value ?? null); $stamp = [];
        if ($pivot->withTimestamps) foreach ([$pivot->createdAt(),$pivot->updatedAt()] as $column) $stamp[$column] = $this->stampOf($m, $pivot->getTable(), $column);
        $keys = [];
        foreach ($items as $item) {
            if ($given instanceof E\Array_ && (!$item || $item->unpack)) throw new NoRust('an unpacked array');
            // [$key => ['column' => ...]]
            [$one, $own] = $item?->key ? [$item->key, $values($item->value)] : [$item ? $item->value : $given, []];
            [$type, $value] = $this->typed($one, $scope);
            $rust = $type==="model:{$related['class']}" ? "&$value" : $this->exact($key, $type, $value);
            $columns = [...$stamp,...$all,...$own];
            foreach ($columns as $name=>&$set) $set = self::ident((string)$name).": $set"; unset($set);
            $keys[] = $columns ? "($rust, laravel::db::values! { ".implode(', ', $columns).' })' : $rust;
        }
        $row = preg_replace('/\.clone\(\)$/', '', $scope[$on->var->name][1]);
        return "$row.".self::ident($relation['field'])."().$does([".implode(', ', $keys)."]).await?; ";
    }

    private function statement(E $x, array &$scope, array $changed, string $name): string
    {
        // What it gives to a name that is known to be there is also for whoever reads it after that.
        $also = static function (string $name, string $to) use (&$scope): string {
            $far = $scope[$name][3] ?? [];
            if ($far===null || in_array(null, $far, true)) throw new NoRust("it gives \$$name another value in a branch that knows that it is there");
            return implode('', array_map(static fn($one)=>"$one = Some($to.clone()); ", $far));
        };
        // The local that a variable is, which another value can be given to.
        $is = static fn(string $rust): ?string=>preg_match('/^((?:r#)?\w+)(?:\.clone\(\))?$/', $rust, $found) && !in_array($found[1], ['self','row','draft'], true) ? $found[1] : null;
        if ($x instanceof E\PostInc || $x instanceof E\PreInc) return ($scope[$x->var->name][0] ?? '')==='int' && ($to=$is($scope[$x->var->name][1])) ? "$to += 1; ".$also($x->var->name, $to) : throw new NoRust("it calls $name()");
        if (($x instanceof E\AssignOp\Plus || $x instanceof E\AssignOp\Minus) && $x->var instanceof E\Variable && ($scope[$x->var->name][0] ?? '')==='int' && ($to=$is($scope[$x->var->name][1]))) {
            [$type, $value] = $this->typed($x->expr, $scope);
            if ($type!=='int' && !is_int($value)) throw new NoRust("it calls $name()");
            return $to.($x instanceof E\AssignOp\Plus ? ' += ' : ' -= ')."$value; ".$also($x->var->name, $to);
        }
        // $n ??= 4 of one that is there.
        if (($x instanceof E\AssignOp\Coalesce || $x instanceof E\Assign && $x->expr instanceof E\BinaryOp\Coalesce && $x->expr->left instanceof E\Variable && $x->var instanceof E\Variable && $x->expr->left->name===$x->var->name) && $x->var instanceof E\Variable && in_array($scope[$x->var->name][0] ?? '', ['int','bool','float','uuid','str'], true)) return '';
        if ($x instanceof E\AssignOp\Coalesce && $x->var instanceof E\Variable) $x = new E\Assign($x->var, new E\BinaryOp\Coalesce($x->var, $x->expr));
        if ($this->async && $x instanceof E\MethodCall) {
            // $contact->loadMissing([...]) only saves queries.
            if ((string)$x->name==='loadMissing') return '';
            if ($found = $this->attaches($x, $scope)) return $found;
            if ($found = $this->asked($x, $scope)) return $found[1].(str_starts_with($found[1], 'for ') ? ' ' : '; ');
        }
        if (!$x instanceof E\Assign || !$x->var instanceof E\Variable || !is_string($x->var->name)) throw new NoRust("it calls $name()");
        [$type, $value] = $this->typed($x->expr, $scope);
        $again = isset($changed[$x->var->name]);
        $local = $this->local($x->var->name, $scope);
        // Another name of a row that it may not change.
        if (is_string($value) && str_contains($type, 'model:')) $this->renames($value, $local, $scope, $x->expr, substr($type, strpos($type, 'model:')+6));
        if ($type==='const' && !$again) { $scope[$x->var->name] = [$type,$value]; return ''; }
        if ($type==='const') [$type, $value] = is_int($value) ? ['int',"{$value}_i64"] : (is_string($value) ? ['str',quote($value).'.to_string()'] : throw new NoRust("it calls $name()"));
        if ($type==='pick') [$type, $value] = ['str', 'fake.pick(&['.implode(', ', array_map(quote(...), $value)).']).to_string()'];
        if (str_starts_with($type, 'decimal:')) [$type, $value] = $this->number($type);
        $old = $scope[$x->var->name] ?? null;
        if ($again && $old && $old[0]===$type && is_string($old[1])) {
            // It would be written over the row that had the name.
            if ($old[2] ?? false) throw new NoRust("it gives \${$x->var->name} another row once it is known to be there");
            // The local that it is already, whatever its name is.
            if ($to = $is($old[1])) return "$to = $value".(str_starts_with(ltrim($type, '?'), 'model:') && preg_match('/^(r#)?\w+$/', (string)$value) ? '.clone()' : '').'; '.(str_contains($type, 'model:') ? '' : $also($x->var->name, $to));
        }
        // One that may not be there gets a value in a branch.
        if ($again && $old && isset($this->outer[$x->var->name]) && $old[0]==="?$type" && !str_contains($type, 'model:') && is_string($old[1]) && ($to=$is($old[1]))) return "$to = Some($value); ";
        $scope[$x->var->name] = [$type, in_array(ltrim($type, '?'), ['str','json','zoned','decimal'], true) || str_starts_with(ltrim($type, '?'), 'model:') || str_starts_with($type, 'column:') ? "$local.clone()" : $local];
        // Another name of the row that it was given.
        if (is_string($value) && str_starts_with(ltrim($type, '?'), 'model:') && preg_match('/^(r#)?\w+$/', $value)) $value .= '.clone()';
        // A `let` in there ends with it, and PHP's variable goes on.
        if ($old && isset($this->outer[$x->var->name])) throw new NoRust("it gives \${$x->var->name} another kind of value in a branch or a loop");
        return 'let '.($again || $this->moment!==null && str_starts_with(ltrim($type, '?'), 'model:') ? 'mut ' : '')."$local = $value; ";
    }

    // The digest of something random is as random as any other. Of anything else it is that one.
    private function digest(string $how, string $text): string
    {
        $length = ['md5'=>32,'sha1'=>40,'sha256'=>64][$how] ?? throw new NoRust("hash() by $how");
        if (preg_match('/(?<![\w:|])fake\b(?!::)|crate::fake::faker\(/', $text)) return "crate::fake::hex(fake, $length)";
        return $how==='sha1' ? throw new NoRust('sha1() of what is not random') : "crate::fake::$how(&$text)";
    }

    // A number as PHP's arithmetic takes it once one of its sides has decimals.
    private function real(string $type, mixed $value): string
    {
        return match (true) {
            $type==='const' && (is_int($value) || is_float($value))=>var_export((float)$value, true).'_f64', $type==='float', $type==='column:f64'=>$value,
            str_starts_with($type, 'decimal:')=>'crate::fake::rounded('.$value.', '.explode(':', $type)[1].')', $type==='decimal' || $type==='column:Decimal'=>"crate::fake::real(&$value)",
            $type==='int' || $type==='column:i64'=>"($value) as f64", in_array($type, ['column:i32','column:i16'], true)=>"f64::from($value)", default=>throw new NoRust("arithmetic with a $type"),
        };
    }

    // A text of any characters, in Rust.
    private static function text_(string $text): string
    {
        return '"'.implode('', array_map(static fn($mark)=>in_array($mark, ['"','\\'], true) ? "\\$mark" : (mb_ord($mark)<32 ? sprintf('\u{%x}', mb_ord($mark)) : $mark), mb_str_split($text))).'"';
    }

    private function number(string $type): array
    {
        [, $scale, $from, $to] = explode(':', $type);
        if ((float)$from!==floor((float)$from) || (float)$to!==floor((float)$to)) throw new NoRust('randomFloat() in a variable');
        return ['decimal', 'fake.decimal('.(int)$from.'..='.(int)$to.", $scale)"];
    }

    // What is a whole number, as an i64.
    private static function integer(array $one): ?string
    {
        return match (true) { $one[0]==='int'=>$one[1], is_int($one[1])=>"{$one[1]}_i64", $one[0]==='column:i64'=>$one[1], in_array($one[0], ['column:i32','column:i16'], true)=>"i64::from({$one[1]})", default=>null };
    }

    private function condition_(E $x, array $scope): string
    {
        if (($known=$this->folded($x, $scope))!==null) return $known ? 'true' : 'false';
        if ($this->label && ($found=$this->test($x, $scope))!==null) return $found;
        if ($x instanceof E\BooleanNot) return '!('.$this->condition_($x->expr, $scope).')';
        if ($x instanceof E\BinaryOp\BooleanAnd || $x instanceof E\BinaryOp\BooleanOr) return '('.$this->condition_($x->left, $scope).($x instanceof E\BinaryOp\BooleanAnd ? ' && ' : ' || ').$this->condition_($x->right, $scope).')';
        if ($x instanceof E\Instanceof_ && $x->class instanceof Node\Name && ($on=$this->typed($x->expr, $scope))[0]==='morph' && isset($this->models[(string)$x->class])) return "{$on[1]}.kind == ".quote((string)$this->models[(string)$x->class]['model']->getMorphClass());
        if ($x instanceof E\BinaryOp && ($sign=$x->getOperatorSigil()) && in_array($sign, ['<','<=','>','>='], true)) {
            [$left, $right] = [$this->typed($x->left, $scope), $this->typed($x->right, $scope)];
            if (($left[0]==='int' || is_int($left[1])) && ($right[0]==='int' || is_int($right[1]))) return "{$left[1]} $sign {$right[1]}";
            {
                if (($a=self::integer($left))!==null && ($b=self::integer($right))!==null) return "($a) $sign ($b)";
                $kind = static fn(array $one)=>['column:Decimal'=>'Decimal','decimal'=>'Decimal','column:f64'=>'f64','float'=>'f64','column:Date'=>'Date','date'=>'Date'][$one[0]] ?? null;
                if ($kind($left) && $kind($left)===$kind($right)) return "({$left[1]}) $sign ({$right[1]})";
                if (array_filter([$left,$right], static fn($one)=>in_array($one[0], ['float','decimal','column:Decimal','column:f64'], true) || str_starts_with($one[0], 'decimal:'))) return '('.$this->real(...$left).") $sign (".$this->real(...$right).')';
            }
        }
        // == of two numbers, of two cases or with a text that is no number is ===.
        if ($this->label && ($x instanceof E\BinaryOp\Equal || $x instanceof E\BinaryOp\NotEqual)) {
            $kinds = [];
            foreach ([$x->left,$x->right] as $side) {
                [$type, $value] = $this->typed($side, $scope);
                $kinds[] = match (true) {
                    $type==='const'=>is_int($value) ? 'int' : (is_bool($value) ? 'bool' : ($value instanceof BackedEnum ? $value::class : (is_string($value) && !is_numeric($value) && $value!=='' ? 'text' : throw new NoRust('a loose comparison')))),
                    in_array($type, ['int','column:i64','column:i32','column:i16'], true)=>'int', in_array($type, ['bool','column:bool'], true)=>'bool', in_array($type, ['str','column:String'], true)=>'str',
                    str_starts_with($type, 'enum:')=>substr($type, 5), in_array($type, ['column:Uuid','uuid'], true)=>'uuid', default=>throw new NoRust('a loose comparison'),
                };
            }
            // Zero is loosely null.
            if ($kinds[0]===$kinds[1] && $kinds[0]!=='str' || $kinds==['str','text'] || $kinds==['text','str']) return $this->condition_($x instanceof E\BinaryOp\Equal ? new E\BinaryOp\Identical($x->left, $x->right) : new E\BinaryOp\NotIdentical($x->left, $x->right), $scope);
            throw new NoRust('a loose comparison');
        }
        if ($x instanceof E\FuncCall && ($narrow=$this->narrowed($x, $scope))) return preg_replace('/\.clone\(\)$/', '', $narrow[0]).'.is_some()';
        if (($x instanceof E\BinaryOp\Identical || $x instanceof E\BinaryOp\NotIdentical) && in_array($constant=$this->quietly($x->right), [[null],[false],[true]], true)) {
            $left = $this->typed($x->left, $scope); $is = $x instanceof E\BinaryOp\Identical;
            if ($left[0][0]==='?' || str_starts_with($left[0], 'column:?')) {
                if (self::none($left[0], $constant[0])) return preg_replace('/\.clone\(\)$/', '', $left[1]).($is ? '.is_none()' : '.is_some()');
                if (is_bool($constant[0]) && in_array($left[0], ['?bool','column:?bool'], true)) return $left[1].($is ? ' == ' : ' != ').'Some('.var_export($constant[0], true).')';
                throw new NoRust('it compares a '.$left[0].' with '.var_export($constant[0], true));
            }
        }
        if ($x instanceof E\BinaryOp\Identical || $x instanceof E\BinaryOp\NotIdentical) {
            [$left, $right] = [$this->typed($x->left, $scope), $this->typed($x->right, $scope)];
            $sign = $x instanceof E\BinaryOp\Identical ? '==' : '!=';
            if (($on=$this->case($x->left, $scope)) && ($left=['enum:'.$on[0],$on[1]]) && $right[0]==='const' && $right[1]!==null && ($case = $right[1] instanceof BackedEnum ? $right[1] : substr($left[0], 5)::tryFrom((string)$right[1]))) return "{$left[1]} $sign ".$this->enums[substr($left[0], 5)].'::'.self::variant($case->name);
            if ($right[0]==='const' && $right[1]!==null && str_starts_with($left[0], 'column:')) {
                $of = preg_replace('/\.clone\(\)$/', '', $left[1]); $maybe = $left[0][7]==='?';
                $kind = substr($left[0], $maybe ? 8 : 7);
                if (($enum=array_search($kind, $this->enums, true)) && ($case=$right[1] instanceof BackedEnum ? $right[1] : $enum::tryFrom((string)$right[1]))) $to = "$kind::".self::variant($case->name);
                elseif ($kind==='String' && is_string($right[1])) { $to = quote($right[1]); if ($maybe) $of .= '.as_deref()'; }
                if (isset($to)) return "$of $sign ".($maybe ? "Some($to)" : $to);
            }
            // Two columns of the same type, of which either may be null.
            $plain = static fn(array $one)=>str_starts_with($one[0], 'column:') ? ltrim(substr($one[0], 7), '?') : null;
            if ($plain($left) && $plain($left)===$plain($right) && in_array($plain($left), ['Uuid','String','i32','i64'], true)) return implode(" $sign ", array_map(static fn($one)=>$one[0][7]==='?' ? $one[1] : "Some({$one[1]})", [$left,$right]));
            if ($left[0]==='str' && $right[0]==='str') return "{$left[1]} $sign {$right[1]}";
            if ($left[0]==='str' && $right[0]==='const' && is_string($right[1])) return "{$left[1]} $sign ".quote($right[1]);
            if ($this->label && ($right[0]!=='const' || is_int($right[1]))) {
                if (($a=self::integer($left))!==null && ($b=self::integer($right))!==null) return "($a) $sign ($b)";
            }
            if ($this->label && $left[0]==='column:bool' && $right[0]==='const' && is_bool($right[1])) return "{$left[1]} $sign ".var_export($right[1], true);
            if (in_array($left[0], ['int','bool'], true) && $right[0]==='const' && is_scalar($right[1])) return "{$left[1]} $sign ".var_export($right[1], true);
        }
        $found = $this->typed($x, $scope);
        if (in_array($found[0], ['column:?Uuid','column:?i32','column:?i64'], true) || str_starts_with($found[0], '?model:')) return preg_replace('/\.clone\(\)$/', '', $found[1]).'.is_some()';
        if ($found[0]==='const' && $this->label) return $found[1] ? 'true' : 'false';
        return $found[0]==='bool' ? $found[1] : throw new NoRust('a condition');
    }

    // A method of the application whose variables and result are expressions, with its arguments in place.
    private function inlined(string $class, string $name, array $args, array $scope): ?array
    {
        if (!method_exists($class, $name)) return null;
        $method = new ReflectionMethod($class, $name);
        if (!$method->getFileName()) return null;
        $node = $this->parse($method->getFileName())[$name] ?? null;
        $statements = $node?->stmts ?? [];
        // Of constants, and by functions that always give the same: PHP says now what it gives.
        $inner = [];
        if (isset($scope['this']) && !$method->isStatic()) $inner['this'] = $scope['this'];
        $given = array_map(fn($arg)=>$this->quietly($arg), $args);
        if (!in_array([], $given, true) && !(new NodeFinder)->findFirst($statements, static fn(Node $one)=>$one instanceof E\StaticCall || $one instanceof E\MethodCall || $one instanceof E\New_ || $one instanceof E\PropertyFetch || $one instanceof E\StaticPropertyFetch || $one instanceof E\Closure
            || $one instanceof E\FuncCall && !in_array(class_basename((string)$one->name), [...self::PURE,'explode','array_map','array_pad','intval','is_string','is_int','is_array','in_array','array_filter','ord','chr','strlen','mb_strlen'], true))) {
            try { return ['const', $method->invoke($method->isStatic() ? null : (new ReflectionClass($class))->newInstance(), ...array_map(static fn($one)=>$one[0], $given))]; } catch (Throwable) {}
        }
        if ($this->depth>4) throw new NoRust("it calls $name()");
        $before = ''; self::kept($node->params, $statements);
        foreach ($node->params as $at=>$param) {
            $found = $this->typed($args[$at] ?? $param->default ?? throw new NoRust("$name() without an argument"), $scope);
            // What waits for the database is asked once.
            if ($this->label && is_string($found[1]) && str_contains($found[1], '.await')) {
                $local = self::ident(Str::snake($param->var->name)).'_'.(++$this->labels);
                $before .= "let $local = {$found[1]}; ";
                $found = [$found[0],in_array($found[0], ['int','bool','uuid','float'], true) ? $local : "$local.clone()"];
            }
            $inner[$param->var->name] = $found;
        }
        $outer = $this->self;
        $this->self = $method->getDeclaringClass()->name;
        ++$this->depth;
        try {
            $made = $this->block($this->inPlace($statements), $inner, $name);
            return $before==='' ? $made : (is_string($made[1]) && $made[0]!=='pick' ? [$made[0],"{ $before{$made[1]} }"] : throw new NoRust("it calls $name()"));
        } finally {
            --$this->depth;
            $this->self = $outer;
        }
    }

    // Whether a query gives the deleted rows after one of the calls that say so.
    private function trashing(string $name, array $args, bool $trashed): bool
    {
        if (!$args) return true;
        $given = $this->quietly($args[0]->value) ?: throw new NoRust("$name() of something that is not constant");
        // withTrashed(false) is withoutTrashed().
        if ($name==='withTrashed') return (bool)$given[0];
        return $trashed || in_array(SoftDeletingScope::class, (array)$given[0], true);
    }

    // Model::where(...)->value('id'): the column of the first row that matches, which must be there.
    private function queried(E $x): ?array
    {
        if (!$x instanceof E\MethodCall || (string)$x->name!=='value' || count($x->args)!==1) return null;
        $calls = [];
        for ($at=$x->var;$at instanceof E\MethodCall;$at=$at->var) array_unshift($calls, $at);
        if (!$at instanceof E\StaticCall || !isset($this->models[$class=(string)$at->class]) || !in_array((string)$at->name, ['where','query'], true)) return null;
        $m = $this->models[$class];
        $chain = new E\Variable('query');
        if ((string)$at->name==='where') $chain = new E\MethodCall($chain, 'where', $at->args);
        foreach ($calls as $call) $chain = new E\MethodCall($chain, $call->name, $call->args);
        $types = [];
        $kept = $this->lifted; $this->lifted = false;
        try { $where = $chain instanceof E\Variable ? [] : $this->conditions($m, $chain, 'query', $types); $trashed = $this->lifted; } finally { $this->lifted = $kept; }
        if ($m['soft'] && !$trashed) $where[] = $m['name'].'::'.self::ident($m['fields'][$m['soft']]['field']).'.is_null()';
        $field = $m['fields'][$this->constant($x->args[0]->value)] ?? throw new NoRust('no such column');
        $this->shown($m, $field['column'], null);
        return ["found:{$field['type']}", "crate::fake::found({$m['name']}::query()".($where ? '.filter('.implode(' & ', $where).')' : '').', |row| '.$this->showsDay($m, $field, 'row.'.self::ident($field['field']).'.clone()', $field['nullable']).", \"no {$m['name']} for the factory: has the database been seeded?\")"];
    }

    // A call to Faker as [type, Rust].
    private function faked(string $name, string $fake, array $nodes, array $scope): ?array
    {
        if ($name==='dateTimeBetween') {
            if (count($nodes)>2) return null;
            [$from, $to] = array_map(function (?E $node) use ($scope): array {
                $found = $node ? $this->typed($node, $scope) : ['const','now'];
                if ($found[0]!=='const' || !is_string($found[1])) return $found;
                if ($found[1]==='now') return ['zoned','crate::dates::now()'];
                if (!preg_match('/^([+-]\d+) ?(day|week|month|year)s?$/', $found[1], $move)) return $found;
                return ['zoned', in_array($move[2], ['month','year'], true) ? 'crate::dates::overflowing(crate::dates::now(), '.(int)$move[1]*($move[2]==='year' ? 12 : 1).')' : "crate::dates::now().plus(laravel::time::ToSpan::{$move[2]}s(".(int)$move[1].'_i64))'];
            }, [$nodes[0] ?? new S\String_('-30 years'), $nodes[1] ?? null]);
            return $from[0]==='zoned' && $to[0]==='zoned' ? ['zoned',"crate::dates::between(fake, {$from[1]}, {$to[1]})"] : null;
        }
        if (in_array($name, ['numerify','lexify','bothify'], true) && $nodes && !$this->quietly($nodes[0])) {
            if ($fake!=='fake') throw new NoRust("unique()->$name() of a text that is computed");
            [$type, $value] = $this->typed(new E\Cast\String_($nodes[0]), $scope);
            return $type==='str' ? ['str',"crate::fake::$name(fake, &$value)"] : null;
        }
        if ($name==='randomElement' && count($nodes)===1 && !$this->quietly($nodes[0]) && ($list=$this->typed($nodes[0], $scope))[0]==='picks') return ['str',"fake.pick({$list[1]}).to_string()"];
        if ($name==='numberBetween' && count($nodes)===2 && !$this->quietly($nodes[1]) && $nodes[1] instanceof E\Cast\Int_ && $nodes[1]->expr instanceof E\BinaryOp\Mul && is_float($part=$this->quietly($nodes[1]->expr->right)[0] ?? null)) {
            // numberBetween(1, (int) ($total * 0.2))
            $of = $this->typed($nodes[1]->expr->left, $scope);
            $by = 10**strlen(substr((string)strrchr((string)$part, '.'), 1));
            return $of[0]==='int' ? ['int',"$fake.number::<i64>(".(int)$this->constant($nodes[0])."..=({$of[1]} * ".(int)round($part*$by)." / $by))"] : null;
        }
        $args = array_map(fn($node)=>$this->constant($node), $nodes);
        if ($found = $this->more($name, $fake!=='fake', $args)) return $found;
        if ($name==='format' && count($args)===1) return $this->faked((string)$args[0], $fake, [], $scope);
        $float = static fn($value)=>var_export((float)$value, true);
        return match (true) {
            $name==='randomElement' && is_array($args[0] ?? null) && $args[0]=>$this->picked(array_values($args[0])),
            $name==='boolean'=>['bool','fake.boolean('.($args[0] ?? 50).')'],
            $name==='numberBetween' && count($args)===2=>['int',"$fake.number::<i64>({$args[0]}..={$args[1]})"],
            $name==='randomFloat' && count($args)===3=>["decimal:{$args[0]}:{$args[1]}:{$args[2]}", 'fake.float('.$float($args[1]).'..='.$float($args[2]).')'],
            $name==='uuid'=>['uuid','fake.uuid()'], $name==='sha256'=>['str','crate::fake::hex(fake, 64)'],
            $name==='sentence' && count($args)<=2=>['str','fake.sentence()'], $name==='paragraph'=>['str','fake.paragraph()'],
            $name==='words' && ($args[1] ?? false)===true=>['str','fake.words('.(int)$args[0].')'],
            in_array($name, ['numerify','lexify','bothify'], true)=>['str',"crate::fake::$name(fake, ".quote((string)($args[0] ?? ['numerify'=>'###','lexify'=>'????','bothify'=>'## ??'][$name])).')'],
            in_array($name, ['name','firstName','lastName','userName','word','slug','company','url'], true)=>['str',"$fake.".Str::snake($name).'()'],
            $name==='regexify' && ($shape=self::shape((string)($args[0] ?? '')))!==null=>['str',$shape], $name==='randomLetter'=>['str','crate::fake::among(fake, "abcdefghijklmnopqrstuvwxyz", 1)'], $name==='sha1'=>['str','crate::fake::hex(fake, 40)'], $name==='md5'=>['str','crate::fake::hex(fake, 32)'],
            $name==='streetName'=>['str','format!("Calle {}", fake.last_name())'], $name==='secondaryAddress'=>['str','format!("Apt. {}", fake.number::<i64>(100..=999))'],
            $name==='monthName'=>['pick',['January','February','March','April','May','June','July','August','September','October','November','December']],
            $name==='jobTitle'=>['pick',['Accountant','Engineer','Technician','Office Clerk','Sales Manager','Teacher']],
            $name==='phoneNumber'=>['str',"$fake.phone_number()"],
            $name==='password' && (int)($args[0] ?? 6)<=($args[1] ?? 20)=>['str',"$fake.alphanumeric(".max((int)($args[0] ?? 6), min(12, (int)($args[1] ?? 20))).')'],
            in_array($name, ['streetAddress','city','state','country','countryCode','ipv4','ipv6'], true)=>['str','fake.'.Str::snake($name).'()'],
            in_array($name, ['email','safeEmail','companyEmail','freeEmail'], true)=>['str',"$fake.email()"],
            in_array($name, ['postcode'], true)=>['str','fake.postal_code()'],
            default=>null,
        };
    }

    private array $places = [];      // where the numbers of a unique pattern begin => the pattern

    // What Faker gives and laravel-rust's has no function for: of the same type, length and range.
    private function more(string $name, bool $unique, array $args): ?array
    {
        $one = 'fake.unique().alphanumeric(8)';
        $between = static fn(string $from, string $to)=>['zoned',"crate::dates::between(fake, $from, $to)"];
        $ago = static fn(int $months)=>"crate::dates::overflowing(crate::dates::now(), -$months)";
        $count = static fn(int $at, int $else)=>is_int($args[$at] ?? null) ? $args[$at] : $else;
        if ($unique) {
            // The words of a text that is unique end in some characters of their own.
            if (in_array($name, ['words','sentence','paragraph','text','city','streetAddress','catchPhrase','jobTitle','realText'], true)) {
                $found = $name==='words' && ($args[1] ?? false)!==true ? null : ($this->more($name, false, $args) ?? $this->faked($name, 'fake', array_map(static fn($value)=>new E\ConstFetch(new Node\Name(var_export($value, true))), []), []));
                return $name==='words' && ($args[1] ?? false)===true ? ['str','format!("{} {}", fake.words('.$count(0, 3)."), $one)"] : ($found && $found[0]==='str' && $name!=='text' ? ['str',"format!(\"{} {}\", {$found[1]}, $one)"] : ($name==='text' ? ['str',"crate::fake::lorem(fake, {$count(0, 200)}, true)"] : null));
            }
            if (in_array($name, ['numerify','lexify','bothify'], true)) {
                $shape = (string)($args[0] ?? ['numerify'=>'###','lexify'=>'????','bothify'=>'## ??'][$name]);
                // As many as each mark can be, which is what shaped() counts by.
                $marks = array_intersect_key(['#'=>10,'%'=>9,'?'=>26,'*'=>36], array_flip(['numerify'=>['#','%'],'lexify'=>['?'],'bothify'=>['#','%','?','*']][$name])); $all = 1;
                foreach ($marks as $mark=>$many) $all *= $many**substr_count($shape, $mark);
                // The numbers that are out are of every pattern: each one takes its own, which spell the same from any multiple of $all.
                // Two whose hash is the same go apart, and two places are never side by side.
                $place = (crc32("$name $shape") & 0x1fffffff) * 2;
                while (($this->places[$place] ??= "$name $shape")!=="$name $shape") $place += 2;
                $from = $all<2**31 ? intdiv($place * 2**31, $all) * $all : 0;
                return ['str','crate::fake::shaped('.quote($shape).', '.quote(implode('', array_keys($marks))).', fake.unique().number::<i64>('.$from.'..='.(int)min(9e18, $from+$all-1).'))'];
            }
            return match ($name) {
                'randomNumber'=>['int','fake.unique().number::<i64>(0..='.(10**$count(0, 6)-1).')'],
                'ean13'=>['str','fake.unique().number::<i64>(1_000_000_000_000..=9_999_999_999_999).to_string()'], 'ean8'=>['str','fake.unique().number::<i64>(10_000_000..=99_999_999).to_string()'],
                'hexColor'=>['str','format!("#{}", crate::fake::digits(fake.unique().number::<i64>(0..=16_777_215), 6, 16))'],
                'countryCode','stateAbbr'=>['str','crate::fake::digits(fake.unique().number::<i64>(0..=675), 2, 26).to_uppercase()'], 'currencyCode'=>['str','crate::fake::digits(fake.unique().number::<i64>(0..=17575), 3, 26).to_uppercase()'],
                'domainName'=>['str',"format!(\"{}.com\", $one.to_lowercase())"], 'domainWord'=>['str',"$one.to_lowercase()"], 'postcode'=>['str','format!("{:05}", fake.unique().number::<i64>(0..=99_999))'],
                'ipv4','localIpv4'=>['str','std::net::Ipv4Addr::from_bits(fake.unique().number::<u32>(0x0b00_0000..=0xdfff_ffff)).to_string()'],
                'ipv6'=>['str','std::net::Ipv6Addr::from_bits(0x2001_0db8_u128 << 96 | u128::from(fake.unique().number::<u32>(1..=0xffff_ffff))).to_string()'],
                // One that laravel-rust does not keep apart.
                'uuid','sha256','sha1','md5','name','firstName','lastName','userName','word','slug','company','url','email','safeEmail','companyEmail','freeEmail','phoneNumber','numberBetween'=>null,
                default=>throw new NoRust("fake()->unique()->$name()"),
            };
        }
        return match ($name) {
            'words'=>($args[1] ?? false)===true ? null : ['json','json!((0..'.$count(0, 3).').map(|_| fake.word()).collect::<Vec<String>>())'],
            'text','realText'=>['str',"crate::fake::lorem(fake, {$count(0, 200)}, false)"], 'sentence'=>count($args)<1 ? null : ['str',"crate::fake::sentence(fake, {$count(0, 6)})"],
            'paragraphs'=>($args[1] ?? false)===true ? ['str',"fake.paragraphs({$count(0, 3)})"] : null, 'catchPhrase','bs'=>['str','fake.words(3)'], 'title'=>['pick',['Mr.','Mrs.','Ms.','Dr.']],
            'randomNumber'=>['int','fake.number::<i64>('.(($args[1] ?? false) ? 10**($count(0, 1)-1) : 0).'..='.(10**$count(0, 6)-1).')'], 'randomDigit'=>['int','fake.number::<i64>(0..=9)'], 'randomDigitNotNull'=>['int','fake.number::<i64>(1..=9)'],
            'hexColor','safeHexColor'=>['str','format!("#{}", crate::fake::hex(fake, 6))'], 'colorName','safeColorName'=>['pick',['black','navy','green','teal','red','purple','olive','gray','blue','lime','aqua','yellow']],
            'date'=>count($args)===0 || $args===['Y-m-d'] ? ['date','crate::dates::between(fake, '.$ago(360).', crate::dates::now()).date()'] : null,
            'time'=>count($args)===0 || $args===['H:i:s'] ? ['str','format!("{:02}:{:02}:{:02}", fake.number::<i64>(0..=23), fake.number::<i64>(0..=59), fake.number::<i64>(0..=59))'] : ($args===['H:i'] ? ['str','format!("{:02}:{:02}", fake.number::<i64>(0..=23), fake.number::<i64>(0..=59))'] : null),
            'dateTime','dateTimeAD'=>$args ? null : $between($ago(360), 'crate::dates::now()'), 'dateTimeThisDecade'=>$args ? null : $between($ago(120), 'crate::dates::now()'), 'dateTimeThisYear'=>$args ? null : $between($ago(12), 'crate::dates::now()'), 'dateTimeThisMonth'=>$args ? null : $between($ago(1), 'crate::dates::now()'),
            'year'=>$args ? null : ['str','fake.number::<i64>(1990..=2025).to_string()'], 'unixTime'=>$args ? null : ['int','fake.number::<i64>(0..=1_700_000_000)'], 'dayOfMonth'=>$args ? null : ['str','format!("{:02}", fake.number::<i64>(1..=28))'], 'month'=>$args ? null : ['str','format!("{:02}", fake.number::<i64>(1..=12))'], 'dayOfWeek'=>$args ? null : ['pick',['Monday','Tuesday','Wednesday','Thursday','Friday','Saturday','Sunday']],
            'latitude'=>['float','fake.float('.var_export((float)($args[0] ?? -90), true).'..='.var_export((float)($args[1] ?? 90), true).')'], 'longitude'=>['float','fake.float('.var_export((float)($args[0] ?? -180), true).'..='.var_export((float)($args[1] ?? 180), true).')'],
            'ean13','isbn13'=>['str','fake.number::<i64>(1_000_000_000_000..=9_999_999_999_999).to_string()'], 'ean8'=>['str','fake.number::<i64>(10_000_000..=99_999_999).to_string()'], 'buildingNumber'=>['str','fake.number::<i64>(1..=9999).to_string()'],
            'localIpv4'=>['str','format!("192.168.{}.{}", fake.number::<i64>(0..=255), fake.number::<i64>(1..=254))'], 'macAddress'=>['str','(0..6).map(|_| crate::fake::hex(fake, 2).to_uppercase()).collect::<Vec<String>>().join(":")'],
            'domainName'=>['str','format!("{}.com", fake.word())'], 'domainWord'=>['str','fake.word()'], 'currencyCode'=>['pick',['EUR','USD','GBP','CHF','JPY','CAD','AUD','SEK']], 'languageCode'=>['pick',['en','es','fr','de','it','pt','nl','pl']], 'locale'=>['pick',['en_US','es_ES','fr_FR','de_DE','it_IT']],
            'stateAbbr'=>['pick',['AL','CA','FL','GA','NY','OH','TX','WA']], 'streetSuffix'=>['pick',['Street','Avenue','Road','Lane']], 'timezone'=>['pick',['Europe/Madrid','Europe/Paris','America/New_York','Asia/Tokyo','UTC']], 'fileExtension'=>['pick',['pdf','png','jpg','txt','zip']], 'mimeType'=>['pick',['application/pdf','image/png','image/jpeg','text/plain']],
            'userAgent'=>['str','format!("Mozilla/5.0 (X11; Linux x86_64) Gecko/20100101 Firefox/{}.0", fake.number::<i64>(90..=140))'], 'swiftBicNumber'=>['str','format!("{}ESMM", crate::fake::among(fake, "ABCDEFGHIJKLMNOPQRSTUVWXYZ", 4))'], 'bankAccountNumber'=>['str','fake.number::<i64>(1_000_000_000..=9_999_999_999).to_string()'], 'iban'=>['str','format!("ES{}", (0..22).map(|_| char::from(b\'0\' + fake.number::<u8>(0..=9))).collect::<String>())'],
            'creditCardNumber'=>['str','fake.number::<i64>(4_000_000_000_000_000..=4_999_999_999_999_999).to_string()'], 'creditCardType'=>['pick',['Visa','MasterCard','American Express']], 'emoji'=>['str','"\u{1F600}".to_string()'], 'imageUrl'=>['str','format!("https://via.placeholder.com/640x480.png/{}", crate::fake::hex(fake, 6))'], 'e164PhoneNumber'=>['str','format!("+{}", fake.number::<i64>(10_000_000_000..=99_999_999_999))'],
            'companySuffix'=>['pick',['Inc','Ltd','LLC','Group']], 'streetName'=>null, 'address'=>['str','format!("{}, {} {}", fake.street_address(), fake.postal_code(), fake.city())'], default=>null,
        };
    }

    // A text of the shape of a simple regular expression: (a|b), [a-z]{3}, \d and plain characters.
    private static function shape(string $pattern): ?string
    {
        if (!preg_match('/^(?:\((?:[\w|]+)\)|\[[a-zA-Z0-9-]+\](?:\{\d+\})?|\\\\d(?:\{\d+\})?|[\w -])+$/', $pattern)) return null;
        preg_match_all('/\(([\w|]+)\)|(\[[a-zA-Z0-9-]+\]|\\\\d)(?:\{(\d+)\})?|([\w -])/', $pattern, $parts, PREG_SET_ORDER);
        $format = ''; $values = [];
        foreach ($parts as $part) {
            if (($part[4] ?? '')!=='') { $format .= $part[4]; continue; }
            $format .= '{}';
            $values[] = $part[1]!=='' ? 'fake.pick(&['.implode(', ', array_map(quote(...), explode('|', $part[1]))).'])'
                : 'crate::fake::among(fake, '.quote(implode('', array_filter(array_map(chr(...), range(32, 126)), static fn($mark)=>preg_match("/{$part[2]}/", $mark)===1))).', '.(($part[3] ?? '')!=='' ? $part[3] : 1).')';
        }
        return count($values)===1 && $format==='{}' ? $values[0] : 'format!('.implode(', ', [quote($format),...$values]).')';
    }

    private function picked(array $values): ?array
    {
        if (array_all($values, static fn($value)=>is_string($value))) return ['pick',$values];
        if ($values && $values[0] instanceof BackedEnum && is_string($values[0]->value) && array_all($values, static fn($value)=>$value instanceof $values[0])) return ['enum:'.$values[0]::class,'*fake.pick(&['.implode(', ', array_map(fn($value)=>$this->enum($value::class).'::'.self::variant($value->name), $values)).'])'];
        if ($values && array_all($values, static fn($value)=>is_bool($value))) return ['bool','*fake.pick(&['.implode(', ', array_map(static fn($value)=>var_export($value, true), $values)).'])'];
        if ($values && array_all($values, static fn($value)=>is_int($value) || is_float($value)) && array_filter($values, is_float(...))) return ['float','*fake.pick(&['.implode(', ', array_map(static fn($value)=>var_export((float)$value, true).'_f64', $values)).'])'];
        return array_all($values, static fn($value)=>is_int($value)) ? ['int','*fake.pick(&['.implode(', ', array_map(static fn($value)=>"{$value}_i64", $values)).'])'] : null;
    }

    private static function json(mixed $value): string
    {
        return json_encode($value instanceof BackedEnum ? $value->value : $value, JSON_UNESCAPED_UNICODE|JSON_UNESCAPED_SLASHES|JSON_THROW_ON_ERROR|JSON_PRESERVE_ZERO_FRACTION);
    }

    // A typed value as a column takes it.
    private function fit(array $field, string $type, mixed $value): string
    {
        if ($type==='const') return $field['text'] && is_array($value) ? 'json!('.self::json($value).').to_string()' : $this->literal($field, $value);
        if (str_starts_with($type, 'found:')) return substr($type, 6)===$field['type'] ? $value : throw new NoRust('a '.substr($type, 6)." for a {$field['type']}");
        if ($this->async && !$field['nullable'] && ($type[0]==='?' || str_starts_with($type, 'column:?'))) {
            return $this->fit($field, $type[0]==='?' ? substr($type, 1) : 'column:'.substr($type, 8), "$value.ok_or_else(|| laravel::Error::msg(\"a null for `{$field['field']}`\"))?");
        }
        if ($type[0]==='?') {
            if (!$field['nullable']) throw new NoRust('it may be null');
            $inner = $this->fit($field, substr($type, 1), 'value');
            return $inner==='value' ? "($value)" : "($value).map(|value| $inner)";
        }
        $column = $field['type'];
        if ($type==='pick') {
            $written = array_map(fn($one)=>$this->literal($field, $one), $value);
            return $field['enum'] || $column!=='String' ? '*fake.pick(&['.implode(', ', $written).'])' : 'fake.pick(&['.implode(', ', $written).']).to_string()';
        }
        if (str_starts_with($type, 'decimal:')) {
            [, $scale, $from, $to] = explode(':', $type);
            return match (true) {
                $column==='Decimal' && (float)$from===floor((float)$from) && (float)$to===floor((float)$to)=>'fake.decimal('.(int)$from.'..='.(int)$to.", $scale)",
                $column==='Decimal'=>"Decimal::try_from(crate::fake::rounded($value, $scale)).expect(\"a decimal\")",
                $column==='f64'=>"(($value) * 1e$scale).round() / 1e$scale", $column==='f32'=>"crate::fake::rounded($value, $scale) as f32", in_array($column, ['i16','i32','i64'], true)=>"($value) as $column", $column==='String'=>"crate::fake::rounded($value, $scale).to_string()", default=>throw new NoRust("randomFloat() for a $column"),
            };
        }
        if (str_starts_with($type, 'enum:') && $column==='String') return "crate::fake::text(&$value)";
        if (str_starts_with($type, 'enum:')) return $field['enum']===substr($type, 5) ? $value : throw new NoRust("another enum for a $column");
        if (str_starts_with($type, 'column:')) {
            $from = substr($type, 7);
            if ($from==='Uuid' && $column==='String') return "$value.to_string()";
            if ($from==='i64' && in_array($column, ['i32','i16'], true)) return "$column::try_from($value).expect(\"it fits the column\")";
            if ($column==='String' && in_array($from, $this->enums, true)) return "crate::fake::text(&$value)";
            if (in_array($from, ['i16','i32','i64'], true) && $column==='Decimal') return "Decimal::from($value)";
            if (in_array($from, ['i16','i32'], true) && $column==='i64') return "i64::from($value)";
            if ($from==='Date' && $column==='Timestamp' && !$field['zone']) return "crate::dates::midnight($value)";
            if ($from[0]==='?' && $field['nullable'] && $from!=="?$column") return "$value.map(|value| ".$this->fit($field, 'column:'.substr($from, 1), 'value').')';
            return $from===$column || $from==="?$column" && $field['nullable'] ? $value : throw new NoRust("a $from for a $column");
        }
        return match (true) {
            $type==='key' && $column==='Uuid'=>"$value.uuid", $type==='key' && $column==='String'=>"$value.uuid.to_string()",
            $type==='key' && in_array($column, ['i64','i32'], true)=>"$value.id".($column==='i32' ? '.and_then(|id| i32::try_from(id).ok())' : '').'.expect("a model with a number for its key")',
            $type==='password' && $column==='PasswordHash'=>$value,
            $type==='str' && $column==='String'=>$value,
            // The morph name of a model, in a column of numbers.
            $type==='str' && in_array($column, ['i64','i32','i16'], true) && str_ends_with($value, '.kind.to_string()')=>substr($value, 0, -12).".parse::<$column>().expect(\"a morph name that is a number\")",
            $type==='str' && $field['enum']!==null=>"serde_json::from_value::<$column>(json!($value)).expect(\"a case\")",
            $type==='uuid' && $column==='Uuid', $type==='bool' && $column==='bool', $type==='json' && $column==='Json<Value>', $type==='int' && $column==='i64', $type==='date' && $column==='Date'=>$value,
            $type==='str' && $column==='Uuid', $type==='str' && $column==='Date', $type==='str' && $column==='Time'=>"$value.parse::<$column>().expect(\"a ".strtolower($column).'")',
            $type==='str' && $column==='Timestamp' && !$field['zone']=>"crate::dates::read(&$value)",
            $type==='str' && $column==='Encrypted<String>', $type==='json' && $column==='Encrypted<Value>'=>$value,
            $type==='float' && $column==='Decimal'=>str_contains($value, ' / ') || str_contains($value, ' * ') ? "Decimal::try_from(crate::fake::shown($value)).expect(\"a decimal\")" : "Decimal::try_from($value).expect(\"a decimal\")", $type==='float' && $column==='f64'=>str_contains($value, ' / ') || str_contains($value, ' * ') ? "crate::fake::shown($value)" : $value,
            $type==='json' && $column==='String' && $field['text']=>"$value.to_string()",
            $type==='str' && $column==='Decimal'=>"$value.parse::<Decimal>().expect(\"a decimal\")", $type==='decimal' && $column==='Decimal'=>$value,
            $type==='zoned' && $column==='String'=>"$value.strftime(\"%Y-%m-%d %H:%M:%S\").to_string()",
            $type==='uuid' && $column==='String', $type==='date' && $column==='String'=>"$value.to_string()",
            $type==='int' && in_array($column, ['i32','i16'], true)=>"$column::try_from($value).expect(\"it fits the column\")",
            $type==='int' && $column==='Decimal'=>"Decimal::from($value)", $type==='int' && $column==='String'=>"$value.to_string()",
            $type==='str' && $column==='Json<Value>'=>"json!($value)", $type==='int' && $column==='Json<Value>'=>"json!($value)",
            $type==='json' && $column==='Json<Value>'=>$value,
            $type==='zoned' && $column==='Timestamp'=>self::dateFor($field, "&$value"),
            $type==='zoned' && $column==='Date'=>"$value.date()",
            $type==='date' && $column==='Timestamp' && (!$field['zone'] || config('app.timezone')==='UTC')=>"crate::dates::midnight($value)",
            $type==='int' && $column==='f64'=>"($value) as f64", $type==='int' && $column==='bool'=>"($value) != 0", $type==='uuid' && $column==='Json<Value>'=>"json!($value)",
            $type==='bool' && $column==='String'=>"if $value { \"1\" } else { \"0\" }.to_string()", $type==='bool' && in_array($column, ['i16','i32','i64'], true)=>"$column::from($value)",
            $type==='float' && $column==='String'=>"$value.to_string()", $type==='float' && $column==='f32'=>"$value as f32",
            default=>throw new NoRust("a $type for a $column"),
        };
    }

    // --- Writing ------------------------------------------------------------

    // Writes a file of its own. One without its first line is somebody's: it stays. An empty one is a write that was cut short.
    private function put(string $path, string $rust): void
    {
        if (is_file($path) && ($old=(string)file_get_contents($path))!=='' && !str_starts_with($old, self::MARK)) {
            $this->skip($path, 'kept', basename($path), 'written by hand');
            $this->kept[] = $path;
            return;
        }
        $rust = preg_replace(['/\.clone\(\)(?=(?:\.clone\(\))*\.(?:clone|to_string|trim|to_(?:ascii_)?(?:lowercase|uppercase)|is_some|is_none|as_deref|as_ref|get|find|rfind)\()/','/\.to_string\(\)(?=\.to_string\(\))/'], '', $rust);
        if (file_put_contents("$path.new", self::MARK."\n".$rust)===false || !rename("$path.new", $path)) throw new RuntimeException("cannot write $path");
        $this->written[] = $path;
    }

    public function write(string $output): void
    {
        // What needs a factory or a state that is not translated goes too, until nothing does.
        $has = fn(array $need)=>str_ends_with($need[1], '()') || str_starts_with($need[1], '.') || isset($this->models[$need[0]]['factory']) && ($need[1]==='definition' || isset($this->models[$need[0]]['factory']['states'][$need[1]]));
        do {
            $again = false;
            foreach ($this->models as $class=>&$m) {
                if (!isset($m['factory'])) continue;
                foreach ($m['factory']['definition'][1] as $need) if (!$has($need)) {
                    $this->skip($class, 'factory', $class, "it needs {$need[0]}'s {$need[1]}, which is not translated");
                    unset($m['factory']);
                    $again = true;
                    continue 2;
                }
                foreach ($m['factory']['states'] as $state=>[$_, $needs]) foreach ($needs as $need) if (!$has($need)) {
                    $this->skip($class, 'state', $state, "it needs {$need[0]}'s {$need[1]}, which is not translated");
                    unset($m['factory']['states'][$state]);
                    $again = true;
                    break;
                }
            }
            unset($m);
        } while ($again);
        foreach ($this->models as $class=>&$m) {
            $made = '';
            foreach (isset($m['factory']) ? $m['making'] ?? [] : [] as [$rust,$needs]) {
                foreach ($needs as $need) if (!$has($need)) {
                    $this->skip($class, 'state', 'configure', "it needs {$need[0]}'s {$need[1]}, which is not translated");
                    continue 2;
                }
                $made .= $rust==='/*PHP*/' ? $this->completed($m) : $this->placed($rust);
                $m['factory']['definition'][1] = [...$m['factory']['definition'][1],...$needs];
                $this->done('afterMaking');
            }
            [$marks, $test, $clear] = $made==='' ? ['','',''] : $this->marks($m);
            foreach (isset($m['factory']) ? $m['after'] ?? [] : [] as [$field,$child]) {
                if (!$has([$child,'definition'])) { $this->skip($class, 'state', 'configure', "it needs {$child}'s definition, which is not translated"); continue; }
                $marks .= "            $field: [crate::models::{$this->models[$child]['name']}::factory().create()],\n";
                $m['factory']['definition'][1][] = [$child,'definition'];
                $this->skip($class, 'difference', 'configure', "each row has a $field of its own, also when a test gives it others with has()");
                $this->done('afterCreating');
            }
            if (isset($m['factory'])) $m['factory']['definition'][0] = str_replace('/*MARKS*/', $marks, $m['factory']['definition'][0]);
            if (isset($m['hooks'])) $m['hooks'] = str_replace('/*MADE*/', $made==='' ? '' : "        // A row of the factory, which marks it with a date that no row has: what PHP's afterMaking() does.\n        if $test { ".(isset($m['making'][0]) && $m['making'][0][0]==='/*PHP*/' ? $made.$clear : $clear.$made)."}\n", $m['hooks']);
        }
        unset($m);
        foreach ($this->models as &$m) if (isset($m['factory'])) {
            $m['factory']['definition'][0] = $this->placed($m['factory']['definition'][0]);
            foreach ($m['factory']['states'] as &$state) $state[0] = $this->placed($state[0]);
            unset($state);
            foreach ($m['factory']['withs'] as &$with) $with = $this->placed($with);
            unset($with);
            // The advice of an error names only what is there.
            $advice = static fn(string $rust)=>preg_replace_callback('/, or use with_(\w+)\(\)/', static fn($found)=>isset($m['factory']['withs'][$found[1]]) ? $found[0] : '', $rust);
            $m['factory']['definition'][0] = $advice($m['factory']['definition'][0]);
            foreach ($m['factory']['states'] as &$state) $state[0] = $advice($state[0]);
            unset($state);
            $m['factory']['withs'] = array_map($advice, $m['factory']['withs']);
        }
        unset($m);
        foreach ($this->models as &$m) if (isset($m['factory'])) {
            $this->done('factories');
            $this->needed[$m['class']] = ['definition'=>array_values(array_unique($m['factory']['definition'][1], SORT_REGULAR)),...array_map(static fn($state)=>array_values(array_unique($state[1], SORT_REGULAR)), $m['factory']['states'])];
            $this->done['factory states'] = ($this->done['factory states'] ?? 0)+count($m['factory']['states']);
            $m['factory'] = "#[factory({$m['name']})]\npub struct {$m['name']}Factory;\n\nimpl {$m['name']}Factory {\n".$m['factory']['definition'][0].implode('', array_column($m['factory']['states'], 0)).implode('', $m['factory']['withs'])."}\n";
        }
        unset($m);
        $this->put($output.'/dates.rs', strtr(file_get_contents(__DIR__.'/models/dates.rs'), ['APP_TIMEZONE_NAME'=>config('app.timezone')]));
        $this->put($output.'/fake.rs', file_get_contents(__DIR__.'/models/fake.rs'));
        if (getenv('LARAVEL_TEST_MODELS_EVENTS')==='php') $this->put($output.'/backend.rs', file_get_contents(__DIR__.'/models/backend.rs'));
        $this->connections($output);
        if (!is_dir($output.'/models')) mkdir($output.'/models');
        $mods = $uses = '';
        foreach ($this->models as $class=>$m) {
            $file = Str::snake($m['name']);
            $this->put("$output/models/$file.rs", $this->model($m));
            if (end($this->kept)==="$output/models/$file.rs") $this->models[$class]['kept'] = "models/$file.rs";
            $mods .= 'mod '.self::ident($file).";\n";
            $uses .= 'pub use '.self::ident($file).'::'.(isset($m['factory']) ? "{{$m['name']}, {$m['name']}Factory}" : $m['name']).";\n";
        }
        $this->put($output.'/models/morphable.rs', $this->morphable());
        $mods .= "mod morphable;\n";
        $uses .= "pub use morphable::{Morphable, Morphed};\n";
        $this->put($output.'/models/mod.rs', "#![allow(non_snake_case, unreachable_code, unused_assignments, unused_imports, unused_mut, unused_parens, unused_variables)]\n\n$mods\n$uses");
        ksort($this->enums);
        $rust = "use laravel::prelude::*;\nuse serde::{Deserialize, Serialize};\n";
        foreach ($this->enums as $class=>$name) {
            $rust .= "\n/// `$class`\n#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]\npub enum $name {\n";
            foreach ($class::cases() as $case) $rust .= '    #[serde(rename = '.quote((string) $case->value).")]\n    ".self::variant($case->name).",\n";
            $rust .= "}\n";
        }
        $this->put($output.'/enums.rs', $rust);
        file_put_contents($output.'/report.json', json_encode(['translated'=>$this->done+['models'=>count($this->models),'enums'=>count($this->enums)],'accessors'=>$this->accessors,'left'=>array_values($this->report),'kept'=>array_values(array_map(basename(...), array_diff($this->kept, array_map(static fn($one)=>"$output/$one", array_filter(array_column($this->models, 'kept')))))),'models'=>$this->trust()], JSON_PRETTY_PRINT|JSON_UNESCAPED_UNICODE|JSON_UNESCAPED_SLASHES|JSON_THROW_ON_ERROR));
    }

    // The models of the morph map. A morph key is a uuid, which a model holds as its key or in
    // its own `uuid` column, or a number, which is always the key.
    /** @var array<string, class-string>|null */
    private ?array $morphs = null;

    // The name that a polymorphic relation stores => its model: the morph map and, for an application that
    // does not require it, the name of the class of the others that have such a relation.
    private function morphs(): array
    {
        if ($this->morphs!==null) return $this->morphs;
        $morphs = R\Relation::morphMap();
        if (!R\Relation::requiresMorphMap()) foreach ($this->models as $class=>$_) {
            if (in_array($class, $morphs, true)) continue;
            foreach ((new ReflectionClass($class))->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
                $type = $method->getReturnType();
                if (!$type instanceof ReflectionNamedType || !is_a($type->getName(), R\MorphOneOrMany::class, true) && !is_a($type->getName(), R\MorphToMany::class, true)) continue;
                $morphs[$class] = $class;
                break;
            }
        }
        return $this->morphs = $morphs;
    }

    // The column by which a polymorphic key of that type finds a model, if any.
    private function morphColumn(array $m, string $type): ?string
    {
        $key = $m['fields'][$m['key']]['type'];
        if ($key===$type || $type==='i64' && in_array($key, ['i32','i16'], true)) return $m['key'];
        return $type==='Uuid' && ($m['fields']['uuid']['type'] ?? '')==='Uuid' ? 'uuid' : null;
    }

    // The function of Morphable that finds the parent of a relation by a key of that type, or null. Each model has one column for it.
    private function morphBy(R\MorphTo $relation, string $type): ?string
    {
        $owner = $relation->getOwnerKeyName();
        if ($owner!==null) foreach ($this->morphs() as $class) if (isset($this->models[$class]) && !in_array($this->morphColumn($this->models[$class], $type), [null,$owner], true)) throw new NoRust("its parent goes by $owner");
        return ['Uuid'=>'by_uuid','i64'=>'by_id'][$type] ?? null;
    }

    private function morphable(): string
    {
        $aliases = [];
        foreach ($this->morphs() as $alias=>$class) if (isset($this->models[$class])) $aliases[$class][] = (string)$alias;
            else $this->skip($class, 'morph', $alias, 'its model is not generated');
        ksort($aliases);
        $find = function (string $type) use ($aliases): string {
            $arms = '';
            foreach ($aliases as $class=>$names) {
                $m = $this->models[$class];
                $key = $m['fields'][$m['key']]['type'];
                $small = $type==='i64' && in_array($key, ['i32','i16'], true);
                $column = $this->morphColumn($m, $type);
                if ($column===null) continue;
                $query = $m['on']===null ? "crate::connections::beside({$m['name']}::query(), on)" : "{$m['name']}::query()";
                $arms .= '            '.implode(' | ', array_map(quote(...), $names))." => {\n".($small ? "                let Ok(id) = $key::try_from(id) else { return Ok(None) };\n" : '')."                let query = $query.filter({$m['name']}::".self::ident($m['fields'][$column]['field']).".eq(id));\n"
                    .($m['soft'] ? "                let query = if deleted { query } else { query.filter({$m['name']}::".self::ident($m['fields'][$m['soft']]['field']).".is_null()) };\n" : '')
                    ."                query.first().await?.map(|model| Self::{$m['name']}(Box::new(model)))\n            }\n";
            }
            return $arms;
        };
        $names = array_map(fn($class)=>$this->models[$class]['name'], array_keys($aliases));
        $rust = "use laravel::str::Uuid;\n\nuse crate::models::{".implode(', ', $names)."};\n\n/// Any model that a polymorphic relation may refer to.\n#[derive(Clone, Debug, serde::Serialize)]\npub enum Morphable {\n";
        foreach ($names as $name) $rust .= "    $name(Box<$name>),\n";
        $rust .= "}\n\nimpl Morphable {\n";
        $on = array_any(array_keys($aliases), fn($class)=>$this->models[$class]['on']===null) ? ', on: Option<&str>' : '';
        foreach (['by_uuid'=>'Uuid','by_id'=>'i64'] as $function=>$type) {
            $rust .= "    /// The model whose morph name is `kind`; `deleted` also finds one that is soft deleted.".($on ? ' `on` is the connection of the row that asks, for a model that names none.' : '')."\n    pub async fn $function(kind: &str, id: $type, deleted: bool$on) -> laravel::Result<Option<Self>> {\n        Ok(match kind {\n".$find($type)
                ."            _ => return Err(laravel::Error::msg(format!(\"`{kind}` names no model with a key of this type\"))),\n        })\n    }\n\n";
        }
        $rust = rtrim($rust)."\n}\n\n/// What a polymorphic key stores of a model.\n#[derive(Clone, Copy, Debug)]\npub struct Morphed {\n    pub kind: &'static str,\n    pub uuid: Uuid,\n    /// Its key, when it is a number.\n    pub id: Option<i64>,\n}\n";
        foreach ($aliases as $class=>$_) {
            $m = $this->models[$class];
            $column = isset($m['fields']['uuid']) ? 'uuid' : $m['key'];
            if ($m['fields'][$column]['type']!=='Uuid') continue;
            $uuid = 'model.'.self::ident($m['fields'][$column]['field']).($m['fields'][$column]['nullable'] ? '.expect("a uuid")' : '');
            $rust .= "\nimpl From<&{$m['name']}> for Morphed {\n    fn from(model: &{$m['name']}) -> Self {\n        Self { kind: ".quote((string)$m['model']->getMorphClass()).", uuid: $uuid, id: ".(in_array($m['fields'][$m['key']]['type'], ['i64','i32','i16'], true) ? 'Some(i64::from(model.'.self::ident($m['fields'][$m['key']]['field']).'))' : 'None')." }\n    }\n}\n";
        }
        return $rust;
    }

    private function model(array $m): string
    {
        $name = $m['name'];
        $options = ['table = '.quote($m['place'])];
        if ($m['on']!==null) $options[] = 'connection = '.quote($m['on']);
        $route = $m['model']->getRouteKeyName();
        if ($route!==$m['key'] && isset($m['fields'][$route]) && !$m['fields'][$route]['nullable']) $options[] = 'route_key = '.quote($m['fields'][$route]['field']);
        elseif ($route!==$m['key'] && $m['whole']===null) $this->skip($m['class'], 'difference', 'route key', "$route can be null, so laravel-rust routes by the key");
        try { $morph = $m['model']->getMorphClass(); } catch (Throwable) { $morph = $m['class']; }
        if ((string)$morph!==Str::snake($name)) $options[] = 'morph = '.quote((string)$morph);
        if (isset($m['hooks'])) $options[] = 'hooks';
        $body = "/// `{$m['class']}`".($m['on']!==null ? ", on the connection `{$m['on']}`: see `connections`" : ($m['tenant'] ? ', in the schema of a tenant: see `connections`' : ''))."\n#[model(".implode(', ', $options).")]\npub struct $name {\n";
        foreach ($m['fields'] as $column=>$field) {
            if ($column===$m['key'] && $column!=='id') $body .= "    #[key]\n";
            if ($field['field']!==$column) $body .= '    #[column('.quote($column).")]\n";
            if ($field['default'] && $column!==$m['key']) $body .= "    #[default]\n";
            if ($field['hidden']) $body .= "    #[serde(skip)]\n";
            $body .= '    pub '.self::ident($field['field']).': '.($field['nullable'] ? "Option<{$field['type']}>" : $field['type']).",\n";
        }
        foreach ($m['relations'] as $relation) if (isset($relation['attribute'])) $body .= "    #[{$relation['attribute']}]\n    pub ".self::ident($relation['field']).": {$relation['type']},\n";
        $body .= "}\n";
        $items = [...array_filter(array_column($m['relations'], 'method')),...$m['items']];
        if ($m['soft']) $items = ['    /// `SoftDeletes`: laravel-rust has none, so a query asks for the rows that are not deleted.'."\n    pub fn not_deleted() -> Condition {\n        $name::".self::ident($m['fields'][$m['soft']]['field']).".is_null()\n    }\n",...$items];
        if ($m['whole']) {
            $by = array_map(function (string $column) use ($m, $name): string { $field = $m['fields'][$column] ?? throw new NoRust("no column $column"); $own = self::ident($field['field']); return "$name::$own.eq(".(in_array($field['type'], ['Uuid','i64','i32','i16','bool'], true) || isset($field['enum']) ? '' : '&')."self.$own)"; }, $m['whole']);
            $items = ['    /// The query of this row alone, by the columns that tell it: laravel-rust has no key of several, and'."\n    /// `update`, `delete`, `fresh` and `refresh` go by one.\n    pub fn this_row(&self) -> Builder<Self> {\n        ".self::here().'.filter('.implode(' & ', $by).")\n    }\n",...$items];
        }
        if ($items) $body .= "\nimpl $name {\n".implode("\n", $items)."}\n";
        if (isset($m['hooks'])) $body .= "\n".$m['hooks'];
        if (($m['moments'] ?? '')!=='') $body .= "\n".$m['moments'];
        if (isset($m['factory'])) $body .= "\n".$m['factory'];
        // #[model] declares BulkExportRow beside BulkExport: the model of that name needs its path.
        foreach (['Row','Create','Update','MassUpdate'] as $suffix) {
            if (in_array($name.$suffix, array_column($this->models, 'name'), true)) $body = preg_replace('/(?<![\w:`\\\\])'.$name.$suffix.'\b/', 'crate::models::'.$name.$suffix, $body);
        }
        // Only the names the file uses, and the trait that moves dates.
        $plain = preg_replace('~"(?:\\\\.|[^"\\\\])*"|//[^\n]*~s', '', $body);
        if (preg_match('/\.(plus|minus)\(laravel::time/', $plain)) $plain .= ' Dates';
        $has = static fn($word)=>preg_match('/(?<!models::)\b'.preg_quote($word,'/').'\b/', $plain)===1;
        $use = static fn($path, $words)=>($found=array_values(array_filter($words, $has))) ? "use $path::{".implode(', ', $found)."};\n" : '';
        $models = array_column(array_diff_key($this->models, [$m['class']=>0]), 'name');
        return $use('laravel::auth', []).$use('laravel::crypt', ['Encrypted']).$use('laravel::db', ['Builder','Condition','Json']).$use('laravel::hash', ['PasswordHash']).
            $use('laravel::model', ['BelongsTo','BelongsToMany','Changes','Draft','Faker','HasMany','HasOne','Hooks','IntoCreate','create','factory','model']).$use('laravel::numeric', ['Decimal']).$use('laravel::str', ['Uuid']).
            $use('laravel::time', ['Dates','Timestamp']).$use('laravel::time::civil', ['Date','Time']).$use('std::net', ['IpAddr']).$use('serde_json', ['Value','json'])."\n".
            $use('crate::enums', array_values($this->enums)).$use('crate::models', [...$models,'Morphable','Morphed'])."\n".$body;
    }
}

use Illuminate\Support\Facades\DB;

// Laravel's own handler prints an exception and ends as if nothing had happened.
$failed = json_decode((string)getenv('LARAVEL_TEST_MODELS_FAILED'), true) ?: [];
try {
    do {
        $writer = new ModelWriter($root, $failed, $central);
        try {
            $writer->read();
            $writer->write($output);
            $again = false;
        } catch (Failed $e) {
            $why = $e->getPrevious();
            $failed[$e->class] = $why::class.': '.strtok($why->getMessage(), "\n")." at ".basename($why->getFile()).":{$why->getLine()}";
            fwrite(STDERR, "{$e->class}: {$failed[$e->class]}\n");
            $again = true;
        }
    } while ($again);
} catch (Throwable $e) {
    $ended = $e::class.': '.$e->getMessage()." at {$e->getFile()}:{$e->getLine()}";
    exit(1);
}
$ended = null;
exec('rustfmt --edition 2024 '.implode(' ', array_map(escapeshellarg(...), array_filter($writer->written, static fn($path)=>basename($path)!=='mod.rs'))).' 2>/dev/null');
$left = array_count_values(array_column($writer->report, 'kind'));
echo json_encode(['translated'=>json_decode(file_get_contents($output.'/report.json'), true)['translated'],'left'=>$left], JSON_PRETTY_PRINT), "\n";
if ($failed) exit(1);
