<?php
declare(strict_types=1);

// What `cargo laravel-test browser` needs to know of the application in PHP to run its tests' data in Rust:
//
//   php browser-app.php APP_ROOT MODELS_DIR OUTPUT_DIR
//
// MODELS_DIR has what models.php wrote. It writes
//   typed.rs   each model with its columns and the states of its factory, over laravel-rust's own types. The crate that
//              runs against PHP compiles it with the generated models, and the one against Rust with the application's.
//   app.rs     the casts, the timezone and the routes, for the evaluator.
//   facts.json what has no form in Rust, with its reason, for the translator.

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations as R;
use Illuminate\Support\Str;

[, $root, $models, $output] = $argv + [null, null, null, null];
if (!$output) {
    fwrite(STDERR, "usage: php browser-app.php APP_ROOT MODELS_DIR OUTPUT_DIR\n");
    exit(2);
}
chdir($root = realpath($root));
require $root.'/vendor/autoload.php';
$app = require $root.'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
if (!is_dir($output)) mkdir($output, 0o777, true);

function rust(string $text): string
{
    return '"'.addcslashes($text, "\"\\\n\r\t").'"';
}

$report = json_decode(file_get_contents("$models/report.json"), true, flags: JSON_THROW_ON_ERROR);
$left = [];
foreach ($report['left'] as $entry) $left[$entry['model']][$entry['kind']][] = [$entry['name'], $entry['why']];

// The models as models.php wrote them: the struct of each PHP class, its columns and its factory's states.
$written = [];
foreach (glob("$models/models/*.rs") as $file) {
    $code = file_get_contents($file);
    if (!preg_match('~^/// `(App\\\\[\w\\\\]+|[\w\\\\]+)`\n(?:#\[[^\n]*\n|//[^\n]*\n)*?pub struct (\w+) \{\n(.*?)^\}~ms', $code, $found)) {
        // rustfmt can break #[model(...)] into lines.
        if (!preg_match('~^/// `([\w\\\\]+)`\n#\[model\(.*?\)\]\n(?:#\[[^\n]*\n)*pub struct (\w+) \{\n(.*?)^\}~ms', $code, $found)) continue;
    }
    [, $class, $name, $body] = $found;
    $columns = $uses = [];
    preg_match_all('/^use ([\w:]+)::(?:\{([^}]*)\}|(\w+));/m', $code, $imports, PREG_SET_ORDER);
    foreach ($imports as $import) foreach (preg_split('/[\s,]+/', $import[3] ?? $import[2], -1, PREG_SPLIT_NO_EMPTY) as $one) $uses[$one] = preg_replace('/^crate::/', 'app::', $import[1])."::$one";
    $attributes = '';
    // One field, or one attribute, after another: an attribute can span lines.
    foreach (preg_split('~(?<=[,\]])\n(?=    (?:pub|#|//))~', $body) as $item) {
        $item = trim($item);
        if (str_starts_with($item, '#[')) $attributes .= $item;
        if (!preg_match('~(?:^|\n)\s*pub (?:r#)?(\w+): (.*?),?$~s', $item, $field)) continue;
        $relation = preg_match('~#\[(?:belongs_to|has_|morph)~', $attributes.$item) || preg_match('~^(?:BelongsTo|Has(?:One|Many)|Morph)~', $field[2]);
        if (!$relation) $columns[$field[1]] = preg_match('~#\[column\("([^"]+)"\)\]~', $attributes.$item, $renamed) ? $renamed[1] : $field[1];
        $attributes = '';
    }
    $states = [];
    $factory = preg_match("~^impl {$name}Factory \\{\n(.*?)^\\}~ms", $code, $found) ? $found[1] : null;
    if ($factory !== null) {
        preg_match_all('~^    pub (async )?fn (\w+)\(\s*self,?\s*(.*?),?\s*\) -> ([^{]+) \{~ms', $factory, $functions, PREG_SET_ORDER);
        foreach ($functions as [, $async, $function, $parameters, $returns]) {
            $types = [];
            foreach (preg_split('~,\s*(?![^<>()]*[>)])~', trim($parameters), -1, PREG_SPLIT_NO_EMPTY) as $parameter) $types[] = trim(explode(':', $parameter, 2)[1] ?? '');
            $states[$function] = ['async' => $async !== '', 'result' => str_contains($returns, 'Result'), 'types' => $types];
        }
    }
    $written[$class] = ['name' => $name, 'columns' => $columns, 'factory' => $factory !== null, 'states' => $states, 'uses' => $uses];
}

