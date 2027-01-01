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
$limit = (string) ini_get('memory_limit');
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
// An application may start without one, and then a fault of ours takes the memory of the machine and not a message.
ini_set('memory_limit', $limit);
// The application's own handler may say what failed and end as if nothing had.
set_exception_handler(static function (Throwable $error): never { fwrite(STDERR, $error."\n"); exit(1); });
// What starts a tenant, whose tables its models have.
require dirname(__DIR__).'/tenant-tables.php';
require dirname(__DIR__).'/relation-type.php';
require __DIR__.'/reaches.php';
require __DIR__.'/steady.php';
if ($boot = (string) getenv('LARAVEL_TEST_BOOT')) {
    TenantTables::before();
    (static function () use ($boot, $app): void { require $boot; })();
}
if (!is_dir($output)) mkdir($output, 0o777, true);

function rust(string|int $text): string
{
    $text = addcslashes((string) $text, "\"\\\n\r\t");
    // Rust compiles no text with the marks that change the direction of a line.
    return '"'.(preg_replace_callback('/[\x{202A}-\x{202E}\x{2066}-\x{2069}]/u', static fn (array $mark) => sprintf('\u{%x}', mb_ord($mark[0], 'UTF-8')), $text) ?? $text).'"';
}

$report = json_decode(file_get_contents("$models/report.json"), true, flags: JSON_THROW_ON_ERROR);
$left = [];
foreach ($report['left'] as $entry) $left[$entry['model']][$entry['kind']][] = [$entry['name'], $entry['why']];

// The models as models.php wrote them: the struct of each PHP class, its columns and its factory's states.
$written = [];
foreach (glob("$models/models/*.rs") as $file) {
    $code = file_get_contents($file);
    // What it says of its connection may follow the class, and rustfmt can break #[model(...)] into lines.
    if (!preg_match('~^/// `([\w\\\\]+)`[^\n]*\n(?:(?!pub struct )[^\n]*\n)*?pub struct (\w+) \{\n(.*?)^\}~ms', $code, $found)) continue;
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
// The models of packages that the tests import, and what the bell of a user has.
$classes[] = Illuminate\Notifications\DatabaseNotification::class;
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root.'/tests', FilesystemIterator::SKIP_DOTS)) as $file) {
    if ($file->getExtension() !== 'php') continue;
    preg_match_all('/^use\s+([\w\\\\]+)(?:\s+as\s+\w+)?;/m', (string) file_get_contents((string) $file), $imports);
    foreach ($imports[1] as $class) {
        try {
            if (!str_starts_with($class, 'Tests\\') && class_exists($class) && is_subclass_of($class, Model::class)) $classes[] = $class;
        } catch (Throwable) {
        }
    }
}
function codeOf(ReflectionMethod $method): string
{
    return implode('', array_slice((array) file((string) $method->getFileName()), $method->getStartLine() - 1, $method->getEndLine() - $method->getStartLine() + 1));
}

/** Whether the conditions of a relation are of the model, the clock, the user or the configuration: others in each test. */
function changes(ReflectionMethod $method): bool
{
    $code = codeOf($method);
    // steady() varies neither the configuration nor the session, which another method of the class may read.
    preg_match_all('/\$this\s*->\s*(\w+)\s*\(/', $code, $called);
    foreach (array_unique($called[1]) as $name) {
        $other = method_exists($method->class, $name) ? new ReflectionMethod($method->class, $name) : null;
        if ($other?->isUserDefined() && preg_match('/\b(?:config|session)\(|\b(?:Config|Session)::/i', codeOf($other))) return true;
    }
    // The users of a role of laravel-permission are of its guard, which says nothing when all the guards have one model.
    if (str_contains($code, 'getModelForGuard(') && function_exists('getModelForGuard') && count(array_unique(array_filter(array_map(getModelForGuard(...), array_keys((array) config('auth.guards')))))) === 1)
        $code = str_replace("\$this->attributes['guard_name'] ?? config('auth.defaults.guard')", '', $code);
    return (bool) preg_match('/\$this->\w+\b(?!\s*\()|\b(?:now|today|date|time|strtotime|auth|request|session)\(|\b(?:Carbon|DateTime)|\b(?:Auth|Date|Request|Session)::|where\w*\([^;]*?\b(?:app|config|resolve)\(|\bwhere\w*\([^;]*?\bConfig::/i', $code);
}

/**
 * A relation that is more than its keys, as the SQL of the keys that it gives: with its pivot, its conditions and its
 * limit. Null for one whose PHP reads the model or the clock, which are others when the test runs.
 *
 * @return array{string, string, string, string, string}|null the column of the model, the SQL, its values, the orders and the limit, in Rust
 */
function nestedRelation(string $class, ReflectionMethod $method): ?array
{
    // The users of a role or of a permission are of the model of its guard, which is one when all the guards have it.
    $guards = str_contains((string) $method->getFileName(), '/spatie/laravel-permission/') ? array_unique(array_map(getModelForGuard(...), array_keys(config('auth.guards')))) : [];
    return count(array_filter($guards)) !== 1 && changes($method) ? null : steadyKeys($class, $method->name);
}

/** What no relation with a form in Rust may read, and the languages that it is asked in. */
const RELATION_REFUSES = ['auth', 'auth.driver'];
const RELATION_LOCALES = ['en', 'zz'];

/**
 * The same of any relation, also one that a provider gives the model with `resolveRelationUsing()`. Its code may be
 * anywhere, so it is asked at two times. The clock is `now`.
 *
 * @return array{string, string, string, string, string}|null
 */
function steadyKeys(string $class, string $name): ?array
{
    return steady(static fn (string $now): ?array => relationKeys($class, $name, $now), RELATION_REFUSES, RELATION_LOCALES)[0] ?? null;
}

/** Whether a relation has the same conditions and orders at two times. */
function isSteady(string $class, string $name): bool
{
    try {
        return steady(static function () use ($class, $name): array {
            $model = new $class;
            // One that is stored throws for a column that it doesn't have.
            $model->exists = true;
            $query = R\Relation::noConstraints(static fn () => $model->{$name}())->getQuery()->getQuery();
            return [$query->toSql(), $query->getBindings()];
        }, RELATION_REFUSES, RELATION_LOCALES) !== null;
    } catch (Throwable) {
        return false;
    }
}

/**
 * What `->withDefault()` gives the model of a relation that finds none: the column that gets the key of its owner and that
 * of the owner, and its attributes as JSON, or '' when only PHP can make it.
 *
 * @return array{string, string, string}|null
 */
function fallback(R\Relation $relation): ?array
{
    if (!method_exists($relation, 'withDefault')) return null;
    $given = (fn () => $this->withDefault)->call($relation);
    if (!$given) return null;
    $given = $given === true ? [] : $given;
    $keys = $relation instanceof R\HasOneOrMany ? [$relation->getForeignKeyName(), $relation->getLocalKeyName()] : ['', ''];
    if ($relation instanceof R\MorphTo || !is_array($given) || is_callable($given) || array_filter($given, static fn (mixed $value) => !is_scalar($value) && $value !== null)) return [...$keys, ''];
    return [...$keys, (string) json_encode((object) $given, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION)];
}

/** The global scopes of its model that a relation leaves out. */
function removedScopes(R\Relation $relation): array
{
    return array_values(array_intersect($relation->getQuery()->removedScopes(), array_keys($relation->getRelated()->getGlobalScopes())));
}

