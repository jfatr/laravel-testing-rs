<?php
declare(strict_types=1);

// Writes factories.rs for tests that run against the application in Rust (unit/backend.rs):
// what each Eloquent model needs to insert a row (table, key, timestamps, default attributes),
// each factory's definition and simple states in Rust, the application's backed enums, what its
// mailables, notifications and jobs extend and implement, and its queued listeners.
// The PHP of every column stays next to its Rust. A column whose PHP has no Rust form becomes
// Attr::Php: the factory still works when the test gives that column.
//
//   php factories.php APP_ROOT OUTPUT.rs
//
// It boots the application (no database) to read the models, and parses the factories.

use PhpParser\ConstExprEvaluator;
use PhpParser\Node;
use PhpParser\Node\Expr as E;
use PhpParser\Node\Scalar as S;
use PhpParser\Node\Stmt as T;
use PhpParser\NodeTraverser;
use PhpParser\NodeVisitor\NameResolver;
use PhpParser\ParserFactory;
use PhpParser\PrettyPrinter\Standard;

[$script, $root, $output] = $argv + [null, null, null];
if (!$root || !$output) {
    fwrite(STDERR, "usage: php factories.php APP_ROOT OUTPUT.rs\n");
    exit(2);
}
$root = realpath($root) ?: exit("No application at {$argv[1]}\n");
chdir($root);
putenv('APP_ENV=testing');
$_ENV['APP_ENV'] = $_SERVER['APP_ENV'] = 'testing';
require $root.'/vendor/autoload.php';
$app = require $root.'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();

function rustString(string $value): string
{
    return '"'.addcslashes($value, "\"\\\n\r\t").'"';
}

// PHP's value of a constant expression as the runtime's Value.
function rustValue(mixed $value): ?string
{
    if ($value instanceof BackedEnum) $value = $value->value;
    return match (true) {
        $value === null => 'Null',
        is_bool($value) => 'Bool('.($value ? 'true' : 'false').')',
        is_int($value) => "Int($value)",
        is_float($value) => is_finite($value) ? 'Float('.var_export($value, true).')' : null,
        is_string($value) => 'text('.rustString($value).')',
        is_array($value) => 'parse_json('.rustString(json_encode($value, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR)).'.as_bytes()).unwrap_or(Null)',
        default => null,
    };
}

// Hash::make($plain) as the application's hasher makes it, but the same on every run for bcrypt:
// a new salt each time would change factories.rs, and the test crate would build again.
function stableHash(mixed $plain): string
{
    if (!is_string($plain)) throw new InvalidArgumentException('a string to hash');
    if (config('hashing.driver', 'bcrypt') !== 'bcrypt') return Illuminate\Support\Facades\Hash::make($plain);
    $rounds = (int) config('hashing.bcrypt.rounds', 12);
    $salt = substr(strtr(base64_encode(hash('sha256', $plain, true)), '+', '.'), 0, 22);
    $hash = crypt($plain, sprintf('$2y$%02d$', $rounds).$salt);
    if (strlen($hash) !== 60) return Illuminate\Support\Facades\Hash::make($plain);
    return $hash;
}

function phpComment(Node $node): string
{
    $php = preg_replace('/\s+/', ' ', (new Standard)->prettyPrintExpr($node));
    if (mb_strlen($php) > 140) $php = mb_substr($php, 0, 137).'...';
    return str_replace(['*/', "\n"], ['* /', ' '], $php);
}

final class FactoryTranslator
{
    private ConstExprEvaluator $constants;

    public function __construct()
    {
        $this->constants = new ConstExprEvaluator(function (E $expr) {
            if ($expr instanceof E\ClassConstFetch && $expr->class instanceof Node\Name && $expr->name instanceof Node\Identifier) {
                $class = $expr->class->toString();
                if (in_array(strtolower($class), ['self', 'static', 'parent'], true)) throw new RuntimeException('relative class');
                $value = constant($class.'::'.$expr->name->toString());
                return $value instanceof BackedEnum ? $value->value : $value;
            }
            if ($expr instanceof E\ConstFetch) return constant($expr->name->toString());
            throw new RuntimeException('not constant');
        });
    }

    public function constant(E $expr): mixed
    {
        return $this->constants->evaluateDirectly($expr);
    }