// Every model of the application, translated or not.
$classes = array_keys($written + $left);
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root.'/app', FilesystemIterator::SKIP_DOTS)) as $file) {
    if ($file->getExtension() !== 'php') continue;
    // A file of functions, which composer has loaded.
    if (in_array($file->getRealPath(), get_included_files(), true)) continue;
    $class = 'App\\'.str_replace('/', '\\', substr((string) $file, strlen($root.'/app/'), -4));
    try {
        if (class_exists($class)) $classes[] = $class;
    } catch (Throwable) {
        continue;
    }
}
$parser = (new PhpParser\ParserFactory)->createForHostVersion();
$remote = getenv('LARAVEL_TEST_MODELS_EVENTS') === 'php';
$defaults = $facts = $setters = $parents = $casts = $related = $one = $constrained = [];
$typed = '';
foreach (array_unique($classes) as $class) {
    if (!is_subclass_of($class, Model::class) || ($type = new ReflectionClass($class))->isAbstract()) continue;
    $model = new $class;
    $short = class_basename($class);
    $of = $left[$class] ?? [];
    $first = static fn (string $kind, string $what) => isset($of[$kind]) ? "$what of $short has no Rust form: {$of[$kind][0][0]}, {$of[$kind][0][1]}" : null;
    $gap = $updates = null;
    if (!isset($written[$class])) $gap = $first('model', 'the model') ?? "$short has no model in Rust";
    $gap ??= $first('column', 'a column') ?? $first('default', 'a default');
    // With the events in PHP, what a test gives to a column goes through the model of PHP too.
    if (!$remote) $gap ??= $first('setter', 'a setter');
    foreach ($remote ? $of['stored'] ?? [] : [] as [$name]) $setters[] = '    ('.rust($class).', '.rust($name).'),';
    foreach ($remote ? $of['setter'] ?? [] : [] as [$name, $why]) {
        $setters[] = '    ('.rust($class).', '.rust($name).'),';
        $file = method_exists($class, 'factory') ? (static function () use ($class) { try { return (new ReflectionClass($class::factory()))->getFileName(); } catch (Throwable) { return false; } })() : false;
        // The values of the factory itself do not.
        if ($file && preg_match('/\b(?:'.preg_quote($name, '/').'|'.preg_quote(strtoupper($name), '/').')\b/', (string) file_get_contents($file))) $gap ??= "the factory of $short gives $name, whose mutator has no Rust form: $why";
    }
    foreach ($of['events'] ?? [] as [$event, $why]) {
        $said = "$short runs PHP on its event $event ($why)";
        if (in_array($event, ['creating', 'created', 'saving', 'saved'], true)) $gap ??= $said;
        if (!in_array($event, ['creating', 'created'], true)) $updates ??= $said;
    }
    foreach ($of['difference'] ?? [] as [$name, $why]) if (in_array($name, ['creating', 'saving', 'updating'], true)) $gap ??= "$short: $why";
    foreach ($remote ? [] : $of['cast'] ?? [] as [$name, $why]) if (str_starts_with($why, 'the class')) $gap ??= "$short->$name has a cast of PHP ($why)";
    $states = $accessors = $relations = [];
    $afterCreating = false;
    $factory = null;
    try {
        $factory = method_exists($class, 'factory') ? $class::factory() : null;
    } catch (Throwable) {
    }
    if ($factory) {
        $source = new ReflectionClass($factory);
        $code = (string) file_get_contents((string) $source->getFileName());
        $afterCreating = str_contains($code, 'afterCreating(');
        $missing = $first('factory', 'the factory');
        foreach ($of['state'] ?? [] as [$name, $why]) if ($name === 'configure') $missing ??= "the factory of $short does more after each row: $why";
        if (isset($written[$class]) && !$written[$class]['factory']) $missing ??= "the factory of $short has no Rust form";
        foreach ($source->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
            if ($method->isStatic() || $method->getDeclaringClass()->getName() !== $source->getName() || in_array($method->name, ['definition', 'configure', 'modelName'], true)) continue;
            $why = array_column($of['state'] ?? [], 1, 0)[$method->name] ?? null;
            $known = isset($written[$class]['states'][Str::snake($method->name)]);
            foreach ($method->getParameters() as $at => $parameter) {
                $given = $parameter->isDefaultValueAvailable() ? $parameter->getDefaultValue() : null;
                if ($given instanceof BackedEnum) $given = $given->value;
                if ($parameter->isDefaultValueAvailable() && (is_scalar($given) || $given === null)) $defaults["$class::{$method->name}"][$at] = json_encode($given, JSON_PRESERVE_ZERO_FRACTION | JSON_UNESCAPED_UNICODE);
            }
            $states[$method->name] = $known ? null : "the state $short::factory()->{$method->name}() has no Rust form".($why ? ": $why" : '');
        }
        if ($missing) $gap ??= $missing;
        // The rows that its definition makes with it.
        $tree = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\NameResolver))->traverse($parser->parse($code));
        foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree, PhpParser\Node\Expr\StaticCall::class) as $call) {
            if ($call->name instanceof PhpParser\Node\Identifier && (string) $call->name === 'factory' && $call->class instanceof PhpParser\Node\Name) $parents[$class][] = (string) $call->class;
        }
    }
    foreach ($type->getMethods(ReflectionMethod::IS_PUBLIC | ReflectionMethod::IS_PROTECTED) as $method) {
        $returns = $method->getReturnType();
        $returns = $returns instanceof ReflectionNamedType ? $returns->getName() : '';
        // The methods of the framework's traits are the class's own for reflection.
        if (!str_starts_with((string) $method->getFileName(), $root.'/') || str_starts_with((string) $method->getFileName(), $root.'/vendor/')) continue;
        if (preg_match('/^get(\w+)Attribute$/', $method->name, $name)) $accessors[] = Str::snake($name[1]);
        elseif ($returns === Illuminate\Database\Eloquent\Casts\Attribute::class) $accessors[] = Str::snake($method->name);
        elseif (is_a($returns, R\Relation::class, true) && !$method->getNumberOfRequiredParameters()) {
            try {
                $relation = R\Relation::noConstraints(static fn () => $model->{$method->name}());
            } catch (Throwable) {
                continue;
            }
            $relations[$method->name] = $relation->getRelated()::class;
            $related[] = '    ('.rust($class).', '.rust($method->name).', '.rust($relation->getRelated()::class).'),';
            if ($relation instanceof R\BelongsTo || $relation instanceof R\HasOne) $one[] = '    ('.rust($class).', '.rust($method->name).'),';
            // `hasMany(...)->where(...)->latest()`: the evaluator knows its keys, and not the rest.
            $query = $relation->getQuery()->getQuery();
            if ($query->wheres || $query->orders || $query->limit || $relation instanceof R\BelongsToMany && $relation->getPivotColumns()) $constrained[] = '    ('.rust($class).', '.rust($method->name).'),';
        }
    }
    $columns = array_values($written[$class]['columns'] ?? []);
    // An accessor over a column is what reading the column gives.
    if (!$remote) foreach (array_intersect($accessors, $columns) as $name) $gap ??= "$short->$name is changed by an accessor of PHP";
    $facts[$class] = ['gap' => $gap, 'updates' => $updates, 'states' => $states, 'afterCreating' => $afterCreating, 'relations' => $relations,
        'accessors' => array_values(array_diff($accessors, $columns)), 'columns' => $columns];
    foreach ($model->getCasts() as $column => $cast) {
        if (!is_string($cast)) continue;
        $casts[] = '    ('.rust($class).', '.rust((string) $column).', '.rust(enum_exists($cast) ? "enum:$cast" : $cast).'),';
    }
}
// A factory that makes rows of a model with a gap has it too.
do {
    $changed = false;
    foreach ($parents as $class => $made) foreach ($made as $parent) {
        if (($facts[$class]['gap'] ?? null) !== null || ($why = $facts[$parent]['gap'] ?? null) === null) continue;
        $facts[$class]['gap'] = $why;
        $changed = true;
    }
} while ($changed);