/** @return array{string, string, string, string, string}|null */
function relationKeys(string $class, string $name, string $now): ?array
{
    $parent = 918273645;
    try {
        $relation = R\Relation::noConstraints(static fn () => (new $class)->{$name}());
        $key = match (true) {
            $relation instanceof R\BelongsToMany => $relation->getParentKeyName(),
            $relation instanceof R\HasOneOrMany, $relation instanceof R\HasManyThrough, $relation instanceof R\HasOneThrough => $relation->getLocalKeyName(),
            default => null,
        };
        if ($key === null) return null;
        $model = (new $class)->setRawAttributes([$key => $parent]);
        // `->limit(1)` of a model that isn't saved is a limit for each parent, for eager loads.
        $model->exists = true;
        $relation = $model->{$name}();
        $related = $relation->getRelated();
        $query = clone $relation->getQuery()->getQuery();
        // The rows in between that are deleted, which a scope of the relation leaves out.
        if (($relation instanceof R\HasManyThrough || $relation instanceof R\HasOneThrough) && $relation->throughParentSoftDeletes() && !in_array('SoftDeletableHasManyThrough', $relation->getQuery()->removedScopes(), true))
            $query->whereNull($relation->getParent()->getQualifiedDeletedAtColumn());
        // What who asks for these keys can't say again. Before toSql(), which adds the join of the one of many.
        $own = $relation instanceof R\BelongsToMany || $relation instanceof R\HasManyThrough || $relation instanceof R\HasOneThrough ? 1 : 0;
        if ($query->offset || $query->groupLimit || $query->groups || $query->havings || $query->unions || count($query->joins ?? []) > $own) return null;
        $orders = [];
        foreach ($query->orders ?? [] as $order) {
            $name = is_string($order['column'] ?? null) && preg_match('/^(?:'.preg_quote($related->getTable(), '/').'\.)?(\w+)$/D', $order['column'], $found) ? $found[1] : null;
            // Who asks for these keys orders the rows again, which it can't by something else.
            if ($name === null) return null;
            // `order by "name"` of a pivot's column, not of the model's.
            if ($relation instanceof R\BelongsToMany && !str_contains($order['column'], '.') && in_array($name, $relation->getPivotColumns(), true)) return null;
            $orders[] = '('.rust($name).', '.rust(strtolower($order['direction'])).')';
        }
        // So is the limit, which counting leaves out.
        $limit = $query->limit;
        $query->limit = null;
        $query->reorder();
        $query->grammar = new Illuminate\Database\Query\Grammars\PostgresGrammar($query->getConnection());
        $query->columns = [$related->getQualifiedKeyName()];
        $sql = TenantTables::sql($query->toSql());
        $values = [];
        foreach ($query->getBindings() as $value) {
            if ($value instanceof BackedEnum) $value = $value->value;
            if ($value instanceof DateTimeInterface) $value = $value->format('Y-m-d H:i:s');
            if (!is_scalar($value) && $value !== null) return null;
            $values[] = $value === $now ? 'now' : ($value === $parent || $value === (string) $parent ? 'parent' : json_encode($value, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR));
        }
    } catch (Throwable) {
        return null;
    }
    return in_array('parent', $values, true) ? [rust($key), rust($sql), '&['.implode(', ', array_map(rust(...), $values)).']', '&['.implode(', ', $orders).']', $limit === null ? 'None' : "Some($limit)"] : null;
}