    // A column of a definition: Attr::Value, Attr::Parent or Attr::Php.
    public function column(E $expr): string
    {
        if ($parent = $this->parentFactory($expr)) return 'Attr::Parent('.rustString($parent).')';
        $value = $this->value($expr);
        // The whole PHP: the evaluator of `suite rust` runs an arrow function's.
        return $value === null ? 'Attr::Php('.rustString((new Standard)->prettyPrintExpr($this->withConstants($expr))).')' : "Attr::Value($value)";
    }

    // The PHP with the class constants it reads written as their values: `IssueConsts::TENANT_ID`
    // becomes 'tenant_id', which the evaluator of `suite rust` reads without the class.
    private function withConstants(E $expr): E
    {
        $constants = $this;
        $traverser = new NodeTraverser(new class ($constants) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private FactoryTranslator $constants) {}

            public function leaveNode(Node $node)
            {
                if (!$node instanceof E\ClassConstFetch || !$node->name instanceof Node\Identifier || $node->name->toString() === 'class') return null;
                try {
                    $value = $this->constants->constant($node);
                } catch (Throwable) {
                    return null;
                }
                return is_scalar($value) || $value === null ? PhpParser\BuilderHelpers::normalizeValue($value) : null;
            }
        });
        return $traverser->traverse([clone $expr])[0];
    }

    // Calls of static methods and functions, constants and arrays of them: nothing that reads a
    // variable, makes an object or keeps a closure.
    private function pure(Node $node): bool
    {
        $ok = $node instanceof E\StaticCall || $node instanceof E\FuncCall || $node instanceof E\ClassConstFetch ||
            $node instanceof E\ConstFetch || $node instanceof E\Array_ || $node instanceof Node\ArrayItem ||
            $node instanceof Node\Arg || $node instanceof Node\Name || $node instanceof Node\Identifier ||
            $node instanceof Node\Scalar;
        if (!$ok) return false;
        if (($node instanceof E\StaticCall || $node instanceof E\FuncCall) && !$node->name instanceof Node\Name && !$node->name instanceof Node\Identifier) return false;
        if ($node instanceof E\StaticCall && !$node->class instanceof Node\Name) return false;
        // self::, static:: and parent:: name the factory, which this script is not.
        if ($node instanceof E\StaticCall && in_array(strtolower($node->class->toString()), ['self', 'static', 'parent'], true)) return false;
        foreach ($node->getSubNodeNames() as $name) {
            foreach (is_array($node->$name) ? $node->$name : [$node->$name] as $child) {
                if ($child instanceof Node && !$this->pure($child)) return false;
            }
        }
        return true;
    }

    private function parentFactory(E $expr): ?string
    {
        // fn () => Model::factory()->create()->id, as a definition may defer it.
        if (($expr instanceof E\ArrowFunction || $expr instanceof E\Closure) && !$expr->params) {
            $body = $expr instanceof E\ArrowFunction ? $expr->expr
                : (count($expr->stmts) === 1 && $expr->stmts[0] instanceof T\Return_ ? $expr->stmts[0]->expr : null);
            if ($body instanceof E\PropertyFetch && $body->var instanceof E\MethodCall && $body->var->name instanceof Node\Identifier &&
                $body->var->name->toString() === 'create' && !$body->var->args) {
                // ->create()->id is the parent's key; another property (->email) runs as PHP.
                $class = $this->parentFactory($body->var->var);
                if ($class === null || !$body->name instanceof Node\Identifier) return null;
                try {
                    return $body->name->toString() === (new $class)->getKeyName() ? $class : null;
                } catch (Throwable) {
                    return null;
                }
            }
            return $body instanceof E ? $this->parentFactory($body) : null;
        }
        if ($expr instanceof E\StaticCall && $expr->class instanceof Node\Name && $expr->name instanceof Node\Identifier &&
            $expr->name->toString() === 'factory' && !$expr->args) {
            $class = $expr->class->toString();
            return class_exists($class) ? ltrim($class, '\\') : null;
        }
        return null;
    }

    // Rust of type Value, or null when the PHP has no Rust form here.
    public function value(E $expr): ?string
    {
        try {
            $value = $this->constant($expr);
            if (($rust = rustValue($value)) !== null) return $rust;
        } catch (Throwable) {
        }
        if ($expr instanceof E\Cast\String_) return $this->value($expr->expr);
        // Status::Draft->value
        if ($expr instanceof E\PropertyFetch && $expr->var instanceof E\ClassConstFetch && $expr->name instanceof Node\Identifier && $expr->name->toString() === 'value') {
            try {
                return rustValue($this->constant($expr->var));
            } catch (Throwable) {
                return null;
            }
        }
        if ($expr instanceof E\Array_) {
            $items = [];
            $index = 0;
            foreach ($expr->items as $item) {
                if (!$item || $item->unpack || $item->byRef) return null;
                $value = $this->value($item->value);
                if ($value === null) return null;
                if ($item->key) {
                    $key = $this->value($item->key);
                    if ($key === null) return null;
                } else {
                    $key = 'Int('.$index++.')';
                }
                $items[] = "($key, $value)";
            }
            return 'Array(vec!['.implode(', ', $items).'])';
        }
        // fake()->name(), fake()->unique()->safeEmail(), $this->faker->word
        $unique = false;
        $call = $expr;
        $name = null;
        $args = [];
        if ($call instanceof E\PropertyFetch && $call->name instanceof Node\Identifier) {
            $name = $call->name->toString();
            $base = $call->var;
        } elseif ($call instanceof E\MethodCall && $call->name instanceof Node\Identifier) {
            $name = $call->name->toString();
            $base = $call->var;
        }
        if ($name !== null) {
            if ($base instanceof E\MethodCall && $base->name instanceof Node\Identifier && $base->name->toString() === 'unique' && !$base->args) {
                $unique = true;
                $base = $base->var;
            }
            $isFaker = ($base instanceof E\FuncCall && $base->name instanceof Node\Name && $base->name->toString() === 'fake' && !$base->args) ||
                ($base instanceof E\PropertyFetch && $base->var instanceof E\Variable && $base->var->name === 'this' &&
                    $base->name instanceof Node\Identifier && $base->name->toString() === 'faker');
            // Only Faker's arguments are evaluated here: any other call's run in the application.
            if ($isFaker && $call instanceof E\MethodCall) {
                foreach ($call->args as $arg) {
                    if (!$arg instanceof Node\Arg || $arg->unpack || $arg->name) return null;
                    try {
                        $rust = rustValue($this->constant($arg->value));
                    } catch (Throwable) {
                        $rust = null;
                    }
                    // randomElement(Type::array()): a pure expression gives the same values each time.
                    if ($rust === null && $this->pure($arg->value)) {
                        try {
                            $rust = rustValue(eval('return '.(new Standard)->prettyPrintExpr($arg->value).';'));
                        } catch (Throwable) {
                            $rust = null;
                        }
                    }
                    if ($rust === null) return null;
                    $args[] = $rust;
                }
            }
            if ($isFaker) {
                return 'faker.value('.rustString($name).', &['.implode(', ', $args).'], '.($unique ? 'true' : 'false').')?';
            }
        }
        if ($expr instanceof E\StaticCall && $expr->class instanceof Node\Name && $expr->name instanceof Node\Identifier) {
            $class = ltrim($expr->class->toString(), '\\');
            $method = $expr->name->toString();
            if ($class === 'Illuminate\Support\Str' && $method === 'random' && count($expr->args) === 1) {
                $length = $this->value($expr->args[0]->value);
                return $length === null ? null : "text(&random_text(int_of(&$length)? as usize))";
            }
            if ($class === 'Illuminate\Support\Str' && $method === 'uuid' && !$expr->args) return 'text(&uuid4())';
            if ($class === 'Illuminate\Support\Str' && in_array($method, ['orderedUuid', 'uuid7'], true) && !$expr->args) return 'text(&uuid7())';
            if ($class === 'Illuminate\Support\Str' && in_array($method, ['lower', 'upper'], true) && count($expr->args) === 1) {
                $inner = $this->value($expr->args[0]->value);
                return $inner === null ? null : "text(&string(&$inner)?.to_{$method}case())";
            }
            if (in_array($class, ['Illuminate\Support\Facades\Hash'], true) && $method === 'make' && count($expr->args) === 1) {
                try {
                    return rustValue(stableHash($this->constant($expr->args[0]->value)));
                } catch (Throwable) {
                    return null;
                }
            }
            if (in_array($class, ['Illuminate\Support\Carbon', 'Carbon\Carbon', 'Illuminate\Support\Facades\Date'], true) && $method === 'now' && !$expr->args) return 'text(&now())';
        }
        if ($expr instanceof E\FuncCall && $expr->name instanceof Node\Name) {
            $function = strtolower($expr->name->toString());
            $inner = count($expr->args) === 1 && $expr->args[0] instanceof Node\Arg ? $this->value($expr->args[0]->value) : null;
            if ($function === 'now' && !$expr->args) return 'text(&now())';
            if ($function === 'bcrypt' && count($expr->args) === 1) {
                try {
                    return rustValue(stableHash($this->constant($expr->args[0]->value)));
                } catch (Throwable) {
                    return null;
                }
            }
            if ($inner !== null) {
                return match ($function) {
                    'strtoupper' => "text(&string(&$inner)?.to_uppercase())",
                    'strtolower' => "text(&string(&$inner)?.to_lowercase())",
                    'ucfirst' => "ucfirst(&$inner)?",
                    'trim' => "text(string(&$inner)?.trim())",
                    default => null,
                };
            }
        }
        if ($expr instanceof E\BinaryOp\Concat) {
            $left = $this->value($expr->left);
            $right = $this->value($expr->right);
            if ($left !== null && $right !== null) return "text(&(string(&$left)? + &string(&$right)?))";
        }
        return null;
    }
}