$names = array_column($written, 'name');
// A type with the paths of its names: typed.rs is not in the crate of the models.
$path = static fn (array $model, string $type): string => preg_replace_callback('/(?<![\w:])[A-Z]\w*/', static fn (array $name) => $model['uses'][$name[0]] ?? $name[0], $type);
$polymorphic = is_file("$models/models/morphable.rs") ? preg_match_all('/^impl From<&(\w+)> for Morphed/m', (string) file_get_contents("$models/models/morphable.rs"), $morphs) : 0;
// What a state takes as its argument $i, from what the test gives.
$take = static function (array $model, int $i, string $type) use ($names, $path): string {
    $type = preg_match('/^impl Into<(.+)>$/', $type, $into) ? $into[1] : $type;
    $known = static fn (string $name) => in_array($name, $names, true) ? "crate::models::$name" : null;
    return match (true) {
        // A model that the test gives, read by its key.
        preg_match('/^&(\w+)$/', $type, $of) && ($name = $known($of[1])) => "&parent::<$name>(&arguments, $i)?",
        preg_match('/^Option<&(\w+)>$/', $type, $of) && ($name = $known($of[1])) => "optional(&arguments, $i, parent::<$name>)?.as_ref()",
        preg_match('/^Vec<(\w+)>$/', $type, $of) && ($name = $known($of[1])) => "parents::<$name>(&arguments, $i)?",
        $type === 'Morphed' => "morphed(&arguments, $i)?",
        $type === 'Option<Morphed>' => "optional(&arguments, $i, morphed)?",
        default => 'argument::<'.$path($model, $type).">(&arguments, $i)?",
    };
};
foreach ($written as $class => $model) {
    if (!isset($facts[$class])) continue;
    $name = $model['name'];
    $typed .= "typed_model! {\n    ".rust($class)." => $name in ".Str::snake($name)."_model; //@ the model $name\n    gap: ".($facts[$class]['gap'] === null ? 'None' : 'Some('.rust($facts[$class]['gap']).')').";\n    updates: ".($facts[$class]['updates'] === null ? 'None' : 'Some('.rust($facts[$class]['updates']).')').";\n    columns: [\n";
    foreach (array_keys($model['columns']) as $field) $typed .= '        '.(preg_match('/^(?:as|async|await|break|const|continue|dyn|else|enum|extern|false|final|fn|for|gen|if|impl|in|let|loop|macro|match|mod|move|mut|override|priv|pub|ref|return|static|struct|trait|true|try|type|typeof|unsafe|unsized|use|virtual|where|while|yield|abstract|become|box|do)$/', $field) ? "r#$field" : $field).", //@ the column $field of $name\n";
    $typed .= "    ];\n    states: [\n";
    if ($model['factory']) foreach ($facts[$class]['states'] as $state => $why) {
        if ($why !== null) continue;
        $function = Str::snake($state);
        ['async' => $async, 'result' => $result, 'types' => $types] = $model['states'][$function];
        $arguments = implode(', ', array_map(static fn (int $i, string $type) => $take($model, $i, $type), array_keys($types), $types));
        // The arguments that the test leaves out.
        $own = $defaults["$class::$state"] ?? [];
        $filled = $own ? 'let arguments = defaults(arguments, &['.implode(', ', array_map(static fn (int $i) => isset($own[$i]) ? 'Some('.rust($own[$i]).')' : 'None', range(0, max(array_keys($own))))).'])?; ' : '';
        $typed .= '        '.rust($state)." => |factory, arguments| { {$filled}factory.$function($arguments)".($async ? '.await' : '').($result ? '.map_err(database_error)?' : '')." }, //@ the state $state of {$name}Factory\n";
    }
    $typed .= "    ];\n    withs: [\n";
    // The columns that others are computed from: with_tenant_id(), which PHP's factory lacks.
    if ($model['factory']) foreach ($model['columns'] as $field => $column) {
        $function = 'with_'.preg_replace('/^r#/', '', (string) $field);
        if (!isset($model['states'][$function]) || in_array($function, array_map(Str::snake(...), array_keys($facts[$class]['states'])), true) || count($model['states'][$function]['types']) !== 1) continue;
        $type = preg_match('/^impl Into<(.+)>$/', $model['states'][$function]['types'][0], $into) ? $into[1] : $model['states'][$function]['types'][0];
        $type = $path($model, $type);
        $typed .= '        '.rust($column)." => |factory, row| { let value: $type = row(".rust($column).")?; factory.$function(value) }, //@ the column $field of {$name}Factory\n";
    }
    $typed .= "    ];\n    factory: ".($model['factory'] ? 'yes' : 'no').";\n    signs_in: ".(is_subclass_of($class, Illuminate\Contracts\Auth\Authenticatable::class) ? 'yes' : 'no').";\n}\n";
}
$list = implode(",\n", array_map(static fn ($class) => '    &'.Str::snake($written[$class]['name']).'_model::MODEL', array_values(array_filter(array_keys($written), static fn ($class) => isset($facts[$class])))));
// The models that a polymorphic key can hold.
$arms = implode('', array_map(static fn (string $class) => '        '.rust($class)." => Ok((&parent::<crate::models::{$written[$class]['name']}>(arguments, index)?).into()),\n", array_filter(array_keys($written), static fn ($class) => in_array($written[$class]['name'], $morphs[1] ?? [], true))));
$morphed = $polymorphic ? "\n/// A model of any class that a state takes for a polymorphic key.\n#[cfg(php_application)]\npub fn morphed(arguments: &[Value], index: usize) -> Result<crate::models::Morphed> {\n    let given = arguments.get(index).and_then(super::model).ok_or(\"needs PHP (a state takes something that is no model)\")?;\n    match given.class.as_str() {\n{$arms}        other => Err(format!(\"needs PHP ({} has no key for a polymorphic relation in Rust)\", short(other)).into()),\n    }\n}\n" : '';
file_put_contents("$output/typed.rs", "// Written by `cargo laravel-test browser`: the columns and the factory states of each model.\n$typed\npub static MODELS: &[&TypedModel] = &[\n$list\n];\n$morphed");