$parser = (new PhpParser\ParserFactory)->createForHostVersion();
$remote = getenv('LARAVEL_TEST_MODELS_EVENTS') === 'php';
$castKinds = $castDates = $jsonKeys = $defaults = $facts = $setters = $mutators = $parents = $casts = $related = $one = $fallbacks = $constrained = $shaped = $nested = $pivots = $joined = $pivotKeys = $unscoped = $serialized = $polymorph = $morphClasses = $morphTos = $morphOwners = [];
$typed = '';
$hard = $unheard = [];
foreach (array_unique($classes) as $class) {
    if (!is_subclass_of($class, Model::class) || ($type = new ReflectionClass($class))->isAbstract()) continue;
    $model = new $class;
    $short = class_basename($class);
    try {
        $morphClasses[] = '    ('.rust($class).', '.rust($model->getMorphClass()).'),';
    } catch (Illuminate\Database\ClassMorphViolationException) {
        // The application asks for a morph map, which this model isn't in.
    }
    $names = static fn (array $names): string => '&['.implode(', ', array_map(static fn (mixed $name) => rust((string) $name), array_values($names))).']';
    // A class that writes its arrays in its own way answers in PHP.
    if (!array_filter(['toArray', 'attributesToArray', 'relationsToArray', 'serializeDate'], static fn (string $method) => !str_starts_with((new ReflectionMethod($class, $method))->getDeclaringClass()->getName(), 'Illuminate\\')))
        $serialized[] = '    ('.rust($class).', '.$names($model->getHidden()).', '.$names($model->getVisible()).', '.$names($model->getAppends()).'),';
    $of = $left[$class] ?? [];
    $first = static fn (string $kind, string $what) => isset($of[$kind]) ? "$what of $short has no Rust form: {$of[$kind][0][0]}, {$of[$kind][0][1]}" : null;
    $gap = $updates = null;
    if (!isset($written[$class])) $gap = $first('model', 'the model') ?? "$short has no model in Rust";
    $gap ??= $first('column', 'a column') ?? $first('default', 'a default');
    // With the events in PHP, what a test gives to a column goes through the model of PHP too.
    // A mutator without a Rust form is said when a test gives its column.
    foreach ($remote ? [] : $of['setter'] ?? [] as [$name, $why]) $mutators[] = '    ('.rust($class).', '.rust($name).', '.rust($why).'),';
    foreach ($remote ? $of['stored'] ?? [] : [] as [$name]) $setters[] = '    ('.rust($class).', '.rust($name).'),';
    foreach ($remote ? $of['setter'] ?? [] : [] as [$name, $why]) {
        $setters[] = '    ('.rust($class).', '.rust($name).'),';
        $file = method_exists($class, 'factory') ? (static function () use ($class) { try { return (new ReflectionClass($class::factory()))->getFileName(); } catch (Throwable) { return false; } })() : false;
        // The values of the factory itself do not.
        if ($file && preg_match('/\b(?:'.preg_quote($name, '/').'|'.preg_quote(strtoupper($name), '/').')\b/', (string) file_get_contents($file))) $gap ??= "the factory of $short gives $name, whose mutator has no Rust form: $why";
    }
    // What is left of the model, without the events that a helper of the project can answer.
    $hard[$class] = $gap;
    $unheard[$class] = [];
    foreach ($of['events'] ?? [] as [$event, $why]) {
        $said = "$short runs PHP on its event $event ($why)";
        $unheard[$class][$event] ??= $said;
        if (in_array($event, ['creating', 'created', 'saving', 'saved'], true)) $gap ??= $said;
        if (!in_array($event, ['creating', 'created'], true)) $updates ??= $said;
    }
    // A cast of PHP is a helper of the project, `Money::set`, for the columns that a test gives.
    foreach ($of['difference'] ?? [] as [$name, $why]) if (in_array($name, ['creating', 'saving', 'updating'], true)) {
        $gap ??= "$short: $why";
        $hard[$class] ??= "$short: $why";
    }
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
        if ($missing) {
            $gap ??= $missing;
            $hard[$class] ??= $missing;
        }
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
        if ($returns === '') $returns = relationType($method);
        $own = str_starts_with((string) $method->getFileName(), $root.'/') && !str_starts_with((string) $method->getFileName(), $root.'/vendor/');
        if (!$own && !is_a($returns, R\Relation::class, true) && $method->name !== 'notifications') continue;
        if (preg_match('/^get(\w+)Attribute$/', $method->name, $name)) $accessors[] = Str::snake($name[1]);
        elseif ($returns === Illuminate\Database\Eloquent\Casts\Attribute::class) $accessors[] = Str::snake($method->name);
        elseif ((is_a($returns, R\Relation::class, true) || $method->name === 'notifications') && !$method->getNumberOfRequiredParameters()) {
            try {
                $relation = R\Relation::noConstraints(static fn () => $model->{$method->name}());
                if (!$relation instanceof R\Relation) continue;
            } catch (Throwable) {
                continue;
            }
            $relations[$method->name] = $relation->getRelated()::class;
            if ($relation instanceof R\MorphTo) $morphTos[] = [$class, $method->name, $relation->getMorphType(), $relation->getForeignKeyName()];
            $related[] = '    ('.rust($class).', '.rust($method->name).', '.rust($relation->getRelated()::class).'),';
            // `belongsToJson('filters->users[]')` of staudenmeir/eloquent-json-relations: a list, by the keys in a column of JSON.
            // One whose keys are in objects, `users[]->id`, gives a pivot with the rest of each object.
            $json = is_a($relation, 'Staudenmeir\\EloquentJsonRelations\\Relations\\BelongsToJson');
            if ($json && is_string($relation->getForeignKeyName()) && !str_contains($relation->getForeignKeyName(), '[]->') && !$relation->getQuery()->getQuery()->wheres && !$relation->getQuery()->getQuery()->orders)
                $jsonKeys[] = '    ('.rust($class).', '.rust($method->name).', '.rust($relation->getForeignKeyName()).', '.rust($relation->getOwnerKeyName()).'),';
            if ($relation instanceof R\BelongsTo && !$json || $relation instanceof R\HasOne || $relation instanceof R\MorphOne || $relation instanceof R\HasOneThrough) $one[] = '    ('.rust($class).', '.rust($method->name).'),';
            if (($made = fallback($relation)) !== null) $fallbacks[] = '    ('.rust($class).', '.rust($method->name).', '.implode(', ', array_map(rust(...), $made)).'),';
            // `hasMany(...)->where(...)->latest()`: the evaluator knows its keys, and not the rest.
            $query = $relation->getQuery()->getQuery();
            if ($relation instanceof R\MorphOneOrMany) $polymorph[] = '    ('.implode(', ', array_map(rust(...), [$class, $method->name, $relation->getRelated()::class, $relation->getMorphType(), $relation->getMorphClass(), $relation->getForeignKeyName(), $relation->getLocalKeyName()])).'),';
            if ($relation instanceof R\BelongsToMany) $pivots[] = '    ('.rust($class).', '.rust($method->name).', '.rust($relation->getPivotAccessor()).', '.$names([$relation->getForeignPivotKeyName(), $relation->getRelatedPivotKeyName(), ...$relation->getPivotColumns()]).', '.rust($relation->getPivotClass() === R\Pivot::class ? '' : $relation->getPivotClass()).'),';
            // Eloquent writes the row of a pivot with a class of its own through that class, which gives it its key.
            if ($relation instanceof R\BelongsToMany && in_array(Illuminate\Database\Eloquent\Concerns\HasUuids::class, class_uses_recursive($relation->getPivotClass()), true))
                $pivotKeys[] = '    ('.rust($class).', '.rust($method->name).', '.rust((new ($relation->getPivotClass()))->getKeyName()).'),';
            // The rows of its pivot, for attach() and sync(): also those of a trait or of a package, and the polymorphic ones.
            if ($relation instanceof R\BelongsToMany) $joined[] = '    ('.rust($class).', ('.implode(', ', array_map(rust(...), [
                $method->name, TenantTables::name($relation->getRelated()->getConnectionName(), $relation->getTable()), $relation->getForeignPivotKeyName(), $relation->getRelatedPivotKeyName(), $relation->getParentKeyName(), $relation->getRelatedKeyName(), $relation->createdAt() ?? '', $relation->updatedAt() ?? '',
            ])).', '.(in_array($relation->createdAt(), $relation->getPivotColumns(), true) ? 'true' : 'false').'), '.($relation instanceof R\MorphToMany ? rust($relation->getMorphType()).', '.rust($relation->getMorphClass()) : '"", ""').'),';
            // `->withTrashed()` of the relation, its deleted rows too, and any other scope that it leaves out.
            if ($removed = removedScopes($relation)) $unscoped[] = '    ('.rust($class).', '.rust($method->name).', '.$names($removed).'),';
            $ofMany = method_exists($relation, 'isOneOfMany') && $relation->isOneOfMany();
            // The query of which row it is has scopes of its own.
            if ($ofMany && array_diff($removed, [Illuminate\Database\Eloquent\SoftDeletingScope::class])) $constrained[] = '    ('.rust($class).', '.rust($method->name).'),';
            // has() asks for the one of many with a method that staudenmeir/eloquent-json-relations replaces, where any of
            // them will do.
            if ($ofMany && !str_starts_with((new ReflectionMethod($relation, 'getRelationExistenceQuery'))->getFileName(), dirname((string) (new ReflectionClass(R\Relation::class))->getFileName()).'/'))
                $constrained[] = '    ('.rust($class).', '.rust($method->name).'),';
            // One of a package, as belongsToJson(), finds its rows in a way of its own. That of a morphTo() is only the column
            // of the other row, which $morphOwners has by asking the relation.
            if (!$relation instanceof R\MorphTo && !str_starts_with((new ReflectionMethod($relation, 'addConstraints'))->getDeclaringClass()->getName(), 'Illuminate\\')) {
                $constrained[] = '    ('.rust($class).', '.rust($method->name).'),';
                continue;
            }
            // By the keys of another table.
            if ($relation instanceof R\HasManyThrough || $relation instanceof R\HasOneThrough) {
                if ($sql = nestedRelation($class, $method)) $nested[] = '    ('.rust($class).', '.rust($method->name).', '.implode(', ', $sql).'),';
                else $constrained[] = '    ('.rust($class).', '.rust($method->name).'),';
                continue;
            }
            // `->latestOfMany()`: which of the rows it is, is in a join.
            $isPlain = $query->limit === null && !$query->offset && !$query->groupLimit && !$query->groups && !$query->havings && !$query->unions && !$query->distinct && !($relation instanceof R\BelongsToMany ? array_slice($query->joins ?? [], 1) : $query->joins);
            if (!$query->wheres && !$query->orders && $isPlain && !$ofMany && !$relation instanceof R\MorphToMany) continue;
            // Columns compared with a value, and orders by them; anything else is of PHP.
            $table = $relation->getRelated()->getTable();
            $column = static fn (mixed $name) => is_string($name) && preg_match('/^(?:'.preg_quote($table, '/').'\.)?(\w+)$/D', $name, $found) ? $found[1] : null;
            $wheres = $orders = [];
            foreach ($query->wheres as $where) {
                $value = ($where['value'] ?? null) instanceof BackedEnum ? $where['value']->value : $where['value'] ?? null;
                [$name, $op, $value] = match ($where['type']) {
                    'Basic' => [$column($where['column']), $where['operator'], $value],
                    'Null' => [$column($where['column']), '=', null],
                    'NotNull' => [$column($where['column']), '!=', null],
                    default => [null, '', null],
                };
                $wheres[] = $where['boolean'] === 'and' && $name !== null && in_array($op, ['=', '!=', '<', '>', '<=', '>='], true) && (is_scalar($value) || $value === null)
                    ? '('.rust($name).', '.rust($op).', '.rust((string) json_encode($value, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION)).')' : null;
            }
            foreach ($query->orders ?? [] as $order) $orders[] = ($name = $column($order['column'] ?? null)) !== null ? '('.rust($name).', '.rust(strtolower($order['direction'])).')' : null;
            // The constraints of its parent's class, which every query of it has, are not the relation's.
            if (!$isPlain || $ofMany || $relation instanceof R\BelongsToMany || in_array(null, [...$wheres, ...$orders], true) || changes($method) || !isSteady($class, $method->name)) {
                if ($sql = nestedRelation($class, $method)) $nested[] = '    ('.rust($class).', '.rust($method->name).', '.implode(', ', $sql).'),';
                else $constrained[] = '    ('.rust($class).', '.rust($method->name).'),';
            }
            else $shaped[] = '    ('.rust($class).', '.rust($method->name).', &['.implode(', ', $wheres).'], &['.implode(', ', $orders).']),';
        }
    }
    // Those that a provider gives it. What says who they are is private.
    foreach (array_keys((fn () => static::$relationResolvers[$class] ?? [])->bindTo(null, Model::class)()) as $name) {
        if (isset($relations[$name]) || method_exists($class, $name) || !$sql = steadyKeys($class, $name)) continue;
        $relation = R\Relation::noConstraints(static fn () => $model->{$name}());
        $relations[$name] = $relation->getRelated()::class;
        $related[] = '    ('.rust($class).', '.rust($name).', '.rust($relation->getRelated()::class).'),';
        if ($relation instanceof R\HasOne || $relation instanceof R\MorphOne || $relation instanceof R\HasOneThrough) $one[] = '    ('.rust($class).', '.rust($name).'),';
        if (($made = fallback($relation)) !== null) $fallbacks[] = '    ('.rust($class).', '.rust($name).', '.implode(', ', array_map(rust(...), $made)).'),';
        if ($scopes = removedScopes($relation)) $unscoped[] = '    ('.rust($class).', '.rust($name).', '.$names($scopes).'),';
        $nested[] = '    ('.rust($class).', '.rust($name).', '.implode(', ', $sql).'),';
    }
    $columns = array_values($written[$class]['columns'] ?? []);
    // An accessor over a column is what reading the column gives.
    if (!$remote) foreach (array_intersect($accessors, $columns) as $name) {
        $gap ??= "$short->$name is changed by an accessor of PHP";
        $hard[$class] ??= "$short->$name is changed by an accessor of PHP";
    }
    $facts[$class] = ['gap' => $gap, 'updates' => $updates, 'states' => $states, 'afterCreating' => $afterCreating, 'relations' => $relations,
        'accessors' => array_values(array_diff($accessors, $columns)), 'columns' => $columns];
    foreach ($model->getCasts() as $column => $cast) {
        if (!is_string($cast)) continue;
        if (class_exists($cast)) $castKinds[$cast] ??= '    ('.rust($cast).', '.$names([...array_values(class_parents($cast)), ...array_values(class_implements($cast))]).'),';
        $caster = explode(':', $cast)[0];
        $gives = method_exists($caster, 'get') ? (new ReflectionMethod($caster, 'get'))->getReturnType() : null;
        if ($gives instanceof ReflectionNamedType && is_a($gives->getName(), DateTimeInterface::class, true)) $castDates[$caster] = '    '.rust($caster).',';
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
foreach ($parents as $class => $made) foreach ($made as $parent) if (($why = $facts[$parent]['gap'] ?? null) !== null) $hard[$class] ??= $why;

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
    $typed .= "typed_model! {\n    ".rust($class)." => $name in ".Str::snake($name)."_model; //@ the model $name\n    gap: ".($hard[$class] === null ? 'None' : 'Some('.rust($hard[$class]).')').";\n    events: [".implode(', ', array_map(static fn (string $event, string $why) => '('.rust($event).', '.rust($why).')', array_keys($unheard[$class]), $unheard[$class]))."];\n    columns: [\n";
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
$setup = $around = null; // $around: what a test with the code of the project inside does not have either
foreach (['tests/Pest.php', 'tests/TestCase.php', ...array_map(static fn ($file) => substr($file, strlen($root) + 1), glob("$root/tests/*Case.php"))] as $path) {
    if (!is_file("$root/$path")) continue;
    $tree = $parser->parse(file_get_contents("$root/$path"));
    foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree, PhpParser\Node\Stmt\ClassMethod::class) as $method) {
        if (in_array((string) $method->name, ['setUp', 'tearDown', 'afterRefreshingDatabase', 'beforeRefreshingDatabase', 'setUpTraits'], true) && $method->stmts) {
            $setup ??= "$path has {$method->name}()";
            if (!in_array((string) $method->name, ['setUp', 'tearDown'], true)) $around ??= "$path has {$method->name}()";
        }
    }
    foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree, PhpParser\Node\PropertyItem::class) as $property) {
        if (in_array((string) $property->name, ['seed', 'seeder'], true)) $around ??= $setup ??= "$path seeds the database";
    }
    if (basename($path) !== 'Pest.php') continue;
    foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree, PhpParser\Node\Expr::class) as $x) {
        if (($x instanceof PhpParser\Node\Expr\MethodCall || $x instanceof PhpParser\Node\Expr\FuncCall) && in_array((string) ($x->name instanceof PhpParser\Node\Expr ? '' : $x->name), ['beforeEach', 'afterEach'], true)) $setup ??= "$path has {$x->name}()";
    }
}