function definitionArray(?T\ClassMethod $method): ?E\Array_
{
    if (!$method || !$method->stmts) return null;
    foreach ($method->stmts as $stmt) {
        if ($stmt instanceof T\Return_ && $stmt->expr instanceof E\Array_) return $stmt->expr;
    }
    return null;
}

// `return $this->state([...])` or `$this->state(fn (array $attributes) => [...])`.
function stateArray(T\ClassMethod $method): ?E\Array_
{
    if (!$method->stmts || count($method->stmts) !== 1 || !$method->stmts[0] instanceof T\Return_) return null;
    $call = $method->stmts[0]->expr;
    if (!$call instanceof E\MethodCall || !$call->name instanceof Node\Identifier || $call->name->toString() !== 'state' ||
        !$call->var instanceof E\Variable || $call->var->name !== 'this' || count($call->args) !== 1) return null;
    $value = $call->args[0]->value;
    if ($value instanceof E\Array_) return $value;
    if ($value instanceof E\ArrowFunction && $value->expr instanceof E\Array_) return $value->expr;
    if ($value instanceof E\Closure && count($value->stmts) === 1 && $value->stmts[0] instanceof T\Return_ && $value->stmts[0]->expr instanceof E\Array_) {
        return $value->stmts[0]->expr;
    }
    return null;
}