// What the class of the browser tests does around each one.
$setup = null;
foreach (['tests/Pest.php', 'tests/TestCase.php', ...array_map(static fn ($file) => substr($file, strlen($root) + 1), glob("$root/tests/*Case.php"))] as $path) {
    if (!is_file("$root/$path")) continue;
    $tree = $parser->parse(file_get_contents("$root/$path"));
    foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree, PhpParser\Node\Stmt\ClassMethod::class) as $method) {
        if (in_array((string) $method->name, ['setUp', 'tearDown', 'afterRefreshingDatabase', 'beforeRefreshingDatabase', 'setUpTraits'], true) && $method->stmts) $setup ??= "$path has {$method->name}()";
    }
    foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree, PhpParser\Node\PropertyItem::class) as $property) {
        if (in_array((string) $property->name, ['seed', 'seeder'], true)) $setup ??= "$path seeds the database";
    }
    if (basename($path) !== 'Pest.php') continue;
    foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree, PhpParser\Node\Expr::class) as $x) {
        if (($x instanceof PhpParser\Node\Expr\MethodCall || $x instanceof PhpParser\Node\Expr\FuncCall) && in_array((string) ($x->name instanceof PhpParser\Node\Expr ? '' : $x->name), ['beforeEach', 'afterEach'], true)) $setup ??= "$path has {$x->name}()";
    }
}