// The others leave their events to PHP: models.php asks the same.
// The columns that `create()` takes: those that a model lists, or all but those that it guards. The rest is left out.
$assignable = [];
foreach (array_keys($facts) as $class) {
    $model = new $class;
    if ($model::isUnguarded() || !$model->getFillable() && !$model->getGuarded()) continue;
    $columns = static fn (array $columns): string => '&['.implode(', ', array_map(rust(...), array_values(array_filter($columns, is_string(...))))).']';
    $assignable[] = '    ('.rust($class).', '.$columns($model->getFillable()).', '.$columns($model->getGuarded()).', '.($model::preventsSilentlyDiscardingAttributes() ? 'true' : 'false').'),';
}
$silent = [];
foreach (array_keys($facts) as $class) {
    $model = new $class;
    if (!$model->usesUniqueIds() && !array_intersect(array_keys((fn () => $this->dispatchesEvents)->call($model)), ['saving', 'creating', 'created', 'saved']) && !array_filter(['saving', 'creating', 'created', 'saved'], static fn ($event) => app('events')->hasListeners("eloquent.$event: $class"))) $silent[] = '    '.rust($class).',';
}

$routes = $paths = $through = [];
// The middleware: its classes with their parameters, and the class of Laravel of one that changes nothing of it.
$router = app('router');
$middleware = static function (mixed $written): string {
    if (!is_string($written)) return '//function';
    [$class, $parameters] = explode(':', $written, 2) + [1 => ''];
    $parent = $class;
    while (class_exists($parent) && !str_starts_with($parent, 'Illuminate\\') && ($above = get_parent_class($parent)) && array_filter((new ReflectionClass($parent))->getMethods(), static fn ($method) => $method->class === $parent && $method->name !== 'redirectTo') === []) $parent = $above;
    return $class.($parent !== $class && str_starts_with($parent, 'Illuminate\\') ? "=$parent" : '').($parameters === '' ? '' : ":$parameters");
};
$everywhere = array_map($middleware, app(Illuminate\Contracts\Http\Kernel::class)->getGlobalMiddleware());
$namedMiddleware = [];
foreach ($router->getMiddleware() + $router->getMiddlewareGroups() as $name => $_)
    $namedMiddleware[] = '    ('.rust((string) $name).', &['.implode(', ', array_map(static fn ($one) => rust($middleware($one)), Illuminate\Support\Arr::flatten([Illuminate\Routing\MiddlewareNameResolver::resolve($name, $router->getMiddleware(), $router->getMiddlewareGroups())]))).']),';
foreach (Illuminate\Support\Facades\Route::getRoutes() as $route) {
    // The form requests of its action, with their parents; `//` is for one that can't be told: that of a domain, or of an action that isn't there.
    $forms = $route->getDomain() ? ['//'] : [];
    try {
        foreach ($route->signatureParameters(['subClass' => Illuminate\Foundation\Http\FormRequest::class]) as $parameter) {
            $form = Illuminate\Support\Reflector::getParameterClassName($parameter);
            array_push($forms, $form, ...array_filter(array_values(class_parents($form)), static fn ($parent) => is_a($parent, Illuminate\Foundation\Http\FormRequest::class, true)));
        }
    } catch (Throwable) {
        $forms[] = '//';
    }
    $forms = '&['.implode(', ', array_map(rust(...), array_values(array_unique($forms)))).']';
    // As Symfony compiles it, without its delimiters and flags. A fallback is no route of its own.
    // What it goes through, and whether a parameter of it is a model.
    try {
        $goes = $route->getDomain() ? ['//'] : array_map($middleware, array_values($router->gatherRouteMiddleware($route)));
        $isBound = $route->signatureParameters(['subClass' => Illuminate\Contracts\Routing\UrlRoutable::class]) !== [] || $route->signatureParameters(['backedEnum' => true]) !== [] || array_filter($route->parameterNames(), static fn ($name) => $router->getBindingCallback($name) !== null) !== [];
        if ($isBound) $goes[] = '//bound';
    } catch (Throwable) {
        $goes = ['//'];
    }
    if ($route->isFallback) $everywhere[] = '//fallback';
    else $through[] = '    &['.implode(', ', array_map(rust(...), $goes)).'],';
    if (!$route->isFallback) $paths[] = '    ('.rust(implode('|', $route->methods())).', '.rust(substr($regex = $route->toSymfonyRoute()->compile()->getRegex(), 1, (int) strrpos($regex, '}') - 1)).', '.$forms.'),';
    if (!$route->getName()) continue;
    $fields = array_map(static fn ($name, $field) => '('.rust($name).', '.rust($field).')', array_keys($route->bindingFields()), $route->bindingFields());
    $routes[] = '    ('.rust($route->getName()).', '.rust(($route->getDomain() ? '//'.$route->getDomain() : '').'/'.ltrim($route->uri(), '/')).', &['.implode(', ', $fields).']),';
}
sort($routes);
// In their order: Laravel takes the first one that matches.
$paths = array_unique($paths);
$through = array_intersect_key($through, $paths);
// Whether the application leaves anything for after its answer.
$defers = false;
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator(app_path(), FilesystemIterator::SKIP_DOTS)) as $file)
    $defers = $defers || ($file->getExtension() === 'php' && preg_match('/\b(?:defer|flexible)\s*\(/', (string) file_get_contents((string) $file)) === 1);
// The configuration that the tests name, and nothing else of it: a key may be a secret.
$named = $configured = $unconfigured = [];
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$root/tests", FilesystemIterator::SKIP_DOTS)) as $file)
    if ($file->getExtension() === 'php' && preg_match_all('/\'([A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+)\'/', (string) file_get_contents((string) $file), $found)) $named += array_flip($found[1]);