function rustColumns(FactoryTranslator $translator, E\Array_ $array, string $indent): ?string
{
    $lines = [];
    foreach ($array->items as $item) {
        if (!$item || $item->unpack || !$item->key) return null;
        try {
            $column = $translator->constant($item->key);
        } catch (Throwable) {
            return null;
        }
        if (!is_string($column)) return null;
        $lines[] = "$indent// ".phpComment($item->key).' => '.phpComment($item->value);
        $lines[] = "$indent(".rustString($column).', '.$translator->column($item->value).'),';
    }
    return implode("\n", $lines);
}

function rustIdent(string $class): string
{
    return strtolower(preg_replace('/(?<=[a-z0-9])(?=[A-Z])/', '_', str_replace('\\', '_', $class)));
}

$parser = (new ParserFactory)->createForHostVersion();
$translator = new FactoryTranslator;

// The factories, by the model they make.
$factories = [];
$directory = $root.'/database/factories';
if (is_dir($directory)) {
    $files = iterator_to_array(new RecursiveIteratorIterator(new RecursiveDirectoryIterator($directory, FilesystemIterator::SKIP_DOTS)), false);
    // In order of path, so that the choice below is the same on every machine.
    usort($files, fn ($a, $b) => strcmp($a->getPathname(), $b->getPathname()));
    $candidates = [];
    foreach ($files as $file) {
        if (!str_ends_with($file->getFilename(), 'Factory.php')) continue;
        $ast = $parser->parse(file_get_contents($file->getPathname()));
        $traverser = new NodeTraverser(new NameResolver);
        $ast = $traverser->traverse($ast);
        foreach ((new PhpParser\NodeFinder)->findInstanceOf($ast, T\Class_::class) as $class) {
            if (!$class->namespacedName || $class->isAbstract()) continue;
            $name = $class->namespacedName->toString();
            try {
                $model = ltrim($name::new()->modelName(), '\\');
            } catch (Throwable) {
                continue;
            }
            $candidates[$model][] = [$name, substr($file->getPathname(), strlen($root) + 1), $class];
        }
    }
    // Several factories of one model: the one Model::factory() resolves, else the first by path.
    foreach ($candidates as $model => $found) {
        $chosen = $found[0];
        if (count($found) > 1) {
            try {
                $resolved = get_class($model::factory());
                foreach ($found as $candidate) {
                    if ($candidate[0] === $resolved) $chosen = $candidate;
                }
            } catch (Throwable) {
            }
        }
        $factories[$model] = $chosen;
    }
}