// The others leave their events to PHP: models.php asks the same.
$silent = [];
foreach (array_keys($facts) as $class) {
    $model = new $class;
    if (!$model->usesUniqueIds() && !array_intersect(array_keys((fn () => $this->dispatchesEvents)->call($model)), ['saving', 'creating', 'created', 'saved']) && !array_filter(['saving', 'creating', 'created', 'saved'], static fn ($event) => app('events')->hasListeners("eloquent.$event: $class"))) $silent[] = '    '.rust($class).',';
}

$routes = [];
foreach (Illuminate\Support\Facades\Route::getRoutes() as $route) {
    if (!$route->getName()) continue;
    $fields = array_map(static fn ($name, $field) => '('.rust($name).', '.rust($field).')', array_keys($route->bindingFields()), $route->bindingFields());
    $routes[] = '    ('.rust($route->getName()).', '.rust(($route->getDomain() ? '//'.$route->getDomain() : '').'/'.ltrim($route->uri(), '/')).', &['.implode(', ', $fields).']),';
}
sort($routes);
file_put_contents("$output/app.rs", "// Written by `cargo laravel-test browser`: the configuration of the application in PHP that its tests' data reads.\n".
    'pub static TIMEZONE: &str = '.rust(config('app.timezone')).";\n\n/// The casts of each model: class, column, cast.\npub static CASTS: &[(&str, &str, &str)] = &[\n".implode("\n", $casts)."\n];\n\n".
    "/// The columns whose mutators have no Rust form.\npub static SETTERS: &[(&str, &str)] = &[\n".implode("\n", $setters)."\n];\n\n".
    "/// The models whose saves nothing of the application hears.\npub static SILENT: &[&str] = &[\n".implode("\n", $silent)."\n];\n\n".
    "/// The named routes: name, URI and the columns that bind its parameters.\npub static ROUTES: &[(&str, &str, &[(&str, &str)])] = &[\n".implode("\n", $routes)."\n];\n\n".
    "/// The relations: class, name, the class that they give.\npub static RELATED: &[(&str, &str, &str)] = &[\n".implode("\n", $related)."\n];\n\n".
    "/// Those that give one model.\npub static ONE: &[(&str, &str)] = &[\n".implode("\n", $one)."\n];\n\n".
    "/// Those with more than their keys: conditions, an order or columns of the pivot.\npub static CONSTRAINED: &[(&str, &str)] = &[\n".implode("\n", $constrained)."\n];\n\n".
    "/// The states of the factories: class, method.\npub static STATES: &[(&str, &str)] = &[\n".implode('', array_map(static fn ($class, $fact) => implode('', array_map(static fn ($name) => '    ('.rust($class).', '.rust($name)."),\n", array_keys($fact['states']))), array_keys($facts), $facts))."];\n\n".
    "/// What Laravel guesses a relation to each model is called: class, of many, of one.\npub static NAMES: &[(&str, &str, &str)] = &[\n".implode('', array_map(static fn ($class) => '    ('.rust($class).', '.rust(Str::camel(Str::plural(class_basename($class)))).', '.rust(Str::camel(class_basename($class)))."),\n", array_keys($facts)))."];\n\n".
    "/// Accessors, which read what no column has: class, name.\npub static ACCESSORS: &[(&str, &str)] = &[\n".implode('', array_map(static fn ($class, $fact) => implode('', array_map(static fn ($name) => '    ('.rust($class).', '.rust($name)."),\n", $fact['accessors'])), array_keys($facts), $facts))."];\n");
file_put_contents("$output/facts.json", json_encode(['models' => $facts, 'test_case' => $setup], JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES)."\n");