// Those with a variable in their name: `config("queue.connections.{$connection}.retry_after")`, each one that there is.
$withVariables = static function (string $source): array {
    if (!preg_match_all('/\bconfig\((?:\)->\w+\()?"((?:[A-Za-z0-9_-]+\.)+(?:(?:[A-Za-z0-9_-]+|\{\$\w+\}|\$\w+)(?:\.(?=[\w{$-])|(?=")))+)"/', $source, $found)) return [];
    $named = [];
    foreach (array_filter($found[1], static fn (string $name): bool => str_contains($name, '$')) as $name) {
        $known = [''];
        foreach (explode('.', $name) as $part)
            $known = array_merge([], ...array_map(static function (string $before) use ($part): array {
                $parts = !str_contains($part, '$') ? [$part] : array_keys((array) config(rtrim($before, '.')));
                return array_values(array_filter(array_map(static fn ($part): string => "$before$part.", $parts), static fn (string $key): bool => config()->has(rtrim($key, '.'))));
            }, $known));
        $named += array_fill_keys(array_map(static fn (string $key): string => rtrim($key, '.'), $known), true);
    }
    return $named;
};
$asked = [];
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$root/tests", FilesystemIterator::SKIP_DOTS)) as $file) {
    if ($file->getExtension() !== 'php') continue;
    $source = (string) file_get_contents((string) $file);
    $named += $withVariables($source);
    // The classes of the application that a request factory reads, whose PHP the evaluator runs for it.
    if (preg_match('/\bextends\s+\\\\?(?:\w+\\\\)*RequestFactory\b/', $source) && preg_match_all('/^use\s+(App\\\\[\w\\\\]+);/m', $source, $found)) $asked += array_flip($found[1]);
}
foreach (array_keys($asked) as $class) {
    if (!class_exists($class) || is_subclass_of($class, Illuminate\Database\Eloquent\Model::class) || !($file = (new ReflectionClass($class))->getFileName())) continue;
    $source = (string) file_get_contents($file);
    if (preg_match_all('/\bconfig\(\s*\'([A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+)\'\s*[,)]/', $source, $found)) $named += array_flip($found[1]);
    // `config('filesystems.disks.'.self::name().'.bucket')`: with what follows the name, for all that a disk has is also its secret.
    $named += $withVariables((string) preg_replace('/\bconfig\(\s*\'((?:[A-Za-z0-9_-]+\.)+)\'\s*\.[^\'",;]+\.\s*\'((?:\.[A-Za-z0-9_-]+)+)\'/', 'config("$1{\$name}$2"', $source));
}
// What Sanctum begins its tokens with.
if (class_exists('Laravel\Sanctum\Sanctum')) $named['sanctum.token_prefix'] = true;
// The brokers of passwords, which a test names by one word.
foreach (array_keys((array) config('auth.passwords')) as $broker) $named += ['auth.defaults.passwords' => true, "auth.passwords.$broker.table" => true, "auth.passwords.$broker.expire" => true, "auth.passwords.$broker.driver" => true];
// And what the observers and the classes that make data read of it with `config('...')` or `Config::string('...')`: the
// evaluator runs them.
foreach (["$root/app/Observers", "$root/database", ...array_map(static fn (string $folder): string => "$root/$folder", json_decode((string) getenv('LARAVEL_TEST_DATA_FOLDERS'), true) ?: [])] as $folder)
    foreach (is_dir($folder) ? new RecursiveIteratorIterator(new RecursiveDirectoryIterator($folder, FilesystemIterator::SKIP_DOTS)) : array_filter([$folder], is_file(...)) as $file)
        if (str_ends_with((string) $file, '.php') && preg_match_all('/\b(?:config|Config::\w+)\(\s*\'([A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+)\'/', (string) file_get_contents((string) $file), $found)) $named += array_flip($found[1]);