// The models: every Eloquent model of app/, the factories' models and Sanctum's tokens.
$classes = array_keys($factories);
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root.'/app', FilesystemIterator::SKIP_DOTS)) as $file) {
    if ($file->getExtension() !== 'php') continue;
    $source = file_get_contents($file->getPathname());
    if (!preg_match('/^namespace\s+([^;]+);/m', $source, $namespace) ||
        !preg_match('/^(?:final\s+|abstract\s+|readonly\s+)*(class|enum)\s+(\w+)/m', $source, $declared)) continue;
    $classes[] = $namespace[1].'\\'.$declared[2];
}
if (class_exists(Laravel\Sanctum\Sanctum::class)) $classes[] = ltrim(Laravel\Sanctum\Sanctum::$personalAccessTokenModel, '\\');
$classes = array_values(array_unique($classes));
sort($classes);

$models = [];
$enums = [];
$ancestors = [];
foreach ($classes as $class) {
    try {
        if (enum_exists($class)) {
            if (is_subclass_of($class, BackedEnum::class)) {
                foreach ($class::cases() as $case) $enums[] = [$class, $case->name, json_encode($case->value, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES)];
            }
            continue;
        }
        // What a mailable, a notification or a job is an instance of, as Mail::fake() and Queue::fake() ask.
        if (class_exists($class) && !(new ReflectionClass($class))->isAbstract() &&
            (is_subclass_of($class, Illuminate\Contracts\Mail\Mailable::class) || is_subclass_of($class, Illuminate\Notifications\Notification::class) ||
                is_subclass_of($class, Illuminate\Contracts\Queue\ShouldQueue::class) ||
                in_array(Illuminate\Foundation\Bus\Dispatchable::class, class_uses_recursive($class), true))) {
            $ancestors[$class] = [...array_values(class_parents($class)), ...array_values(class_implements($class))];
        }
        // The public constants a class declares (TaskEvent::NOTE), whose values JSON keeps.
        if (class_exists($class) || interface_exists($class)) {
            foreach ((new ReflectionClass($class))->getReflectionConstants(ReflectionClassConstant::IS_PUBLIC) as $constant) {
                if ($constant->getDeclaringClass()->getName() !== $class) continue;
                $value = $constant->getValue();
                if (!is_scalar($value) && $value !== null && !(is_array($value) && array_filter($value, fn ($item) => !is_scalar($item) && $item !== null) === [])) continue;
                $enums[] = [$class, $constant->getName(), json_encode($value, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION)];
            }
        }
        if (!class_exists($class) || !is_subclass_of($class, Illuminate\Database\Eloquent\Model::class) || (new ReflectionClass($class))->isAbstract()) continue;
        $model = new $class;
    } catch (Throwable) {
        continue;
    }
    $traits = class_uses_recursive($class);
    $keyType = match (true) {
        isset($traits[Illuminate\Database\Eloquent\Concerns\HasUuids::class]) || isset($traits['Illuminate\Database\Eloquent\Concerns\HasVersion7Uuids']) => 'uuid',
        isset($traits[Illuminate\Database\Eloquent\Concerns\HasUlids::class]) => 'ulid',
        $model->getIncrementing() => 'int',
        default => 'string',
    };
    $defaults = [];
    foreach ($model->getAttributes() as $column => $value) {
        $defaults[] = '('.rustString($column).', '.rustString(($json = json_encode($value instanceof BackedEnum ? $value->value : $value, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES)) === false ? 'null' : $json).')';
    }
    // The belongsToMany relations, for ->relation()->attach(): methods that declare the return type.
    $relations = [];
    $children = [];
    $parents = [];
    foreach ((new ReflectionClass($class))->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
        $type = $method->getReturnType();
        if ($method->isStatic() || $method->getNumberOfRequiredParameters() > 0 || !$type instanceof ReflectionNamedType) continue;
        $hasMany = is_a($type->getName(), Illuminate\Database\Eloquent\Relations\HasOneOrMany::class, true);
        $belongsTo = is_a($type->getName(), Illuminate\Database\Eloquent\Relations\BelongsTo::class, true);
        if (!$hasMany && !$belongsTo && !is_a($type->getName(), Illuminate\Database\Eloquent\Relations\BelongsToMany::class, true)) continue;
        try {
            $relation = $model->{$method->getName()}();
        } catch (Throwable) {
            continue;
        }
        // belongsTo, for ->relation()->associate(): name, related model, foreign key, owner key.
        if ($relation instanceof Illuminate\Database\Eloquent\Relations\BelongsTo && !$relation instanceof Illuminate\Database\Eloquent\Relations\MorphTo) {
            $parents[] = '('.implode(', ', array_map(rustString(...), [
                $method->getName(), $relation->getRelated()::class, $relation->getForeignKeyName(), $relation->getOwnerKeyName(),
            ])).')';
            continue;
        }
        if ($relation instanceof Illuminate\Database\Eloquent\Relations\HasOneOrMany && !$relation instanceof Illuminate\Database\Eloquent\Relations\MorphOneOrMany) {
            $children[] = '('.implode(', ', array_map(rustString(...), [
                $method->getName(), $relation->getRelated()::class, $relation->getForeignKeyName(), $relation->getLocalKeyName(),
            ])).')';
            continue;
        }
        if (!$relation instanceof Illuminate\Database\Eloquent\Relations\BelongsToMany || $relation instanceof Illuminate\Database\Eloquent\Relations\MorphToMany) continue;
        $relations[] = '('.implode(', ', array_map(rustString(...), [
            $method->getName(), $relation->getTable(), $relation->getForeignPivotKeyName(), $relation->getRelatedPivotKeyName(),
            $relation->getParentKeyName(), $relation->getRelatedKeyName(), $relation->createdAt() ?? '', $relation->updatedAt() ?? '',
        ])).', '.(in_array($relation->createdAt(), $relation->getPivotColumns(), true) ? 'true' : 'false').')';
    }
    $models[$class] = [
        'relations' => $relations,
        'children' => $children,
        'parents' => $parents,
        // Columns whose cast is PHP: `encrypted` (and `encrypted:array`...), which the evaluator
        // does with the tests' key, and the cast classes of the application (CastsAttributes,
        // Castable), which a helper `Class::set` / `Class::get` does.
        // A cast that only sets (CastsInboundAttributes) is marked `inbound:`: reading gives the stored value.
        'php_casts' => array_map(fn ($cast) => class_exists($base = explode(':', $cast)[0]) &&
            is_subclass_of($base, Illuminate\Contracts\Database\Eloquent\CastsInboundAttributes::class) &&
            !is_subclass_of($base, Illuminate\Contracts\Database\Eloquent\CastsAttributes::class) ? "inbound:$cast" : $cast,
        array_filter($model->getCasts(), fn ($cast) => is_string($cast) && (
            str_starts_with($cast, 'encrypted') || (class_exists($base = explode(':', $cast)[0]) && (
                is_subclass_of($base, Illuminate\Contracts\Database\Eloquent\CastsAttributes::class) ||
                is_subclass_of($base, Illuminate\Contracts\Database\Eloquent\CastsInboundAttributes::class) ||
                is_subclass_of($base, Illuminate\Contracts\Database\Eloquent\Castable::class)
            ))
        ))),
        // The listeners of the model's events that are the application's code (its observers and
        // the closures of its models), and its global scopes: the evaluator runs none of them.
        'events' => modelListeners($class, $root),
        'scopes' => array_values(array_filter(array_keys($model->getGlobalScopes()), fn ($scope) =>
            !str_contains($scope, '\\') || str_starts_with($scope, 'App\\') || $scope === Illuminate\Database\Eloquent\SoftDeletingScope::class)),
        'table' => $model->getTable(),
        // A model without a primary key (a pivot, a log table) has none: "" in Rust.
        'key' => $model->getKeyName() ?? '',
        // The column that a URL has, or null for a model that writes it another way.
        'route_key' => (new ReflectionMethod($model,'getRouteKey'))->getDeclaringClass()->getName()===Illuminate\Database\Eloquent\Model::class
            ? $model->getRouteKeyName() : null,
        'key_type' => $keyType,
        'created_at' => $model->usesTimestamps() ? $model->getCreatedAtColumn() : null,
        'updated_at' => $model->usesTimestamps() ? $model->getUpdatedAtColumn() : null,
        'defaults' => $defaults,
    ];
}