// What the registrar of the permissions tells of their tables.
if (class_exists('Spatie\\Permission\\PermissionRegistrar')) $named += ['permission.column_names.permission_pivot_key' => true, 'permission.column_names.role_pivot_key' => true];
// The column of a shared table that says whose row it is.
if (is_string(config('tenancy.models.tenant'))) $named['tenancy.models.tenant_key_column'] = true;
// And the language that a text falls back to.
$translates = array_values(array_filter(array_keys($facts), static fn ($class) => in_array('Spatie\\Translatable\\HasTranslations', class_uses_recursive($class), true)));
if ($translates) $named['app.fallback_locale'] = true;
ksort($named);
// The lines of the project in each language, all of them: a test may translate a key that it has in a variable, and one
// without a line gives itself.
$json = $groups = [];
$languages = array_unique([config('app.locale'), config('app.fallback_locale'), ...array_map(static fn (string $path): string => basename($path, '.json'), glob(lang_path('*')) ?: [])]);
foreach ($languages as $language) {
    if (!is_string($language) || $language === 'vendor') continue;
    $json[$language] = (object) array_filter(app('translation.loader')->load($language, '*', '*'), is_string(...));
    $groups[$language] = [];
    foreach (array_unique(['auth', 'pagination', 'passwords', 'validation', ...array_map(static fn (string $path): string => basename($path, '.php'), glob(lang_path("$language/*.php")) ?: [])]) as $group)
        $groups[$language] += array_filter(Illuminate\Support\Arr::dot(app('translation.loader')->load($language, $group), "$group."), is_string(...));
    $groups[$language] = (object) $groups[$language];
}
$lines = json_encode(['locale' => config('app.locale'), 'fallback' => config('app.fallback_locale'), 'json' => $json, 'groups' => $groups], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
// What sets a key where the evaluator doesn't see it: the base of the tests, and a class of the application.
$assigns = '';
foreach (["$root/app", "$root/tests"] as $folder)
    foreach (is_dir($folder) ? new RecursiveIteratorIterator(new RecursiveDirectoryIterator($folder, FilesystemIterator::SKIP_DOTS)) : [] as $file) {
        if ($file->getExtension() !== 'php' || str_starts_with((string) $file, "$root/tests/") && str_ends_with((string) $file, 'Test.php')) continue;
        $source = (string) file_get_contents((string) $file);
        if (preg_match('/\bconfig\(\s*\[|\bconfig\(\)|\bConfig::set\(|->set\(/', $source)) $assigns .= $source;
    }
$isSet = static function (string $key) use ($assigns): bool {
    for ($at = $key; $at !== ''; $at = (string) substr($at, 0, (int) strrpos($at, '.'))) if (str_contains($assigns, "'$at'") || str_contains($assigns, "\"$at\"")) return true;
    return false;
};
foreach (array_keys($named) as $key) {
    if (!config()->has($key)) {
        if (!$isSet((string) $key)) $unconfigured[] = '    '.rust((string) $key).',';
        continue;
    }
    $value = config($key);
    $plain = !is_object($value) && !is_resource($value);
    if (is_array($value)) array_walk_recursive($value, static function ($item) use (&$plain): void { $plain = $plain && !is_object($item); });
    if ($plain && ($json = json_encode($value, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION)) !== false) $configured[] = '    ('.rust($key).', '.rust($json).'),';
}
// The connections that models name, in the database of the tests: on PostgreSQL, each with its schemas.
$own = config('database.connections.'.config('database.default').'.database');
$places = [];
foreach (array_unique(array_filter(array_map(static fn (string $class): ?string => (new $class)->getConnectionName(), array_keys($facts)))) as $name) {
    if (TenantTables::shared($name)) continue;
    $place = config("database.connections.$name");
    if (($place['database'] ?? null) !== $own || ($place['driver'] ?? '') === 'sqlite') continue;
    $path = $place['search_path'] ?? $place['schema'] ?? [];
    $places[] = '    ('.rust($name).', &['.implode(', ', array_map(rust(...), is_array($path) ? $path : preg_split('/[\s,"\']+/', $path, -1, PREG_SPLIT_NO_EMPTY))).']),';
}
// The package of tenants: how each one's tables and configuration are found.
$tenancy = $virtual = [];
$tenantModel = config('tenancy.models.tenant');
if (is_string($tenantModel) && class_exists($tenantModel)) {
    $manager = (string) config('tenancy.database.managers.pgsql');
    $central = config('database.connections.'.config('tenancy.database.central_connection', config('database.default')));
    $path = $central['search_path'] ?? $central['schema'] ?? 'public';
    $settings = [];
    // The names of the bootstrapper and of the feature that did it before.
    foreach ([['Stancl\\Tenancy\\Bootstrappers\\TenantConfigBootstrapper', 'tenancy.bootstrappers'], ['Stancl\\Tenancy\\Features\\TenantConfig', 'tenancy.features']] as [$class, $listed])
        if (in_array($class, (array) config($listed), true) && class_exists($class)) $settings += $class::$storageToConfigMap;
    // Whether the database of a tenant is made with it: the job may be in a pipeline.
    $creates = false;
    foreach (app('events')->getRawListeners()['Stancl\\Tenancy\\Events\\TenantCreated'] ?? [] as $listener) {
        $creates = $creates || reaches($listener, 'Stancl\\Tenancy\\Jobs\\CreateDatabase');
    }
    // Whether the tenants share the tables, each row with its tenant: nothing changes the database for one.
    $shared = !array_filter((array) config('tenancy.bootstrappers'), static fn ($class): bool => is_string($class) && preg_match('/Database|Postgres|RLS/', class_basename($class)) === 1);
    $tenancy[] = '    Tenancy { model: '.rust($tenantModel).', prefix: '.rust((string) config('tenancy.database.prefix')).', suffix: '.rust((string) config('tenancy.database.suffix')).', schemas: '.(str_ends_with($manager, 'PostgreSQLSchemaManager') ? 'true' : 'false').', creates: '.($creates ? 'true' : 'false').', shared: '.($shared ? 'true' : 'false').', column: '.rust((string) (config('tenancy.models.tenant_key_column') ?? 'tenant_id'))
        .', central: &['.implode(', ', array_map(rust(...), is_array($path) ? $path : preg_split('/[\s,"\']+/', $path, -1, PREG_SPLIT_NO_EMPTY))).'], config: &['.implode(', ', array_map(static fn ($column, $keys) => '('.rust($column).', &['.implode(', ', array_map(rust(...), (array) $keys)).'])', array_keys($settings), $settings)).'] },';
}
// The models that keep the columns that their table lacks in one of JSON.
foreach (array_keys($facts) as $class)
    if (in_array('Stancl\\VirtualColumn\\VirtualColumn', class_uses_recursive($class), true)) $virtual[] = '    ('.rust($class).', '.rust($class::getDataColumn()).', &['.implode(', ', array_map(rust(...), $class::getCustomColumns())).']),';
// The models whose queries rennokki/laravel-eloquent-query-cache can keep.
$cached = array_values(array_filter(array_keys($facts), static fn ($class) => in_array('Rennokki\\QueryCache\\Traits\\QueryCacheable', class_uses_recursive($class), true)));
// The models that store their dates in a format of their own, such as one with microseconds.
$dateFormats = [];
foreach (array_keys($facts) as $class) {
    try { $format = (new $class)->getDateFormat(); } catch (Throwable) { continue; }
    if ($format !== 'Y-m-d H:i:s') $dateFormats[] = '    ('.rust($class).', '.rust($format).'),';
}
// The package of roles: its models, and the guards of each class with them.
$guarded = $roles = [];
if (class_exists('Spatie\\Permission\\Guard') && !config('permission.teams') && !config('permission.enable_wildcard_permission') && !config('permission.events_enabled')) {
    $roles[] = '    ('.rust(config('permission.models.permission')).', '.rust(config('permission.models.role')).'),';
    foreach (array_keys($facts) as $class)
        if (method_exists($class, 'givePermissionTo') || method_exists($class, 'assignRole')) $guarded[] = '    ('.rust($class).', '.rust(Spatie\Permission\Guard::getDefaultName($class)).', &['.implode(', ', array_map(rust(...), Spatie\Permission\Guard::getNames($class)->all())).']),';
}
// The package of files: what each model with them says of its collections, and where a file goes.
$media = $mediaSettings = [];
if (interface_exists('Spatie\\MediaLibrary\\HasMedia') && ($generator = config('media-library.path_generator'))) {
    $mediaSettings[] = '    ('.rust((string) config('media-library.disk_name')).', '.rust((string) config('media-library.conversions_disk_name')).', '.(int) config('media-library.max_file_size').', '.(is_a(config('media-library.url_generator'), 'Spatie\\MediaLibrary\\Support\\UrlGenerator\\DefaultUrlGenerator', true) && (new ReflectionClass(config('media-library.url_generator')))->getName() === 'Spatie\\MediaLibrary\\Support\\UrlGenerator\\DefaultUrlGenerator' && !config('media-library.version_urls') ? 'true' : 'false').'),';
    foreach (array_keys($facts) as $class) {
        if (!is_a($class, 'Spatie\\MediaLibrary\\HasMedia', true) || !method_exists($class, 'addMediaFromString')) continue;
        $why = '';
        $collections = $converted = $filePlaces = [];
        $file = '';
        try {
            $model = new $class;
            $relation = R\Relation::noConstraints(static fn () => $model->media());
            $file = $relation->getRelated()::class;
            $model->registerMediaCollections();
            foreach ($model->mediaCollections as $collection) {
                if ((new ReflectionFunction($collection->acceptsFile))->getFileName() !== (new ReflectionClass($collection))->getFileName()) $why = "its collection $collection->name says in PHP which files it takes";
                $collections[] = '('.rust($collection->name).', '.rust($collection->diskName).', '.rust($collection->conversionsDiskName).', '.(int) $collection->collectionSizeLimit.', &['.implode(', ', array_map(rust(...), $collection->acceptsMimeTypes)).'])';
                if ($collection->generateResponsiveImages) $converted[$collection->name] = true;
            }
            $model->registerAllMediaConversions();
            foreach ($model->mediaConversions as $conversion)
                foreach ([...array_map(static fn ($collection) => $collection->name, $model->mediaCollections), '*'] as $name) if ($conversion->shouldBePerformedOn($name === '*' ? "\0" : $name)) $converted[$name] = true;
            if (config('media-library.file_namer') !== 'Spatie\\MediaLibrary\\Support\\FileNamer\\DefaultFileNamer') $why = 'its files are named by '.config('media-library.file_namer');
            if (app('events')->hasListeners('Spatie\\MediaLibrary\\MediaCollections\\Events\\MediaHasBeenAddedEvent')) $why = 'the application hears of each new file';
            // The place of a file is a text with what its row has: it is asked with two rows, and the same text says both.
            $asked = static function (int $from, string $collection) use ($relation, $file): array {
                $row = [];
                foreach (['id', 'uuid', 'name', 'file_name', 'mime_type', 'disk'] as $index => $column) $row[$column] = $from + $index;
                $row = ['collection_name' => $collection, $relation->getMorphType() => 't'.($from + 50), $relation->getForeignKeyName() => $from + 60] + $row;
                $asked = (new $file)->setRawAttributes($row);
                $text = Spatie\MediaLibrary\Support\PathGenerator\PathGeneratorFactory::create($asked)->getPath($asked);
                foreach ($row as $column => $value) if ($column !== 'collection_name') $text = str_replace((string) $value, '{'.$column.'}', $text);
                return [$collection === 'default' ? $text : str_replace($collection, '{collection_name}', $text), $asked];
            };
            foreach (['default', 'a-collection'] as $name) {
                [$filePlaces[], $row] = $asked(710000, $name);
                if (end($filePlaces) !== $asked(830000, $name)[0] || preg_match('/\d{4}|[0-9a-f]{12}/', end($filePlaces))) $why = 'the place of its files is not a text with the columns of their row';
            }
            // The order of a new file is after the last one of its model, which the application may say in another way.
            // Its query is read on a database of nothing: the one of the application may not be there now.
            $resolver = Model::getConnectionResolver();
            Model::setConnectionResolver($nothing ??= new class(new Illuminate\Database\SQLiteConnection(new PDO('sqlite::memory:'))) implements Illuminate\Database\ConnectionResolverInterface {
                public function __construct(private Illuminate\Database\Connection $only) {}
                public function connection($name = null) { return $this->only; }
                public function getDefaultConnection() { return 'nothing'; }
                public function setDefaultConnection($name) {}
            });
            try {
                $queries = $nothing->connection()->pretend(static fn () => $row->getHighestOrderNumber());
            } finally {
                Model::setConnectionResolver($resolver);
            }
            $wanted = [(string) $row->{$relation->getMorphType()}, (string) $row->{$relation->getForeignKeyName()}];
            if (count($queries) !== 1 || array_map(strval(...), $queries[0]['bindings']) !== $wanted || !str_contains($queries[0]['query'], $relation->getForeignKeyName()) || !str_contains($queries[0]['query'], 'order_column')) $why = 'its files have an order of the application';
        } catch (Throwable $error) {
            $why = get_class($error).': '.$error->getMessage();
        }
        $media[] = '    ('.rust($class).', '.rust($file).', &['.implode(', ', $collections).'], &['.implode(', ', array_map(rust(...), array_map(strval(...), array_keys($converted)))).'], '.rust($filePlaces[0] ?? '').', '.rust($filePlaces[1] ?? '').', '.rust($why).'),';
    }
}
// The package of translations. What the application writes over it, or a mutator of the column, is of its PHP.
$translatable = $untranslated = [];
$regular = $translates && !($texts = app('Spatie\\Translatable\\Translatable'))->missingKeyCallback && !$texts->allowNullForTranslation && !$texts->allowEmptyStringForTranslation;
foreach ($translates as $class) {
    $model = new $class;
    $own = static fn (string $method): bool => !str_contains((string) (new ReflectionMethod($class, $method))->getFileName(), 'laravel-translatable');
    $known = $regular && !method_exists($class, 'getFallbackLocale') && !array_filter(['setAttribute', 'getTranslation', 'getTranslations', 'setTranslation', 'setTranslations', 'getLocale', 'normalizeLocale', 'filterTranslations'], $own);
    $columns = array_values(array_filter($model->getTranslatableAttributes(), static fn ($column) => is_string($column) && !$model->hasGetMutator($column) && !$model->hasAttributeMutator($column) && !$model->hasSetMutator($column) && !$model->hasAttributeSetMutator($column)));
    if (!$columns) continue;
    // Another package may read the columns, or a method of the application: what they give then is the text of the
    // language as this package gives it, or those of every one. Each has to be so for whatever a row may have: a text, an
    // empty one, only that of another language or of the fallback, none, or no value at all.
    $text = $every = true;
    $locales = array_unique([app()->getLocale(), 'zz']);
    $falls = (string) ($texts->fallbackLocale ?? config('app.fallback_locale'));
    try {
        foreach ($locales as $locale) {
            app()->setLocale($locale);
            foreach ([[$locale => 'oNe <b>& ', 'xx' => 'two'], [$locale => '', 'xx' => 'two'], [$locale => '0'], ['xx' => 'two'], [$falls => 'three', 'xx' => 'two'], [], null] as $stored) foreach ($columns as $column) {
                $row = (new $class)->setRawAttributes([$column => $stored === null ? null : json_encode($stored)]);
                $read = $row->getAttribute($column);
                if ($read !== $row->getTranslation($column, $row->getLocale(), $row->useFallbackLocale())) $text = false;
                if ($read !== $stored) $every = false;
            }
        }
    } catch (Throwable) {
        $text = $every = false;
    } finally {
        app()->setLocale($locales[0]);
    }
    $names = '&['.implode(', ', array_map(rust(...), $columns)).']';
    if (!$every && !($known && $text)) $untranslated[] = '    ('.rust($class).", $names),";
    elseif ($known) $translatable[] = '    ('.rust($class).", $names, ".($model->useFallbackLocale() ? 'true' : 'false').', '.(($texts->fallbackLocale ?? null) === null ? 'None' : 'Some('.rust($texts->fallbackLocale).')').', '.($texts->fallbackAny ? 'true' : 'false').', '.($text ? 'true' : 'false').'),';
}
// The package of features: its table or that it keeps them in the process, the features that are classes and those that
// the application defines, with the value of one that is always the same.
$pennant = $features = $defined = $scopes = [];
$inMemory = $ownScope = false;
if (class_exists('Laravel\\Pennant\\Feature') && ($store = config('pennant.stores.'.config('pennant.default'))) && in_array($store['driver'], ['database', 'array'], true)) {
    $manager = app('Laravel\\Pennant\\FeatureManager');
    $morphs = (fn () => $this->useMorphMap)->call($manager);
    $ownScope = (fn () => $this->defaultScopeResolver !== null)->call($manager);
    $inMemory = $store['driver'] === 'array';
    foreach ($manager->store()->nameMap() as $name => $resolver) {
        $constant = is_scalar($resolver) && !(is_string($resolver) && class_exists($resolver)) ? json_encode($resolver) : '';
        $defined[$name] = '    ('.rust((string) $name).', '.rust($constant).'),';
    }
    // What a file of the project defines later, such as in the setUp() of its test case.
    foreach (["$root/app", "$root/tests"] as $folder)
        foreach (is_dir($folder) ? new RecursiveIteratorIterator(new RecursiveDirectoryIterator($folder, FilesystemIterator::SKIP_DOTS)) : [] as $file) {
            if ($file->getExtension() !== 'php' || !str_contains($source = (string) file_get_contents((string) $file), 'Pennant') || !preg_match_all('/::define\(\s*(?:([\'"])([^\'"$]+)\1\s*,)?/', $source, $found)) continue;
            foreach ($found[2] as $name) $defined[$name ?: '*'] ??= '    ('.rust($name ?: '*').', ""),';
        }
    foreach (array_keys($facts) as $class)
        if (is_a($class, 'Laravel\\Pennant\\Contracts\\FeatureScopeSerializeable', true) || is_a($class, 'Laravel\\Pennant\\Contracts\\FeatureScopeable', true)) $scopes[] = '    '.rust($class).',';
    if (!$inMemory) $pennant[] = '    ('.rust(TenantTables::name(null, $store['table'] ?? 'features')).', '.($morphs ? 'true' : 'false').'),';
    if (is_dir("$root/app/Features")) foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$root/app/Features", FilesystemIterator::SKIP_DOTS)) as $file) {
        $class = 'App\\'.str_replace('/', '\\', substr((string) $file, strlen($root.'/app/'), -4));
        if ($file->getExtension() !== 'php' || !class_exists($class) || !(new ReflectionClass($class))->isInstantiable() || !method_exists($class, 'resolve') && !method_exists($class, '__invoke')) continue;
        $features[] = '    ('.rust($class).', '.rust((new ReflectionClass($class))->getDefaultProperties()['name'] ?? $class).', '.(method_exists($class, 'before') ? 'true' : 'false').'),';
    }
}
// A project may keep the uuid of a model in such a column, where the key of the model is another one: the relation says it.
foreach ($morphTos as [$class, $relation, $type, $id]) {
    foreach (array_keys($facts) as $target) {
        try {
            $probe = new $class;
            $named = (new $target)->getMorphClass();
            $probe->setRawAttributes([$type => $named, $id => '0']);
            $found = $probe->{$relation}();
            $owner = $found instanceof R\MorphTo ? $found->getOwnerKeyName() : null;
            if ($owner !== null && $found->getRelated()::class === $target && $owner !== (new $target)->getKeyName()) $morphOwners[] = '    ('.implode(', ', array_map(rust(...), [$class, $relation, $target, $owner])).'),';
        } catch (Throwable) {
        }
    }
}
file_put_contents("$output/app.rs", "// Written by `cargo laravel-test browser`: the configuration of the application in PHP that its tests' data reads.\n".
    '/// Where its code is: its tests read files of it.
'.'pub static ROOT: &str = '.rust($root).";\n".
    '/// Where its URLs start in a test.
'.'pub static URL: &str = '.rust((string) config('app.url')).";\n".
    "/// What each connection to the database of PHP begins with: a TIMESTAMP of MySQL is read by the clock of the session.\npub static SESSION: &[&str] = &[".
    (in_array(Illuminate\Support\Facades\DB::connection()->getDriverName(), ['mysql', 'mariadb'], true) ? rust('SET time_zone = '.(($zone = Illuminate\Support\Facades\DB::connection()->getConfig('timezone')) === null ? 'DEFAULT' : "'$zone'")) : '')."];\n\n".
    'pub static TIMEZONE: &str = '.rust(config('app.timezone')).";\n\n/// The casts of each model: class, column, cast.\npub static CASTS: &[(&str, &str, &str)] = &[\n".implode("\n", $casts)."\n];\n\n".
    "/// The configuration that the tests name: key, JSON.\npub static CONFIG: &[(&str, &str)] = &[\n".implode("\n", $configured)."\n];\n\n".
    "/// Those that they name and it hasn't.\npub static UNCONFIGURED: &[&str] = &[\n".implode("\n", $unconfigured)."\n];\n\n".
    "/// The connections that models name, with their schemas.\npub static CONNECTIONS: &[(&str, &[&str])] = &[\n".implode("\n", $places)."\n];\n\n".
    "/// The lines of the project in each language, as JSON.\npub static LINES: &str = ".rust($lines).";\n\n".
    "/// The columns whose mutators have no Rust form.\npub static SETTERS: &[(&str, &str)] = &[\n".implode("\n", $setters)."\n];\n\n".
    "/// The columns that a mutator of PHP changes, and why it has no Rust form.\npub static MUTATORS: &[(&str, &str, &str)] = &[\n".implode("\n", $mutators)."\n];\n\n".
    "/// The models whose saves nothing of the application hears.\npub static SILENT: &[&str] = &[\n".implode("\n", $silent)."\n];\n\n".
    "/// The named routes: name, URI and the columns that bind its parameters.\npub static ROUTES: &[(&str, &str, &[(&str, &str)])] = &[\n".implode("\n", $routes)."\n];\n\n".
    "/// Every route, in their order: its methods, the pattern of its path and its form requests.\npub static PATHS: &[(&str, &str, &[&str])] = &[\n".implode("\n", $paths)."\n];\n\n".
    "/// The middleware of each of those, `//bound` for one that takes a model, and `//` for one that can't be told.\npub static THROUGH: &[&[&str]] = &[\n".implode("\n", $through)."\n];\n\n".
    "/// That of every request.\npub static EVERYWHERE: &[&str] = &[".implode(', ', array_map(rust(...), array_values(array_unique($everywhere))))."];\n\n".
    "/// What the names of a middleware and of a group of them stand for.\npub static MIDDLEWARE: &[(&str, &[&str])] = &[\n".implode("\n", $namedMiddleware)."\n];\n\n".
    "/// Whether the application leaves anything for after its answer.\npub static DEFERS: bool = ".($defers ? 'true' : 'false').";\n\n".
    "/// The guards and their drivers.\npub static GUARDS: &[(&str, &str)] = &[".implode(', ', array_map(static fn ($name, $guard) => '('.rust((string) $name).', '.rust((string) ($guard['driver'] ?? '')).')', array_keys((array) config('auth.guards')), (array) config('auth.guards')))."];\n\n".
    "/// The relations: class, name, the class that they give.\npub static RELATED: &[(&str, &str, &str)] = &[\n".implode("\n", $related)."\n];\n\n".
    "/// Those that give one model.\npub static ONE: &[(&str, &str)] = &[\n".implode("\n", $one)."\n];\n\n".
    "/// What a relation of one gives when it finds no model: class, name, the column that gets the key of its owner and that of the owner, and its attributes as JSON, or nothing when only PHP can make it.\npub static FALLBACKS: &[(&str, &str, &str, &str, &str)] = &[\n".implode("\n", $fallbacks)."\n];\n\n".
    "/// Those with more than their keys: conditions or an order.\npub static CONSTRAINED: &[(&str, &str)] = &[\n".implode("\n", $constrained)."\n];\n\n".
    "/// The global scopes that a relation takes away, `withTrashed()` too: class, name, the scopes.\npub static UNSCOPED: &[(&str, &str, &[&str])] = &[\n".implode("\n", $unscoped)."\n];\n\n".
    "/// The casts that are a class: its name, its parents and its interfaces.\npub static CAST_KINDS: &[(&str, &[&str])] = &[\n".implode("\n", $castKinds)."\n];\n\n".
    "/// The casts of a class whose get() says that it gives a date.\npub static CAST_DATES: &[&str] = &[\n".implode("\n", $castDates)."\n];\n\n".
    "/// Those whose keys are in a column of JSON: class, name, the path of the keys, the column that has each one.\npub static JSON_KEYS: &[(&str, &str, &str, &str)] = &[\n".implode("\n", $jsonKeys)."\n];\n\n".
    "/// Those with conditions and orders on their columns: class, name, the conditions (column, operator, JSON), the orders.\n#[allow(clippy::type_complexity)]\npub static SHAPED: &[(&str, &str, &[(&str, &str, &str)], &[(&str, &str)])] = &[\n".implode("\n", $shaped)."\n];\n\n".
    "/// Those that SQL says: class, name, the column of the model that they compare, the query of their keys, its values as JSON (`parent`, that column, and `now`), the orders and the limit.\n#[allow(clippy::type_complexity)]\npub static NESTED: &[(&str, &str, &str, &str, &[&str], &[(&str, &str)], Option<i64>)] = &[\n".implode("\n", $nested)."\n];\n\n".
    "/// The rows of the pivot of each relation of many to many, as a model has its own, and the column and the name of the model's class in a polymorphic one.\n#[allow(clippy::type_complexity)]\npub static JOINED: &[(&str, (&str, &str, &str, &str, &str, &str, &str, &str, bool), &str, &str)] = &[\n".implode("\n", $joined)."\n];\n\n".
    "/// The tenants of the application: their model, the names of their databases or schemas, those of the central application and the columns that change the configuration.\npub struct Tenancy {\n    pub model: &'static str,\n    pub prefix: &'static str,\n    pub suffix: &'static str,\n    pub schemas: bool,\n    pub creates: bool,\n    pub shared: bool,\n    pub column: &'static str,\n    pub central: &'static [&'static str],\n    pub config: &'static [(&'static str, &'static [&'static str])],\n}\npub static TENANCY: &[Tenancy] = &[\n".implode("\n", $tenancy)."\n];\n\n".
    "/// The models that keep the columns that their table lacks in one of JSON: class, that column, the columns of the table.\npub static VIRTUAL: &[(&str, &str, &[&str])] = &[\n".implode("\n", $virtual)."\n];\n\n".
    "/// The models whose queries a package keeps in the cache.\npub static CACHED: &[&str] = &[\n".implode("\n", array_map(static fn ($class) => '    '.rust($class).',', $cached))."\n];\n\n".
    "/// The models whose dates have a format of their own in the table: class, that format.\npub static DATE_FORMATS: &[(&str, &str)] = &[\n".implode("\n", $dateFormats)."\n];\n\n".
    "/// The models of the permissions and of the roles.\npub static ROLES: &[(&str, &str)] = &[\n".implode("\n", $roles)."\n];\n\n".
    "/// The models whose columns have a text for each language: class, columns, whether one without a text takes another's, the language and whether any will do, and whether reading the column gives the text.\npub static TRANSLATABLE: &[(&str, &[&str], bool, Option<&str>, bool, bool)] = &[\n".implode("\n", $translatable)."\n];\n\n".
    "/// Those that read theirs in a way of their own, which only PHP knows: class, columns.\npub static UNTRANSLATED: &[(&str, &[&str])] = &[\n".implode("\n", $untranslated)."\n];\n\n".
    "/// The models that have them: class, the guard of its names, all its guards.\npub static GUARDED: &[(&str, &str, &[&str])] = &[\n".implode("\n", $guarded)."\n];\n\n".
    "/// The files of the package that keeps them: their disk, that of what is made of them, the bytes that one may have, whether their address is the one of their disk.\npub static MEDIA_SETTINGS: &[(&str, &str, i64, bool)] = &[\n".implode("\n", $mediaSettings)."\n];\n\n".
    "/// The models with files: class, the class of the files, the collections (name, disk, disk of what is made of them, how many it keeps, the types that it takes), those that something is made of (`*`, one without a name), where a file goes in the collection `default` and in another one, why it is only in PHP.\n#[allow(clippy::type_complexity)]\npub static MEDIA: &[(&str, &str, &[(&str, &str, &str, i64, &[&str])], &[&str], &str, &str, &str)] = &[\n".implode("\n", $media)."\n];\n\n".
    "/// The table of the features, and whether it names a model by the morph map.\npub static PENNANT: &[(&str, bool)] = &[\n".implode("\n", $pennant)."\n];\n\n".
    "/// Whether it keeps them in the process, with no table.\npub static PENNANT_ARRAY: bool = ".($inMemory ? 'true' : 'false').";\n\n".
    "/// Whether the application says who a feature without a scope is for.\npub static OWN_SCOPE: bool = ".($ownScope ? 'true' : 'false').";\n\n".
    "/// The features that something defines: name, the JSON of a value that is always the same. `*`: others, whose name isn't written.\npub static DEFINED_FEATURES: &[(&str, &str)] = &[\n".implode("\n", $defined)."\n];\n\n".
    "/// The models that say themselves how a feature names them.\npub static SCOPES: &[&str] = &[\n".implode("\n", $scopes)."\n];\n\n".
    "/// The features that are classes: class, name, whether it has a before().\npub static FEATURES: &[(&str, &str, bool)] = &[\n".implode("\n", $features)."\n];\n\n".
    "/// What the pivot of a relation of many to many has: class, relation, the name of the pivot, its columns and its class when it has one.\npub static PIVOTS: &[(&str, &str, &str, &[&str], &str)] = &[\n".implode("\n", $pivots)."\n];\n\n".
    "/// The key that the class of a pivot gives to its rows, an ordered uuid: class, relation, column.\npub static PIVOT_KEYS: &[(&str, &str, &str)] = &[\n".implode("\n", $pivotKeys)."\n];\n\n".
    "/// What `create()` may give a model: class, the columns that it lists, those that it guards, whether another one is an error.\npub static ASSIGNABLE: &[(&str, &[&str], &[&str], bool)] = &[\n".implode("\n", $assignable)."\n];\n\n".
    "/// What the arrays of a model leave out, keep and add: class, hidden, visible, appended.\npub static SERIALIZED: &[(&str, &[&str], &[&str], &[&str])] = &[\n".implode("\n", $serialized)."\n];\n\n".
    "/// The polymorphic ones: class, name, the class that they give, the column of the type and its value, the column of the key, the own key.\npub static MORPHS: &[(&str, &str, &str, &str, &str, &str, &str)] = &[\n".implode("\n", $polymorph)."\n];\n\n".
    "/// The columns of each `morphTo()`: class, relation, the column of the class, that of the key.\npub static MORPH_TO: &[(&str, &str, &str, &str)] = &[\n".implode('', array_map(static fn (array $one) => '    ('.implode(', ', array_map(rust(...), $one))."),\n", $morphTos))."];\n\n".
    "/// The column that a `morphTo()` finds a model by, where that isn't its key: class, relation, the class that it gives, column.\npub static MORPH_OWNERS: &[(&str, &str, &str, &str)] = &[\n".implode("\n", $morphOwners)."\n];\n\n".
    "/// What a polymorphic column has for each model.\npub static MORPH_CLASSES: &[(&str, &str)] = &[\n".implode("\n", $morphClasses)."\n];\n\n".
    "/// The states of the factories: class, method.\npub static STATES: &[(&str, &str)] = &[\n".implode('', array_map(static fn ($class, $fact) => implode('', array_map(static fn ($name) => '    ('.rust($class).', '.rust($name)."),\n", array_filter(array_keys($fact['states']), static fn ($name) => !method_exists(Illuminate\Database\Eloquent\Factories\Factory::class, (string) $name)))), array_keys($facts), $facts))."];\n\n".
    "/// What Laravel guesses a relation to each model is called: class, of many, of one.\npub static NAMES: &[(&str, &str, &str)] = &[\n".implode('', array_map(static fn ($class) => '    ('.rust($class).', '.rust(Str::camel(Str::plural(class_basename($class)))).', '.rust(Str::camel(class_basename($class)))."),\n", array_keys($facts)))."];\n\n".
    "/// Accessors, which read what no column has: class, name.\npub static ACCESSORS: &[(&str, &str)] = &[\n".implode('', array_map(static fn ($class, $fact) => implode('', array_map(static fn ($name) => '    ('.rust($class).', '.rust($name)."),\n", $fact['accessors'])), array_keys($facts), $facts))."];\n");
file_put_contents("$output/facts.json", json_encode(['models' => $facts, 'test_case' => $setup, 'around' => $around], JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES)."\n");