$rust = "// Generated by `cargo laravel-test suite rust` from the application's models and factories.\n".
    "// Each column keeps its PHP above it. Attr::Php is PHP with no Rust form yet: give that column.\n".
    "#[allow(unused_imports, unused_variables, clippy::all)]\npub mod factories {\nuse crate::*;\nuse crate::rust_backend::*;\n\n";
$functions = '';
$entries = '';
foreach ($models as $class => $info) {
    $factory = 'None';
    $states = [];
    if (isset($factories[$class])) {
        [$factoryClass, $path, $node] = $factories[$class];
        $ident = rustIdent($class);
        $definition = definitionArray($node->getMethod('definition'));
        $columns = $definition ? rustColumns($translator, $definition, '        ') : null;
        if ($columns !== null) {
            $functions .= "// $factoryClass::definition() ($path)\nfn {$ident}_definition(faker: &mut Faker) -> Result<Vec<(&'static str, Attr)>> {\n    Ok(vec![\n$columns\n    ])\n}\n\n";
            $factory = "Some({$ident}_definition)";
        } else {
            // Its factory()->create() needs PHP, rather than a model without the definition.
            $functions .= "// $factoryClass::definition() ($path) has no Rust form: its tests need PHP.\nfn {$ident}_definition(_: &mut Faker) -> Result<Vec<(&'static str, Attr)>> {\n    Err(".rustString("needs PHP ($factoryClass::definition() has no Rust form)").".into())\n}\n\n";
            $factory = "Some({$ident}_definition)";
        }
        foreach ($node->getMethods() as $method) {
            $name = $method->name->toString();
            if ($name === 'definition' || !$method->isPublic() || $method->isStatic() || !($array = stateArray($method))) continue;
            $stateColumns = rustColumns($translator, $array, '        ');
            $function = $ident.'_'.rustIdent($name);
            if ($stateColumns === null) {
                $functions .= "// $factoryClass::$name() has no Rust form: its tests need PHP.\nfn $function(_: &mut Faker) -> Result<Vec<(&'static str, Attr)>> {\n    Err(".rustString("needs PHP ($factoryClass::$name() has no Rust form)").".into())\n}\n\n";
                $states[] = '('.rustString($name).", $function)";
                continue;
            }
            $functions .= "// $factoryClass::$name()\nfn $function(faker: &mut Faker) -> Result<Vec<(&'static str, Attr)>> {\n    Ok(vec![\n$stateColumns\n    ])\n}\n\n";
            $states[] = '('.rustString($name).", $function)";
        }
    }
    $optional = fn (?string $value) => $value === null ? 'None' : 'Some('.rustString($value).')';
    $entries .= "    ModelInfo {\n        class: ".rustString($class).",\n        table: ".rustString($info['table']).",\n        key: ".rustString($info['key']).
        ",\n        route_key: ".$optional($info['route_key']).",\n        key_type: ".rustString($info['key_type']).",\n        created_at: ".$optional($info['created_at']).",\n        updated_at: ".$optional($info['updated_at']).
        ",\n        defaults: &[".implode(', ', $info['defaults'])."],\n        relations: &[".implode(', ', $info['relations'] ?? [])."],\n        children: &[".implode(', ', $info['children'] ?? [])."],\n        parents: &[".implode(', ', $info['parents'] ?? [])."],\n        events: &[".implode(', ', array_map(fn ($listener) => '('.rustString($listener[0]).', '.rustString($listener[1]).')', $info['events'] ?? []))."],\n        scopes: &[".implode(', ', array_map(rustString(...), $info['scopes'] ?? []))."],\n        php_casts: &[".implode(', ', array_map(fn ($column, $cast) => '('.rustString($column).', '.rustString($cast).')', array_keys($info['php_casts'] ?? []), $info['php_casts'] ?? []))."],\n        factory: $factory,\n        states: &[".implode(', ', $states)."],\n    },\n";
}
$rust .= "pub static MODELS: &[ModelInfo] = &[\n$entries];\n\n";
$tokens = class_exists(Laravel\Sanctum\Sanctum::class) ? ltrim(Laravel\Sanctum\Sanctum::$personalAccessTokenModel, '\\') : 'Laravel\\Sanctum\\PersonalAccessToken';
$rust .= "/// The model of Sanctum's personal access tokens, for actingAs.\npub static TOKEN_MODEL: &str = ".rustString($tokens).";\n\n";
$rust .= "/// The application's backed enums and public class constants: class, name and value as JSON.\npub static ENUMS: &[(&str, &str, &str)] = &[\n";
foreach ($enums as [$class, $case, $value]) $rust .= '    ('.rustString($class).', '.rustString($case).', '.rustString($value)."),\n";
$rust .= "];\n\n/// The application's mailables, notifications and jobs: each class, with its parents and interfaces.\npub static ANCESTORS: &[(&str, &[&str])] = &[\n";
foreach ($ancestors as $class => $of) $rust .= '    ('.rustString($class).', &['.implode(', ', array_map(rustString(...), $of))."]),\n";
// After the models, whose observers listen once they boot.
$rust .= "];\n\n/// The listeners that the application queues, which Queue::fake() has as CallQueuedListener.\npub static QUEUED_LISTENERS: &[&str] = &[\n";
foreach (queuedListeners() as $class) $rust .= '    '.rustString($class).",\n";
$rust .= "];\n\n$functions}\n";
file_put_contents($output, $rust);
fwrite(STDOUT, sprintf("Wrote %d models, %d factories and %d enum cases and constants to %s\n", count($models), count(array_intersect_key($factories, $models)), count($enums), $output));

/** @return array{array<string, list<mixed>>, array<string, list<mixed>>} the listeners of each event, and of each pattern. */
function rawListeners(): array
{
    $dispatcher = app('events');
    // Listeners of a pattern, `eloquent.creating: *`, which the dispatcher keeps apart.
    $wildcards = [];
    if ($dispatcher instanceof Illuminate\Events\Dispatcher && property_exists($dispatcher, 'wildcards')) {
        $wildcards = (fn () => $this->wildcards)->call($dispatcher);
    }
    return [$dispatcher->getRawListeners(), $wildcards];
}

/** A listener that isn't a closure: its class, with its method if it has one (`Class@method`). */
function listenerName(mixed $listener): string
{
    if (is_string($listener)) return $listener;
    return is_array($listener) ? (is_object($listener[0]) ? get_class($listener[0]) : $listener[0]).'@'.$listener[1] : get_debug_type($listener);
}

/** @return list<string> the classes of the listeners that go to the queue. */
function queuedListeners(): array
{
    $classes = [];
    foreach (rawListeners() as $listenersOf) {
        foreach ($listenersOf as $listeners) {
            foreach ($listeners as $listener) {
                if ($listener instanceof Closure) continue;
                $class = explode('@', listenerName($listener))[0];
                if (is_subclass_of($class, Illuminate\Contracts\Queue\ShouldQueue::class)) $classes[$class] = true;
            }
        }
    }
    ksort($classes);
    return array_keys($classes);
}

/** @return list<array{string, string}> the model's events with a listener of the application: event, where. */
function modelListeners(string $class, string $root): array
{
    $events = ['creating', 'created', 'updating', 'updated', 'saving', 'saved', 'deleting', 'deleted', 'restoring', 'restored', 'forceDeleting', 'forceDeleted'];
    [$listeners, $wildcards] = rawListeners();
    $out = [];
    foreach ($events as $event) {
        $eventName = "eloquent.$event: $class";
        $matching = $listeners[$eventName] ?? [];
        foreach ($wildcards as $pattern => $patternListeners) {
            if (Illuminate\Support\Str::is($pattern, $eventName)) array_push($matching, ...$patternListeners);
        }
        foreach ($matching as $listener) {
            if ($listener instanceof Closure) {
                $function = new ReflectionFunction($listener);
                $file = (string) $function->getFileName();
                if (!str_starts_with($file, $root.'/app/')) continue;
                $where = substr($file, strlen($root) + 1).':'.$function->getStartLine();
            } else {
                $name = listenerName($listener);
                if (!str_starts_with($name, 'App\\')) continue;
                $where = $name;
            }
            $out[] = [$event, $where];
        }
    }
    return $out;
}
