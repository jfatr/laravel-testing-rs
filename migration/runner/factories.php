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
use PhpParser\NodeVisitor;
use PhpParser\NodeVisitor\NameResolver;
use PhpParser\ParserFactory;
use PhpParser\PrettyPrinter\Standard;

[$script, $root, $output] = $argv + [null, null, null];
if (!$root || !$output) {
    fwrite(STDERR, "usage: php factories.php APP_ROOT OUTPUT.rs\n");
    exit(2);
}
$root = realpath($root);
if (!$root) {
    fwrite(STDERR, "No application at {$argv[1]}\n");
    exit(2);
}
chdir($root);
putenv('APP_ENV=testing');
$_ENV['APP_ENV'] = $_SERVER['APP_ENV'] = 'testing';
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
require __DIR__.'/steady.php';
if ($boot = (string) getenv('LARAVEL_TEST_BOOT')) {
    TenantTables::before();
    (static function () use ($boot, $app): void { require $boot; })();
}

function rustString(string $value): string
{
    // PHP with bytes that no Rust text has: a step that reads it finds an unknown function, and needs PHP.
    if (!mb_check_encoding($value, 'UTF-8')) $value = 'textThatIsNotUtf8()';
    // Rust compiles no text with the marks that change the direction of a line.
    return '"'.preg_replace_callback('/[\x{202A}-\x{202E}\x{2066}-\x{2069}]/u', static fn (array $mark) => sprintf('\u{%x}', mb_ord($mark[0], 'UTF-8')), addcslashes($value, "\"\\\n\r\t")).'"';
}

/** What a data class has when its fromArray() is all that the package doesn't do for it. */
const OWN_FROM_ARRAY = 'a fromArray() of its own';
const PLAIN_JSON = JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION;
/** The writes of Eloquent that a model may do in its own way. */
const OVERRIDDEN = ['save', 'update', 'delete'];

/** @return iterable<SplFileInfo> the PHP files of a folder and of those inside it. */
function phpFiles(string $directory): iterable
{
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($directory, FilesystemIterator::SKIP_DOTS)) as $file) {
        if ($file->getExtension() === 'php') yield $file;
    }
}

/** A file of the application, which several of the scans read. */
function contents(SplFileInfo $file): string
{
    static $read = [];
    return $read[$file->getPathname()] ??= (string) file_get_contents($file->getPathname());
}

/** Whether the class of a call or a property is written `self` or `static`. */
function isSelf(Node $class): bool
{
    return $class instanceof Node\Name && in_array(strtolower($class->toString()), ['self', 'static'], true);
}

/** Whether it is written `parent`. */
function isParent(Node $class): bool
{
    return $class instanceof Node\Name && strtolower($class->toString()) === 'parent';
}

/** What PHP has of a function in its file. */
function sourceOf(ReflectionFunctionAbstract $function): string
{
    return implode('', array_slice((array) file((string) $function->getFileName()), $function->getStartLine() - 1, $function->getEndLine() - $function->getStartLine() + 1));
}

/** A tuple of texts: a row of a table of factories.rs, or a part of one. */
function rustTuple(string ...$values): string
{
    return '('.implode(', ', array_map(rustString(...), $values)).')';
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
        is_string($value) => mb_check_encoding($value, 'UTF-8') ? 'text('.rustString($value).')' : null,
        is_array($value) => 'parse_json('.rustString(json_encode($value, PLAIN_JSON | JSON_THROW_ON_ERROR)).'.as_bytes()).unwrap_or(Null)',
        default => null,
    };
}

// Hash::make($plain) as the application's hasher makes it, but the same on every run for bcrypt:
// a new salt each time would change factories.rs, and the test crate would build again.
function stableHash(mixed $plain): string
{
    if (!is_string($plain)) throw new InvalidArgumentException('a string to hash');
    if (config('hashing.driver', 'bcrypt') !== 'bcrypt') return Illuminate\Support\Facades\Hash::make($plain);
    // Most factories hash the same password, and each hash takes as long as the application asks for.
    static $known = [];
    if (isset($known[$plain])) return $known[$plain];
    $rounds = (int) config('hashing.bcrypt.rounds', 12);
    $salt = substr(strtr(base64_encode(hash('sha256', $plain, true)), '+', '.'), 0, 22);
    $hash = crypt($plain, sprintf('$2y$%02d$', $rounds).$salt);
    if (strlen($hash) !== 60) return Illuminate\Support\Facades\Hash::make($plain);
    return $known[$plain] = $hash;
}

/** Whether a value is null, a number, a text, or arrays of them, which JSON has: what the evaluator has without PHP's classes. */
function plainValue(mixed $value): bool
{
    if (is_string($value)) return mb_check_encoding($value, 'UTF-8');
    if (is_float($value)) return is_finite($value);
    if (!is_array($value)) return $value === null || is_scalar($value);
    if (!mb_check_encoding(implode(array_keys($value)), 'UTF-8')) return false;
    foreach ($value as $item) if (!plainValue($item)) return false;
    return true;
}

function phpComment(Node $node): string
{
    $php = preg_replace('/\s+/', ' ', (new Standard)->prettyPrintExpr($node));
    if (mb_strlen($php) > 140) $php = mb_substr($php, 0, 137).'...';
    return str_replace(['*/', "\n"], ['* /', ' '], preg_replace('/[\x{202A}-\x{202E}\x{2066}-\x{2069}]/u', '', $php) ?? $php);
}

/**
 * What the text of each file gives by itself, kept by its content from one run to the next. What it means in the
 * application (a class, a constant, a table) is never here: that is asked again in every run.
 */
final class Kept
{
    /** @var array<string, mixed> */
    private array $before = [];
    /** @var array<string, mixed> only what this run asked for, so that what is gone goes from the file too */
    private array $now = [];
    /** @var array<string, string> */
    private array $contents = [];
    /** @var array<string, string> */
    private array $inherited = [];
    private string $version;

    public function __construct(private string $file)
    {
        $parser = Composer\InstalledVersions::isInstalled('nikic/php-parser') ? Composer\InstalledVersions::getVersion('nikic/php-parser').Composer\InstalledVersions::getReference('nikic/php-parser') : '';
        $this->version = hash('sha256', PHP_VERSION.$parser.hash_file('sha256', __FILE__));
        [$version, $sum, $kept] = explode("\n", (string) @file_get_contents($file), 3) + ['', '', ''];
        if ($version === $this->version && $sum === hash('sha256', $kept)) $this->before = unserialize($kept);
    }

    /** What $read gives of a file, whose answer comes from its text alone. */
    public function of(string $what, string $file, Closure $read): mixed
    {
        $key = $what.' '.$this->content($file);
        if (!array_key_exists($key, $this->now)) $this->now[$key] = array_key_exists($key, $this->before) ? $this->before[$key] : $read();
        return $this->now[$key];
    }

    /**
     * The PHP that $write gives of a method of $class. It has the values of the constants that the method reads, of any
     * class: it is kept with them, and written again when one of them has another value. Who declares the parent's method
     * is of the classes and traits that $class has.
     */
    public function method(string $what, ReflectionMethod $method, string $class, FactoryTranslator $translator, Closure $write): ?string
    {
        $key = implode(' ', [$what, $this->content((string) $method->getFileName()), $class, $method->name, $method->getEndLine(), $method->isStatic() ? 'static' : '', $this->inherited($class)]);
        $kept = $this->before[$key] ?? null;
        $this->now[$key] = $kept && $translator->stillReads($kept[1]) ? $kept : $translator->reading($write);
        return $this->now[$key][0];
    }

    private function inherited(string $class): string
    {
        return $this->inherited[$class] ??= hash('sha256', implode(' ', array_map(
            fn (string $one): string => $one.(($file = (new ReflectionClass($one))->getFileName()) ? $this->content($file) : ''),
            [...array_values(class_parents($class) ?: []), ...array_values(class_uses_recursive($class))],
        )));
    }

    private function content(string $file): string
    {
        return $this->contents[$file] ??= hash_file('sha256', $file);
    }

    /** It only saves time: a run that can't write it reads everything the next time. */
    public function save(): void
    {
        $kept = serialize($this->now);
        $new = $this->file.'.'.getmypid();
        if (@file_put_contents($new, $this->version."\n".hash('sha256', $kept)."\n".$kept) === false || !@rename($new, $this->file)) @unlink($new);
    }
}

final class FactoryTranslator
{
    private ConstExprEvaluator $constants;
    /** @var array<string, array{string, string, string}> the constants that written() was asked for: class, name and what it said */
    private array $read = [];

    /** The factory whose columns and states are read now, which its `self::` names. */
    public ?string $factory = null;

    public function __construct()
    {
        $this->constants = new ConstExprEvaluator(function (E $expr) {
            if ($expr instanceof E\ClassConstFetch && $expr->class instanceof Node\Name && $expr->name instanceof Node\Identifier) {
                $class = $expr->class->toString();
                $isOwn = $this->factory !== null && isSelf($expr->class);
                if (!$isOwn && in_array(strtolower($class), ['self', 'static', 'parent'], true)) throw new RuntimeException('relative class');
                // Also one that only the factory reads.
                $value = $isOwn ? (new ReflectionClassConstant($this->factory, $expr->name->toString()))->getValue() : constant($class.'::'.$expr->name->toString());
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

    // The function of a state with arguments: `function ($order) { return ['order_id' => $order->id]; }`.
    public function stateFunction(T\ClassMethod $method, E\Array_ $columns): ?string
    {
        $params = [];
        foreach ($method->params as $param) {
            if ($param->byRef || !$param->var instanceof E\Variable || !is_string($param->var->name)) return null;
            $default = $param->default ? ' = '.(new Standard)->prettyPrintExpr($this->withConstants($param->default)) : '';
            $params[] = ($param->variadic ? '...' : '').'$'.$param->var->name.$default;
        }
        return 'fn ('.implode(', ', $params).') => '.(new Standard)->prettyPrintExpr($this->withConstants($columns));
    }

    /**
     * A method that the evaluator runs, as a function whose first argument is its object: `$this->x()` of a factory
     * is `$factory->x()`. Null for one whose statements read another thing of the object.
     *
     * @param list<Node\Stmt> $stmts
     * @param list<Node\Param> $params
     * @param ?string $keeps the class whose static properties the evaluator keeps for each case, and whose constants it reads
     * @param ?string $declares the class that has the method, when it is a parent of that one
     */
    public function portable(string $self, array $params, array $stmts, ?string $class = null, bool $static = false, ?string $keeps = null, ?string $declares = null): ?string
    {
        $constants = $this;
        $visitor = new class ($self, $constants, $class, $keeps, $declares ?? $keeps) extends PhpParser\NodeVisitorAbstract {
            public bool $whole = true;

            public function __construct(private string $self, private FactoryTranslator $constants, private ?string $class, private ?string $keeps, private ?string $declares) {}

            public function enterNode(Node $node)
            {
                // `parent::attributesToArray()` of a model, or of its trait, is Eloquent's when the model has none of its own.
                if ($this->self === 'model' && $this->class !== null && $node instanceof E\StaticCall && isParent($node->class) && $node->name instanceof Node\Identifier &&
                    method_exists($this->class, $node->name->toString()) && str_starts_with((new ReflectionMethod($this->class, $node->name->toString()))->getDeclaringClass()->getName(), 'Illuminate\\')) {
                    return new E\MethodCall(new E\Variable($this->self), $node->name, $node->args);
                }
                // `parent::save()` in the model's own `save()` is Eloquent's, which the evaluator has by a name of its own.
                if ($this->self === 'model' && $this->class !== null && $node instanceof E\StaticCall && isParent($node->class) && $node->name instanceof Node\Identifier &&
                    in_array($node->name->toString(), OVERRIDDEN, true) && str_starts_with((new ReflectionMethod(get_parent_class($this->class), $node->name->toString()))->getDeclaringClass()->getName(), 'Illuminate\\')) {
                    return new E\MethodCall(new E\Variable($this->self), new Node\Identifier('parent_'.$node->name->toString()), $node->args);
                }
                // parent::create() of a factory is Laravel's, which the evaluator has by a name of its own.
                return $this->self === 'factory' && $node instanceof E\StaticCall && isParent($node->class) && $node->name instanceof Node\Identifier && $node->name->toString() === 'create'
                    ? new E\MethodCall(new E\Variable($this->self), new Node\Identifier('parent_create'), $node->args) : null;
            }

            public function leaveNode(Node $node)
            {
                // The evaluator reads the code, not what is said of it.
                if ($node->getComments()) $node->setAttribute('comments', []);
                if ($node instanceof E\PropertyFetch && $node->var instanceof E\Variable && $node->var->name === $this->self && $node->name instanceof Node\Identifier && $node->name->toString() === 'faker') {
                    return new E\FuncCall(new Node\Name('fake'));
                }
                // A text cannot begin a part with the static call that takes the place of `$this` in an enum: "{$this->name}".
                if ($node instanceof Node\Scalar\InterpolatedString && $this->class !== null && enum_exists($this->class)) {
                    return array_reduce($node->parts, static fn (E $text, Node $part) => new E\BinaryOp\Concat($text, $part instanceof E ? $part : new Node\Scalar\String_($part->value)), new Node\Scalar\String_(''));
                }
                // A case is its value for the evaluator: what an enum asks of itself says of which enum it is.
                if (($node instanceof E\MethodCall || $node instanceof E\PropertyFetch && $node->name instanceof Node\Identifier && $node->name->toString() !== 'value') &&
                    $node->var instanceof E\Variable && $node->var->name === $this->self && $this->class !== null && enum_exists($this->class)) {
                    $node->var = new E\StaticCall(new Node\Name\FullyQualified($this->class), new Node\Identifier('from'), [new Node\Arg($node->var)]);
                    return $node;
                }
                // `__DIR__` and `__FILE__`, in the application that runs the code.
                if (($node instanceof Node\Scalar\MagicConst\Dir || $node instanceof Node\Scalar\MagicConst\File) && str_starts_with((string) $node->getAttribute('file'), base_path().'/')) {
                    $file = substr($node->getAttribute('file'), strlen(base_path()) + 1);
                    $place = $node instanceof Node\Scalar\MagicConst\File ? $file : dirname($file);
                    return new E\FuncCall(new Node\Name('base_path'), $place === '.' ? [] : [new Node\Arg(new Node\Scalar\String_($place))]);
                }
                if ($node instanceof E\Variable && $node->name === 'this') return new E\Variable($this->self);
                if ($node instanceof E\StaticCall && isSelf($node->class)) {
                    return $this->class === null ? new E\MethodCall(new E\Variable($this->self), $node->name, $node->args)
                        : new E\StaticCall(new Node\Name\FullyQualified($this->class), $node->name, $node->args);
                }
                if ($this->class !== null && $node instanceof E\New_ && isSelf($node->class))
                    $node->class = new Node\Name\FullyQualified($this->class);
                if ($this->keeps !== null && $node instanceof E\StaticPropertyFetch && $node->name instanceof Node\VarLikeIdentifier && isSelf($node->class)) {
                    // `self` is the class that has the method, and `static` the one of the object.
                    return new E\StaticPropertyFetch(new Node\Name\FullyQualified(strtolower($node->class->toString()) === 'self' ? $this->declares : $this->keeps), $node->name);
                }
                if ($node instanceof E\StaticPropertyFetch && !($this->keeps !== null && $node->class instanceof Node\Name && in_array($node->class->toString(), [$this->keeps, $this->declares], true)) || $node instanceof E\Yield_ ||
                    $node instanceof Node\Name && strtolower($node->toString()) === 'parent') $this->whole = false;
                if (!$node instanceof E\ClassConstFetch) return null;
                $class = $this->class ?? $this->keeps;
                if ($class !== null && isSelf($node->class))
                    $node->class = new Node\Name\FullyQualified($class);
                return $this->constants->written($node);
            }
        };
        $given = $static ? [] : [new Node\Param(new E\Variable($self))];
        foreach ($params as $param) {
            if ($param->byRef) return null;
            $param = clone $param;
            $param->flags = 0;
            $param->attrGroups = [];
            $given[] = $param;
        }
        $function = new E\Closure(['params' => $given, 'stmts' => $stmts]);
        $printed = (new Standard)->prettyPrintExpr((new NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor, $visitor))->traverse([$function])[0]);
        return $visitor->whole ? $printed : null;
    }

    /** What follows the name of a class of the tests, with its own name in place of `self` and `static`. */
    public function classBody(T\Class_ $node, string $class): string
    {
        $visitor = new class ($this, $class, $node->extends?->toString()) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private FactoryTranslator $constants, private string $class, private ?string $parent) {}

            public function leaveNode(Node $node)
            {
                if ($node->getComments()) $node->setAttribute('comments', []);
                if (property_exists($node, 'attrGroups')) $node->attrGroups = [];
                // parent::method() is that of the class it extends, on the same object.
                if ($this->parent !== null && ($node instanceof E\StaticCall || $node instanceof E\ClassConstFetch) && isParent($node->class)) $node->class = new Node\Name\FullyQualified($this->parent);
                // The generator of worksome's request factories.
                if ($node instanceof E\PropertyFetch && $node->var instanceof E\Variable && $node->var->name === 'this' && $node->name instanceof Node\Identifier && $node->name->toString() === 'faker') {
                    return new E\FuncCall(new Node\Name('fake'));
                }
                if (($node instanceof E\New_ || $node instanceof E\StaticCall || $node instanceof E\ClassConstFetch || $node instanceof E\StaticPropertyFetch) &&
                    isSelf($node->class)) $node->class = new Node\Name\FullyQualified($this->class);
                return $node instanceof E\ClassConstFetch ? $this->constants->written($node) : null;
            }
        };
        $node = (new NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor, $visitor))->traverse([$node])[0];
        // An abstract method has no code, and the class of a file that returns one has no name.
        $node->stmts = array_values(array_filter($node->stmts, static fn (Node $member) => !$member instanceof T\ClassMethod || $member->stmts !== null));
        $node->name ??= new Node\Identifier('Returned');
        $source = (new Standard)->prettyPrint([$node]);
        return ltrim((string) preg_replace('/^.*?\bclass\s+\w+/s', '', $source, 1));
    }

    /** @return array{?string, array<string, array{string, string, string}>} what $write gives, and the constants that it read */
    public function reading(Closure $write): array
    {
        $this->read = [];
        return [$write(), $this->read];
    }

    /** @param array<string, array{string, string, string}> $read whether those constants say the same in this run */
    public function stillReads(array $read): bool
    {
        foreach ($read as [$class, $name, $said]) if (serialize(self::constantOf($class, $name)) !== $said) return false;
        return true;
    }

    /** The value of a class constant in place of the constant. */
    public function written(E\ClassConstFetch $node): ?E
    {
        // The class of `$status::Paid` is only known when it runs.
        if (!$node->class instanceof Node\Name || !$node->name instanceof Node\Identifier || $node->name->toString() === 'class') return null;
        [$class, $name] = [$this->factory !== null && isSelf($node->class) ? $this->factory : $node->class->toString(), $node->name->toString()];
        $value = self::constantOf($class, $name);
        $this->read["$class::$name"] = [$class, $name, serialize($value)];
        return $value;
    }

    private static function constantOf(string $class, string $name): ?E
    {
        try {
            // Also one that only its class reads.
            $constant = new ReflectionClassConstant($class, $name);
            // `Module::Dashboard->value`: the evaluator has the cases by their names.
            if ($constant->isEnumCase()) return null;
            $value = $constant->getValue();
        } catch (Throwable) {
            return self::ownConstant($class, $name);
        }
        return plainValue($value) ? PhpParser\BuilderHelpers::normalizeValue($value) : null;
    }

    /** A constant that only its class reads, which no table of the evaluator has. */
    private static function ownConstant(string $class, string $name): ?E
    {
        try {
            $constant = new ReflectionClassConstant($class, $name);
            if ($constant->isPublic()) return null;
            $value = [$constant->getValue()];
            array_walk_recursive($value, static function (mixed &$item): void { if ($item instanceof BackedEnum) $item = $item->value; });
            return PhpParser\BuilderHelpers::normalizeValue($value[0]);
        } catch (Throwable) {
            return null;
        }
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
                return plainValue($value) ? PhpParser\BuilderHelpers::normalizeValue($value) : null;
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

    /** What `static::$status ??= 'draft'` finds the first time, in a list: null when something else sets it or it is no plain value. */
    private function first(E\AssignOp\Coalesce $set): ?array
    {
        $on = $set->var;
        if (!$on->class instanceof Node\Name || !$on->name instanceof Node\VarLikeIdentifier) return null;
        $class = isSelf($on->class) ? $this->factory : $on->class->toString();
        if ($class === null || !property_exists($class, $on->name->toString())) return null;
        $property = new ReflectionProperty($class, $on->name->toString());
        $sets = static fn (Node $node) => ($node instanceof E\Assign || $node instanceof E\AssignRef || $node instanceof E\AssignOp || $node instanceof E\PostInc || $node instanceof E\PreInc || $node instanceof E\PostDec || $node instanceof E\PreDec) &&
            $node->var instanceof E\StaticPropertyFetch && $node->var->name instanceof Node\VarLikeIdentifier && $node->var->name->toString() === $on->name->toString();
        $same = (new Standard)->prettyPrintExpr($set);
        foreach (array_unique([(string) (new ReflectionClass($class))->getFileName(), (string) $property->getDeclaringClass()->getFileName()]) as $file)
            foreach ((new PhpParser\NodeFinder)->find(parsed($file, (new ParserFactory)->createForHostVersion()), $sets) as $one) if ((new Standard)->prettyPrintExpr($one) !== $same) return null;
        $first = $property->getDefaultValue();
        return is_scalar($first) || $first === null ? [$first] : null;
    }

    // Rust of type Value, or null when the PHP has no Rust form here.
    public function value(E $expr): ?string
    {
        try {
            $value = $this->constant($expr);
            if (($rust = rustValue($value)) !== null) return $rust;
        } catch (Throwable) {
        }
        if ($expr instanceof E\Cast\String_) {
            // A mutator of the model may ask for a text, though the column makes one of any value.
            $inner = $this->value($expr->expr);
            return $inner === null || str_starts_with($inner, 'text(') ? $inner : "text(&string(&$inner)?)";
        }
        // static::$password ??= Hash::make('password'): the same value for every row, once it is a plain one.
        if ($expr instanceof E\AssignOp\Coalesce && $expr->var instanceof E\StaticPropertyFetch) {
            $first = $this->first($expr);
            if ($first === null || $first[0] !== null) return $first === null ? null : rustValue($first[0]);
            $value = $this->value($expr->expr);
            return $value !== null && preg_match('/^(?:text|Int|Float|Bool)\((?:"(?:[^"\\\\]|\\\\.)*"|[\w.-]+)\)$/', $value) ? $value : null;
        }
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
            if ($class === 'Illuminate\Support\Str' && $method === 'random' && count($expr->args) === 1 && $expr->args[0] instanceof Node\Arg) {
                $length = $this->value($expr->args[0]->value);
                return $length === null ? null : "text(&random_text(int_of(&$length)? as usize))";
            }
            if ($class === 'Illuminate\Support\Str' && $method === 'uuid' && !$expr->args) return 'text(&uuid4())';
            if ($class === 'Illuminate\Support\Str' && $method === 'uuid7' && !$expr->args) return 'text(&uuid7())';
            if ($class === 'Illuminate\Support\Str' && $method === 'orderedUuid' && !$expr->args) return 'text(&ordered_uuid())';
            if ($class === 'Illuminate\Support\Str' && in_array($method, ['lower', 'upper'], true) && count($expr->args) === 1 && $expr->args[0] instanceof Node\Arg) {
                $inner = $this->value($expr->args[0]->value);
                return $inner === null ? null : "text(&string(&$inner)?.to_{$method}case())";
            }
            if (in_array($class, ['Illuminate\Support\Facades\Hash'], true) && $method === 'make' && count($expr->args) === 1 && $expr->args[0] instanceof Node\Arg) {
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
            if ($function === 'bcrypt' && count($expr->args) === 1 && $expr->args[0] instanceof Node\Arg) {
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
        !$call->var instanceof E\Variable || $call->var->name !== 'this' || count($call->args) !== 1 || !$call->args[0] instanceof Node\Arg) return null;
    $value = $call->args[0]->value;
    if ($value instanceof E\Array_) return $value;
    // `fn (array $attributes) => ['kind' => $attributes['kind'] ?? 'plain']` needs the columns before it: the evaluator runs it.
    $given = $value instanceof E\ArrowFunction || $value instanceof E\Closure ? array_map(static fn (Node\Param $param) => $param->var->name ?? null, $value->params) : [];
    $body = $value instanceof E\ArrowFunction ? [$value->expr] : ($value instanceof E\Closure ? $value->stmts : []);
    if ((new PhpParser\NodeFinder)->findFirst($body, static fn (Node $node) => $node instanceof E\Variable && in_array($node->name, $given, true))) return null;
    if ($value instanceof E\ArrowFunction && $value->expr instanceof E\Array_) return $value->expr;
    if ($value instanceof E\Closure && count($value->stmts) === 1 && $value->stmts[0] instanceof T\Return_ && $value->stmts[0]->expr instanceof E\Array_) {
        return $value->stmts[0]->expr;
    }
    return null;
}

// What a definition works out before its array: `$name = fake()->name();`. The columns that read one get them all.
function locals(?T\ClassMethod $method): ?array
{
    $locals = [];
    foreach ($method?->stmts ?? [] as $stmt) {
        if ($stmt instanceof T\Return_) return $locals;
        if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign || !$stmt->expr->var instanceof E\Variable || !is_string($stmt->expr->var->name)) return null;
        if (isset($locals[$stmt->expr->var->name])) return null;
        $locals[$stmt->expr->var->name] = $stmt->expr->expr;
    }
    return $locals;
}

function rustColumns(FactoryTranslator $translator, E\Array_ $array, string $indent, array $locals = []): ?string
{
    $lines = [];
    foreach ($locals as $name => $value) {
        $lines[] = "$indent// $$name = ".phpComment($value);
        $lines[] = "$indent(".rustString('$'.$name).', '.$translator->column($value).'),';
    }
    foreach ($array->items as $item) {
        if (!$item || $item->unpack || !$item->key) return null;
        try {
            $column = $translator->constant($item->key);
        } catch (Throwable) {
            return null;
        }
        if (!is_string($column)) return null;
        $lines[] = "$indent// ".phpComment($item->key).' => '.phpComment($item->value);
        // `'net' => $net = 12, 'gross' => $net`: a variable that the columns after it read.
        $value = $item->value;
        if ($value instanceof E\Assign && $value->var instanceof E\Variable && is_string($value->var->name)) {
            $lines[] = "$indent(".rustString('$'.$value->var->name).', '.$translator->column($value->expr).'),';
            $value = $value->var;
        }
        $lines[] = "$indent(".rustString($column).', '.$translator->column($value).'),';
    }
    return implode("\n", $lines);
}

/** The create() that a factory, or a trait of it, has in place of Laravel's: '' without a portable form, null when it has none. */
function ownCreate(string $factory, PhpParser\Parser $parser, FactoryTranslator $translator): ?string
{
    $method = new ReflectionMethod($factory, 'create');
    if ($method->getDeclaringClass()->getName() === Illuminate\Database\Eloquent\Factories\Factory::class) return null;
    if (!$node = methodNode($method, $parser)) return '';
    // Laravel's own create() has another name for the evaluator, or this one would call itself.
    $laravel = new class extends PhpParser\NodeVisitorAbstract {
        public function leaveNode(Node $node)
        {
            return $node instanceof E\StaticCall && isParent($node->class) &&
                $node->name instanceof Node\Identifier && $node->name->toString() === 'create' ? new E\MethodCall(new E\Variable('this'), 'createRows', $node->args) : null;
        }
    };
    $stmts = (new NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor, $laravel))->traverse($node->stmts ?? []);
    return $translator->portable('factory', $node->params, $stmts, keeps: $factory) ?? '';
}

// The table of a model that names its connection has the schema of that one: the others are of the tenant.
function placed(Illuminate\Database\Eloquent\Model $model): string
{
    $name = $model->getConnectionName();
    $table = $model->getTable();
    if (TenantTables::shared($name)) return TenantTables::name($name, $table);
    if ($name === null || $name === config('database.default') || str_contains($table, '.')) return $table;
    [$place, $own] = [config("database.connections.$name"), config('database.connections.'.config('database.default'))];
    if (($place['driver'] ?? '') !== 'pgsql' || $place['database'] !== ($own['database'] ?? null)) return $table;
    $path = $place['search_path'] ?? $place['schema'] ?? 'public';
    $schema = (is_array($path) ? $path : preg_split('/[\s,"\']+/', $path, -1, PREG_SPLIT_NO_EMPTY))[0] ?? 'public';
    return "$schema.$table";
}

/** Whether PHP calls a method of its own class by `self::` or `static::`, which a column alone doesn't know. */
function callsItself(?Node $node): bool
{
    return $node !== null && (new PhpParser\NodeFinder)->findFirst($node, static fn (Node $inner) => $inner instanceof E\StaticCall && isSelf($inner->class)) !== null;
}

function rustIdent(string $class): string
{
    return strtolower(preg_replace('/(?<=[a-z0-9])(?=[A-Z])/', '_', str_replace('\\', '_', $class)));
}

$parser = (new ParserFactory)->createForHostVersion();
$translator = new FactoryTranslator;
$kept = new Kept("$output.kept");

// The factories, by the model they make.
$factories = [];
$directory = $root.'/database/factories';
if (is_dir($directory)) {
    $files = iterator_to_array(phpFiles($directory), false);
    // In order of path, so that the choice below is the same on every machine.
    usort($files, fn ($a, $b) => strcmp($a->getPathname(), $b->getPathname()));
    $candidates = [];
    foreach ($files as $file) {
        if (!str_ends_with($file->getFilename(), 'Factory.php')) continue;
        foreach ((new PhpParser\NodeFinder)->findInstanceOf(tree($file->getPathname(), $parser), T\Class_::class) as $class) {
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
foreach (phpFiles($root.'/app') as $file) {
    $source = contents($file);
    if (!preg_match('/^namespace\s+([^;]+);/m', $source, $namespace) ||
        !preg_match('/^(?:final\s+|abstract\s+|readonly\s+)*(class|enum)\s+(\w+)/m', $source, $declared)) continue;
    $classes[] = $namespace[1].'\\'.$declared[2];
}
// The classes of the tests' own, for their constants, and the models of packages that the tests import.
$testSources = '';
$testClasses = [];
if (is_dir($root.'/tests')) foreach (phpFiles($root.'/tests') as $file) {
    $source = file_get_contents($file->getPathname());
    $testSources .= $source;
    preg_match_all('/^use\s+([\w\\\\]+)(?:\s+as\s+\w+)?;/m', $source, $imports);
    foreach ($imports[1] as $class) {
        try {
            if (!str_starts_with($class, 'Tests\\') && class_exists($class) && is_subclass_of($class, Illuminate\Database\Eloquent\Model::class)) $classes[] = $class;
        } catch (Throwable) {
        }
    }
    // A trait that the application has out of tests/, and that the file gives to its tests: as the ones of tests/.
    foreach ($imports[1] as $class) {
        $short = preg_quote(substr((string) strrchr('\\'.$class, '\\'), 1), '/');
        if (str_starts_with($class, 'Tests\\') || !preg_match('/\buses\([^;]*\b'.$short.'::class/', $source)) continue;
        try {
            $from = trait_exists($class) ? (string) (new ReflectionClass($class))->getFileName() : '';
        } catch (Throwable) {
            continue;
        }
        if (str_starts_with($from, $root.'/') && !str_starts_with($from, $root.'/vendor/') && !str_starts_with($from, $root.'/tests/')) $testClasses[$class] = $from;
    }
    if (!str_ends_with($file->getFilename(), 'Test.php') && preg_match('/^namespace\s+([^;]+);/m', $source, $namespace) &&
        preg_match('/^(?:final\s+|abstract\s+|readonly\s+)*(?:class|trait)\s+(\w+)/m', $source, $declared)) $testClasses[$namespace[1].'\\'.$declared[1]] = $file->getPathname();
    if (str_ends_with($file->getFilename(), 'Test.php') || !preg_match('/\bconst\b/', $source) || !preg_match('/^namespace\s+([^;]+);/m', $source, $namespace) ||
        !preg_match('/^(?:final\s+|abstract\s+|readonly\s+)*(?:class|enum)\s+(\w+)/m', $source, $declared)) continue;
    $classes[] = $namespace[1].'\\'.$declared[1];
}
// The listeners and the methods of the models ask the enums too.
foreach (['Models', 'Observers', 'Providers'] as $directory) {
    if (!is_dir("$root/app/$directory")) continue;
    foreach (phpFiles("$root/app/$directory") as $file) $testSources .= contents($file);
}
// The enums of packages that the seeders, the operations on the data and the tests name.
$named = $testSources;
foreach (["$root/database/seeders", "$root/database/operations"] as $directory) {
    if (is_dir($directory)) foreach (phpFiles($directory) as $file) $named .= file_get_contents($file->getPathname());
}
preg_match_all('/^use\s+\\\\?([\w\\\\]+)/m', $named, $imports);
foreach (array_unique($imports[1]) as $class) {
    try {
        // Looking for a class of a test's file would run the file.
        if (!str_starts_with($class, 'Tests\\') && enum_exists($class)) $classes[] = $class;
    } catch (Throwable) {
    }
}
// What the bell of a user has.
if (is_dir($root.'/app')) $classes[] = Illuminate\Notifications\DatabaseNotification::class;
if (class_exists(Laravel\Sanctum\Sanctum::class)) $classes[] = ltrim(Laravel\Sanctum\Sanctum::$personalAccessTokenModel, '\\');
$classes = array_values(array_unique($classes));
sort($classes);

$models = [];
$enums = [];
$caseConstants = [];
$factorySources = implode('', array_map(static fn (array $factory) => file_get_contents("$root/$factory[1]"), $factories));
// An enum's `values()` calls what another method of it answers, and a factory's state what an enum does.
$enumSources = implode('', array_map(static fn (string $class) => enum_exists($class) ? (string) file_get_contents((string) (new ReflectionClass($class))->getFileName()) : '', $classes));
preg_match_all('/(?:->|::)([\w\x80-\xff]+)\s*\(/', $testSources.$enumSources.$factorySources, $called);
$called = array_fill_keys($called[1], true);
$enumMethods = [];
$ancestors = [];
foreach ($classes as $class) {
    try {
        if (enum_exists($class)) {
            if (is_subclass_of($class, BackedEnum::class)) {
                foreach ($class::cases() as $case) $enums[] = [$class, $case->name, json_encode($case->value, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES)];
                $enumMethods += enumMethods($class, $called);
            } elseif (str_contains($testSources, (new ReflectionClass($class))->getShortName().'::')) {
                // A case without a value is known by its name.
                foreach ($class::cases() as $case) $enums[] = [$class, $case->name, json_encode($case->name)];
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
                // `['card' => Engine::Card]`: a case is its value here, so the enum goes beside it.
                if (is_array($value) && ($first = reset($value)) instanceof BackedEnum && array_filter($value, static fn ($item): bool => !$item instanceof $first) === []) {
                    $caseConstants[] = [$class, $constant->getName(), $first::class, json_encode($value, PLAIN_JSON)];
                    continue;
                }
                if (!is_scalar($value) && $value !== null && !(is_array($value) && array_filter($value, fn ($item) => !is_scalar($item) && $item !== null) === [])) continue;
                // Bytes that are no text, and INF: JSON doesn't keep them.
                $json = json_encode($value, PLAIN_JSON);
                if ($json !== false) $enums[] = [$class, $constant->getName(), $json];
            }
        }
        if (!class_exists($class) || !is_subclass_of($class, Illuminate\Database\Eloquent\Model::class) || (new ReflectionClass($class))->isAbstract()) continue;
        $model = new $class;
    } catch (Throwable) {
        continue;
    }
    $traits = class_uses_recursive($class);
    $keyType = match (true) {
        isset($traits[Illuminate\Database\Eloquent\Concerns\HasUuids::class]) || isset($traits['Illuminate\Database\Eloquent\Concerns\HasVersion7Uuids']) => ownKey($model) ?? 'uuid',
        isset($traits[Illuminate\Database\Eloquent\Concerns\HasUlids::class]) => 'ulid',
        // A trait of the application's own that makes the key.
        ($own = ownKey($model)) !== null => $own,
        $model->getIncrementing() => 'int',
        default => 'string',
    };
    $defaults = [];
    foreach ($model->getAttributes() as $column => $value) {
        $defaults[] = '('.rustString($column).', '.rustString(($json = json_encode($value instanceof BackedEnum ? $value->value : $value, PLAIN_JSON)) === false ? 'not in JSON' : $json).')';
    }
    // The belongsToMany relations, for ->relation()->attach(): relationType() says which methods are.
    $relations = [];
    $children = [];
    $parents = [];
    foreach ((new ReflectionClass($class))->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
        if ($method->isStatic() || $method->getNumberOfRequiredParameters() > 0 || ($type = relationType($method)) === '') continue;
        $hasMany = is_a($type, Illuminate\Database\Eloquent\Relations\HasOneOrMany::class, true);
        $belongsTo = is_a($type, Illuminate\Database\Eloquent\Relations\BelongsTo::class, true);
        if (!$hasMany && !$belongsTo && !is_a($type, Illuminate\Database\Eloquent\Relations\BelongsToMany::class, true)) continue;
        try {
            $relation = $model->{$method->getName()}();
        } catch (Throwable) {
            continue;
        }
        // belongsTo, for ->relation()->associate(): name, related model, foreign key, owner key.
        if ($relation instanceof Illuminate\Database\Eloquent\Relations\BelongsTo && !$relation instanceof Illuminate\Database\Eloquent\Relations\MorphTo) {
            $parents[] = rustTuple(
                $method->getName(), $relation->getRelated()::class, $relation->getForeignKeyName(), $relation->getOwnerKeyName(),
            );
            continue;
        }
        if ($relation instanceof Illuminate\Database\Eloquent\Relations\HasOneOrMany && !$relation instanceof Illuminate\Database\Eloquent\Relations\MorphOneOrMany) {
            $children[] = rustTuple(
                $method->getName(), $relation->getRelated()::class, $relation->getForeignKeyName(), $relation->getLocalKeyName(),
            );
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
        'table' => placed($model),
        // A model without a primary key (a pivot, a log table) has none: "" in Rust.
        'key' => $model->getKeyName() ?? '',
        // The column that a URL has, or null for a model that writes it another way.
        'route_key' => (new ReflectionMethod($model,'getRouteKey'))->getDeclaringClass()->getName()===Illuminate\Database\Eloquent\Model::class
            ? $model->getRouteKeyName() : null,
        'key_type' => $keyType,
        'incrementing' => $model->getIncrementing(),
        // What Model::replicate() leaves out, and whether the model makes the value by itself.
        'replicated_without' => array_fill_keys(array_filter([$model->getKeyName(), $model->getCreatedAtColumn(), $model->getUpdatedAtColumn(), 'laravel_through_key']), false)
            + array_fill_keys(array_filter([...(method_exists($model, 'uniqueIds') ? $model->uniqueIds() : []), ...(property_exists($model, 'refreshes') ? (fn () => $this->refreshes)->call($model) : [])]), true),
        'created_at' => $model->usesTimestamps() ? $model->getCreatedAtColumn() : null,
        'updated_at' => $model->usesTimestamps() ? $model->getUpdatedAtColumn() : null,
        'deleted_at' => $model->hasGlobalScope(Illuminate\Database\Eloquent\SoftDeletingScope::class) ? $model->getDeletedAtColumn() : null,
        'defaults' => $defaults,
    ];
}

$rust = "// Generated by `cargo laravel-test suite rust` from the application's models and factories.\n".
    "// Each column keeps its PHP above it. Attr::Php is PHP with no Rust form yet: give that column.\n".
    "#[allow(unused_imports, unused_variables, clippy::all)]\npub mod factories {\nuse crate::*;\nuse crate::rust_backend::*;\n\n";
$functions = '';
$stateFunctions = '';
$factoryMethods = '';
$factoryStatics = [];
$entries = '';
foreach ($models as $class => $info) {
    $factory = 'None';
    $states = [];
    if (isset($factories[$class])) {
        [$factoryClass, $path, $node] = $factories[$class];
        $translator->factory = $factoryClass;
        $node = withTraits($node, $root, $parser);
        $ident = rustIdent($class);
        $definition = definitionArray($node->getMethod('definition'));
        $locals = locals($node->getMethod('definition'));
        $columns = $definition && $locals !== null && !callsItself($node->getMethod('definition')) && !assignsWithin($definition) ? rustColumns($translator, $definition, '        ', $locals) : null;
        if ($columns !== null) {
            $functions .= "// $factoryClass::definition() ($path)\nfn {$ident}_definition(faker: &mut Faker) -> Result<Vec<(&'static str, Attr)>> {\n    Ok(vec![\n$columns\n    ])\n}\n\n";
            $factory = "Some({$ident}_definition)";
        } else {
            // The evaluator runs the definition as it is written. Without a portable form, its factory()->create()
            // needs PHP, rather than a model without the definition.
            $method = $node->getMethod('definition');
            $source = $method ? $translator->portable('factory', $method->params, $method->stmts ?? [], keeps: $factoryClass) : null;
            $functions .= $source !== null ? "// $factoryClass::definition() ($path)\nfn {$ident}_definition(faker: &mut Faker) -> Result<Vec<(&'static str, Attr)>> {\n    written_definition(faker, ".rustString($source).")\n}\n\n" : "// $factoryClass::definition() ($path) has no Rust form: its tests need PHP.\nfn {$ident}_definition(_: &mut Faker) -> Result<Vec<(&'static str, Attr)>> {\n    Err(".rustString("needs PHP ($factoryClass::definition() has no Rust form)").".into())\n}\n\n";
            $factory = "Some({$ident}_definition)";
        }
        // What the factory keeps between its methods, with what each one begins with.
        foreach ($node->getProperties() as $property) foreach ($property->isStatic() ? [] : $property->props as $one) {
            $begins = $one->default ?? ($property->type === null || $property->type instanceof Node\NullableType ? new E\ConstFetch(new Node\Name('null')) : null);
            $source = $begins === null ? null : $translator->portable('factory', [], [new T\Return_($begins)]);
            if ($source !== null) $factoryMethods .= '    ('.rustString($class).', '.rustString('$'.$one->name).', '.rustString($source)."),\n";
        }
        $factoryStatics += keptStatics($factoryClass);
        foreach ($node->getMethods() as $method) {
            $name = $method->name->toString();
            if ($name === 'definition' || $name === 'create' || $method->stmts === null) continue;
            // What every factory of the model begins with. Without a Rust form it is said, never left out.
            if ($name === 'configure') {
                $factoryMethods .= '    '.rustTuple($class, $name, $translator->portable('factory', $method->params, $method->stmts, keeps: $factoryClass) ?? '').",\n";
                continue;
            }
            if ($method->isStatic() || !$method->isPublic() || callsItself($method) || !($array = stateArray($method))) {
                if ($source = $translator->portable('factory', $method->params, $method->stmts ?? [], keeps: $factoryClass)) {
                    $factoryMethods .= '    '.rustTuple($class, $name, $source).",\n";
                }
                continue;
            }
            if ($method->params && ($source = $translator->stateFunction($method, $array)) !== null) {
                $stateFunctions .= '    '.rustTuple($class, $name, $source).",\n";
            }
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
        if (($create = ownCreate($factoryClass, $parser, $translator)) !== null) {
            $factoryMethods .= '    ('.rustString($class).", \"create\", ".rustString($create)."),\n";
        }
    }
    $optional = fn (?string $value) => $value === null ? 'None' : 'Some('.rustString($value).')';
    $entries .= "    ModelInfo {\n        class: ".rustString($class).",\n        table: ".rustString($info['table']).",\n        key: ".rustString($info['key']).
        ",\n        route_key: ".$optional($info['route_key']).",\n        key_type: ".rustString($info['key_type']).",\n        replicated_without: &[".implode(', ', array_map(static fn ($column, bool $made) => '('.rustString((string) $column).', '.($made ? 'true' : 'false').')', array_keys($info['replicated_without']), $info['replicated_without']))."],\n        created_at: ".$optional($info['created_at']).",\n        updated_at: ".$optional($info['updated_at']).",\n        deleted_at: ".$optional($info['deleted_at']).
        ",\n        defaults: &[".implode(', ', $info['defaults'])."],\n        relations: &[".implode(', ', $info['relations'] ?? [])."],\n        children: &[".implode(', ', $info['children'] ?? [])."],\n        parents: &[".implode(', ', $info['parents'] ?? [])."],\n        ancestors: &[".implode(', ', array_map(rustString(...), array_values(class_parents($class) + class_implements($class))))."],\n        events: &[".implode(', ', array_map(fn ($listener) => rustTuple($listener[0], $listener[1]), $info['events'] ?? []))."],\n        scopes: &[".implode(', ', array_map(rustString(...), $info['scopes'] ?? []))."],\n        php_casts: &[".implode(', ', array_map(fn ($column, $cast) => rustTuple($column, $cast), array_keys($info['php_casts'] ?? []), $info['php_casts'] ?? []))."],\n        factory: $factory,\n        states: &[".implode(', ', $states)."],\n    },\n";
}
$translator->factory = null;
$rust .= "pub static MODELS: &[ModelInfo] = &[\n$entries];\n\n";
preg_match_all('/^use ([\\\\\w]+);/m', $testSources.$factorySources, $imported);
$makers = dataMakers($root, $parser, $kept);
$seeders = seeders($root, $testSources, array_keys($makers), $parser, $translator);
// The seeders and the operations have whole names.
preg_match_all('/\\\\((?:\w+\\\\)+\w+)/', implode("\n", $seeders), $seeded);
$dataCasts = array_merge(...array_values(array_map(static fn (array $info) => array_map(static fn (string $cast) => explode(':', $cast)[0], array_values($info['php_casts'])), $models)));
$rust .= "/// The data classes of spatie/laravel-data: see laravel_data.rs.\npub static DATA_CLASSES: &[laravel_data::DataClass] = &[\n";
foreach (dataClasses(array_values(array_unique([...$dataCasts, ...$imported[1], ...array_unique($seeded[1])])), $parser, $translator) as $class => [$gaps, $array, $constructor, $properties, $new, $before, $methods]) {
    $rust .= '    laravel_data::DataClass { name: '.rustString($class).', gap: '.rustString(implode(', ', $gaps)).', from_array: '.($gaps === [OWN_FROM_ARRAY] ? 'true' : 'false').', array: '.rustString($array).', constructor: '.rustString($constructor).
        ', methods: &['.implode(', ', array_map(fn ($method, $source) => rustTuple($method, $source), array_keys($methods), $methods)).'], new: '.rustString($new).", properties: &[\n        ".implode(",\n        ", $properties)."\n    ], before: &[".implode(', ', array_map(rustString(...), $before))."] },\n";
}
$rust .= "];\n\n";
$tokens = class_exists(Laravel\Sanctum\Sanctum::class) ? ltrim(Laravel\Sanctum\Sanctum::$personalAccessTokenModel, '\\') : 'Laravel\\Sanctum\\PersonalAccessToken';
$rust .= "/// The model of Sanctum's personal access tokens, for actingAs.\npub static TOKEN_MODEL: &str = ".rustString($tokens).";\n\n";
$rust .= "/// The model of the users that sign in with a session.\npub static AUTH_MODEL: &str = ".rustString(ltrim((string) config('auth.providers.'.config('auth.guards.web.provider').'.model'), '\\')).";\n\n";
$rust .= "/// The types that PHP gives to a key or a certificate by its first line, which aren't the same in every version.\npub static PEM_TYPES: &[(&str, &str)] = &[\n";
foreach (['CERTIFICATE', 'CERTIFICATE REQUEST', 'PRIVATE KEY', 'RSA PRIVATE KEY', 'EC PRIVATE KEY', 'PUBLIC KEY', 'RSA PUBLIC KEY', 'ENCRYPTED PRIVATE KEY'] as $of)
    $rust .= '    '.rustTuple("-----BEGIN $of-----", class_exists(finfo::class) ? (string) (new finfo(FILEINFO_MIME_TYPE))->buffer("-----BEGIN $of-----\nMIID\n") : '').",\n";
$rust .= "];\n\n";
$rust .= "/// The application's backed enums and public class constants: class, name and value as JSON.\npub static ENUMS: &[(&str, &str, &str)] = &[\n";
foreach ($enums as [$class, $case, $value]) $rust .= '    '.rustTuple($class, $case, $value).",\n";
$rust .= "];\n\n/// The application's mailables, notifications and jobs: each class, with its parents and interfaces.\npub static ANCESTORS: &[(&str, &[&str])] = &[\n";
foreach ($ancestors as $class => $of) $rust .= '    ('.rustString($class).', &['.implode(', ', array_map(rustString(...), $of))."]),\n";
$rust .= "];\n\n/// The notifications whose toMail() says that it gives a message of Laravel, which is no mailable.\npub static MAIL_MESSAGES: &[&str] = &[\n";
foreach (array_keys($ancestors) as $class) if (method_exists($class, 'toMail') && ltrim((string) (new ReflectionMethod($class, 'toMail'))->getReturnType(), '\\') === Illuminate\Notifications\Messages\MailMessage::class) $rust .= '    '.rustString($class).",\n";
$rust .= "];\n\n/// What the methods of the enums that the tests call answer: class, method, and each case with its answer, as JSON.\npub static ENUM_METHODS: &[(&str, &str, &[(&str, &str)])] = &[\n";
foreach ($enumMethods as [$class, $method, $answers]) $rust .= '    ('.rustString($class).', '.rustString($method).', &['.implode(', ', array_map(static fn ($answer) => rustTuple($answer[0], $answer[1]), $answers))."]),\n";
$rust .= "];\n\n/// The states that take arguments: class, state and the function of their columns, in PHP.\npub static STATE_FUNCTIONS: &[(&str, &str, &str)] = &[\n$stateFunctions";
$rust .= "];\n\n/// The other methods of the factories: model, method and what it does, in PHP, with the factory as its first argument.\n/// `$name` is a property of the factory, and what it begins with.\npub static FACTORY_METHODS: &[(&str, &str, &str)] = &[\n$factoryMethods";
$rust .= "];\n\n/// The models whose rows are a tree of franzose/closure-table: class, and the columns of the parent and of the place.\npub static TREES: &[(&str, &str, &str)] = &[\n";
foreach (array_keys($models) as $class) if (is_subclass_of($class, 'Franzose\ClosureTable\Models\Entity')) $rust .= '    '.rustTuple($class, (new $class)->getParentIdColumn(), (new $class)->getPositionColumn()).",\n";
$rust .= "];\n\n/// The factories, by class, and the model of each one.\npub static FACTORY_CLASSES: &[(&str, &str)] = &[\n";
foreach ($factories as $class => [$factoryClass]) if (isset($models[$class])) $rust .= '    '.rustTuple($factoryClass, $class).",\n";
$rust .= "];\n\n/// The other methods of the models and those of the enums (`::` before the static ones), in PHP, with the model or the case as their first argument.\npub static MODEL_METHODS: &[(&str, &str, &str)] = &[\n";
$methodSources = [];
foreach (array_keys($models) as $class) foreach (modelMethods($class, $parser, $translator, $kept) as $name => $source) {
    $methodSources[ltrim((string) $name, ':')][] = $source;
    $rust .= '    '.rustTuple($class, (string) $name, $source).",\n";
}
foreach ($classes as $class) if (enum_exists($class) && is_subclass_of($class, BackedEnum::class)) {
    foreach (modelMethods($class, $parser, $translator, $kept) as $name => $source) {
        $methodSources[ltrim((string) $name, ':')][] = $source;
        $rust .= '    '.rustTuple($class, (string) $name, $source).",\n";
    }
}
$rust .= "];\n\n/// What the methods of the models and the enums say that they give, a case of an enum or an array: class, method (`::` before a static one) and the enum or `array`.\npub static RETURNS: &[(&str, &str, &str)] = &[\n";
foreach (array_unique([...array_keys($models), ...array_filter($classes, enum_exists(...))]) as $class) foreach (returned($class) as $name => $type) $rust .= '    '.rustTuple($class, (string) $name, $type).",\n";
// By the words of the tests, which are read once for all the classes.
$words = [];
foreach (['/\w+/', '/[\w\x80-\xff]+/'] as $word) if (preg_match_all($word, $testSources, $found)) $words += array_fill_keys($found[0], true);
$services = array_filter($classes, static fn (string $class): bool => !isset($models[$class]) && isset($words[substr((string) strrchr('\\'.$class, '\\'), 1)]) && class_exists($class) && !enum_exists($class));
$rust .= "];\n\n/// The same of the other classes of the application that the tests name, with `date` and `collection` too.\npub static SERVICE_RETURNS: &[(&str, &str, &str)] = &[\n";
foreach ($services as $class) foreach (serviceReturns($class) as $name => $type) $rust .= '    '.rustTuple($class, (string) $name, $type).",\n";
$rust .= "];\n\n/// The public properties of those classes that start with a value, as JSON, and that their constructor leaves alone.\npub static SERVICE_PROPERTIES: &[(&str, &str, &str)] = &[\n";
foreach ($services as $class) foreach (serviceProperties($class) as $name => $value) $rust .= '    '.rustTuple($class, (string) $name, $value).",\n";
$rust .= "];\n\n/// The methods of the classes and the traits of the tests (`::` before the static ones), in PHP, with the test case as their first argument.\npub static TEST_METHODS: &[(&str, &str, &str)] = &[\n";
ksort($testClasses);
foreach ($testClasses as $class => $file) foreach (testMethods($class, $file, $parser, $translator) as $name => $source) $rust .= '    '.rustTuple($class, (string) $name, $source).",\n";
$rust .= "];\n\n/// The test cases of the project and their traits: each class, itself with its traits and its parents of the tests in the order that PHP looks for a method, and the values of its properties.\npub static TEST_CASES: &[(&str, &[&str], &[(&str, &str)])] = &[\n";
foreach (array_keys($testClasses) as $class) if ($found = testCase($class, $testClasses)) $rust .= '    ('.rustString($class).', &['.implode(', ', array_map(rustString(...), $found[0])).'], &['.implode(', ', array_map(static fn ($name, $value) => rustTuple((string) $name, $value), array_keys($found[1]), $found[1]))."]),\n";
$rust .= "];\n\n/// The beforeEach() that tests/Pest.php gives to folders and files, in its order: those paths, the statements in PHP with the test case as their argument (none for one that is not read), and its line.\npub static FOLDER_HOOKS: &[(&[&str], &[&str], &str)] = &[\n";
foreach (folderHooks($root, $parser, $translator) as [$targets, $statements, $line]) $rust .= '    (&['.implode(', ', array_map(rustString(...), $targets)).'], &['.implode(', ', array_map(static fn (?string $source) => rustString($source ?? ''), $statements)).'], '.rustString($line)."),\n";
[$servers, $primitives] = mcpServers($root);
$rust .= "];\n\n/// The namespaces of the application in its composer.json, without those of its tests.\npub static APPLICATION: &[&str] = &[\n";
$composer = json_decode((string) @file_get_contents("$root/composer.json"), true);
foreach (array_keys($composer['autoload']['psr-4'] ?? []) ?: ['App\\'] as $namespace) if ($namespace !== '') $rust .= '    '.rustString((string) $namespace).",\n";
$rust .= "];\n\n/// The MCP servers of the application and the address of each one.\npub static MCP_SERVERS: &[(&str, &str)] = &[\n";
foreach ($servers as $class => $uri) $rust .= '    '.rustTuple($class, $uri).",\n";
$rust .= "];\n\n/// The name of each command that the tests run by its class.\npub static COMMANDS: &[(&str, &str)] = &[\n";
foreach (commandNames() as $name => $class) if (isset($words[substr((string) strrchr('\\'.$class, '\\'), 1)])) $commandNames[$class] ??= (string) $name;
foreach ($commandNames ?? [] as $class => $name) $rust .= '    '.rustTuple((string) $class, $name).",\n";
$rust .= "];\n\n/// The resources of JSON:API that the servers have for the models, which a parent may give: server, model, type, class of the resource and column of its id (none: the key of the routes).\npub static RESOURCES_OF_MODELS: &[(&str, &str, &str, &str, &str)] = &[\n";
if (isset($words['JsonApi'])) foreach (resourcesOfModels(array_keys($models)) as $row) $rust .= '    '.rustTuple(...$row).",\n";
$rust .= "];\n\n/// Their tools, prompts and resources: class, kind, and the name or the address.\npub static MCP: &[(&str, &str, &str)] = &[\n";
foreach ($primitives as $class => [$kind, $name]) $rust .= '    '.rustTuple($class, $kind, $name).",\n";
$rust .= "];\n\n/// The scopes of the models, in PHP: model, name (`scope:` and the method for one that the test calls) and what it does to a query.\npub static SCOPES: &[(&str, &str, &str)] = &[\n";
foreach (array_keys($models) as $class) foreach (scopes($class, $parser, $translator) as $name => $source) $rust .= '    '.rustTuple($class, (string) $name, $source).",\n";
$rust .= "];\n\n/// What a method of an enum, of a model or of the tests declares to return: a list or a collection.\npub static LIST_TYPES: &[(&str, &str)] = &[\n";
foreach (listTypes([...array_filter($classes, static fn ($class) => isset($models[$class]) || enum_exists($class)), ...array_keys($testClasses)]) as $method => $type) $rust .= '    '.rustTuple((string) $method, $type).",\n";
$rust .= "];\n\n/// The same of the other classes of the application, and the enum that a method of theirs gives.\npub static CLASS_TYPES: &[(&str, &str)] = &[\n";
foreach (classTypes(array_filter($classes, static fn ($class) => !isset($models[$class]) && !enum_exists($class))) as $method => $type) $rust .= '    '.rustTuple((string) $method, $type).",\n";
$used = testUses($root, $testClasses, $makers, $parser, $translator, array_keys($models), $kept);
$rust .= "];\n\n/// The constants that the tests use, of PHP, of their own files and of classes that ENUMS doesn't have: name and value as JSON.\npub static PHP_CONSTANTS: &[(&str, &str)] = &[\n";
foreach ($used['constants'] as $name => $value) $rust .= '    '.rustTuple((string) $name, $value).",\n";
$rust .= "];\n\n/// The exceptions that the tests name: class, its parents and interfaces, and whether its constructor is PHP's own.\npub static EXCEPTIONS: &[(&str, &[&str], bool)] = &[\n";
$exception = static fn (string $class, array $parents, bool $plain): string => '    ('.rustString($class).', &['.implode(', ', array_map(rustString(...), $parents)).'], '.($plain ? 'true' : 'false')."),\n";
foreach ($used['exceptions'] as $class => [$parents, $plain]) $rust .= $exception((string) $class, $parents, $plain);
// Those that the listeners throw, once they are read.
$rust .= $ofListeners = "// The exceptions of the listeners.\n";
$rust .= "];\n\n/// Their static methods in PHP, which make one: `NotEnough::of()`.\npub static EXCEPTION_METHODS: &[(&str, &str, &str)] = &[\n";
$makesException = static function (string $class) use ($parser, $translator, &$kept): string {
    $made = '';
    foreach (modelMethods($class, $parser, $translator, $kept) as $name => $source) if (str_starts_with((string) $name, '::')) $made .= '    '.rustTuple($class, (string) $name, $source).",\n";
    return $made;
};
foreach (array_keys($used['exceptions']) as $class) $rust .= $makesException((string) $class);
$rust .= $ofThrown = "// Those of the exceptions of the listeners.\n";
$rust .= "];\n\n/// The collections of other packages that the tests make.\npub static COLLECTIONS: &[&str] = &[\n";
foreach (array_keys($used['collections']) as $class) $rust .= '    '.rustString($class).",\n";
$rust .= "];\n\n/// The classes of the tests that are no test case, in PHP: what follows the name.\npub static TEST_CLASSES: &[(&str, &str)] = &[\n";
foreach ($used['classes'] as $class => $source) $rust .= '    '.rustTuple((string) $class, $source).",\n";
$rust .= "];\n\n/// The requests of the application that name the factory of the tests for them in `\$factory`.\npub static REQUEST_FACTORIES: &[(&str, &str)] = &[\n";
foreach ($classes as $class) if (is_subclass_of($class, Illuminate\Foundation\Http\FormRequest::class) && property_exists($class, 'factory') && is_string($factory = (new ReflectionProperty($class, 'factory'))->getDefaultValue())) $rust .= '    '.rustTuple($class, ltrim($factory, '\\')).",\n";
$rust .= "];\n\n/// The functions that the files shared by the tests declare, in PHP.\npub static TEST_FUNCTIONS: &[(&str, &str)] = &[\n";
foreach ($used['functions'] as $name => $source) $rust .= '    '.rustTuple((string) $name, $source).",\n";
$rust .= "];\n\n/// The seeders that the tests run and those that they call, and the operations on the data: class and the file with their PHP, what follows the name.\npub static SEEDERS: &[(&str, &str)] = &[\n";
$folder = $output.'.seeders';
if (!is_dir($folder)) mkdir($folder, 0o777, true);
foreach (glob("$folder/*.php") as $old) unlink($old);
foreach ($seeders as $class => $source) {
    file_put_contents($file = $folder.'/'.str_replace('\\', '.', $class).'.php', $source);
    $rust .= '    '.rustTuple($class, (string) realpath($file)).",\n";
}
$rust .= "];\n\n/// The public constants with the cases of an enum: class, name, the enum and the value as JSON.\npub static CASE_CONSTANTS: &[(&str, &str, &str, &str)] = &[\n";
foreach ($caseConstants as $constant) $rust .= '    '.rustTuple(...$constant).",\n";
// After the models, whose observers listen once they boot.
$rust .= "];\n\n/// The classes of ENUMS that are no enum: what they have is constants.\npub static CONSTANTS: &[&str] = &[\n";
foreach (array_unique(array_column($enums, 0)) as $class) if (!enum_exists($class)) $rust .= '    '.rustString($class).",\n";
$rust .= "];\n\n/// The jobs of the application, and the parameters of their constructors: name, default and type.\npub static JOBS: &[(&str, &[(&str, &str, &str)])] = &[\n";
foreach (array_keys($ancestors) as $class) if (($params = jobParameters($class)) !== null) $rust .= '    ('.rustString($class).', &['.implode(', ', array_map(static fn (array $param): string => rustTuple(...$param), $params))."]),\n";
$rust .= "];\n\n/// Their own static methods, for the arguments by name.\npub static JOB_METHODS: &[(&str, &[(&str, &str, &str)])] = &[\n";
foreach (array_keys($ancestors) as $class) if (jobParameters($class) !== null) foreach ((new ReflectionClass($class))->getMethods(ReflectionMethod::IS_STATIC) as $method) {
    if ($method->isPublic() && $method->getDeclaringClass()->getName() === $class && $method->getFileName() === (new ReflectionClass($class))->getFileName()) $rust .= '    ('.rustString($class.'::'.$method->getName()).', &['.implode(', ', array_map(static fn (array $param): string => rustTuple(...$param), methodParameters($method)))."]),\n";
}
$rust .= "];\n\n/// The exceptions of the application that are made as PHP's own, with a message first.\npub static THROWABLES: &[&str] = &[\n";
foreach ($classes as $class) if (is_subclass_of($class, Throwable::class) && !interface_exists($class) && ($made = (new ReflectionClass($class))->getConstructor()) && $made->isInternal()) $rust .= '    '.rustString($class).",\n";
$rust .= "];\n\n/// The listeners that the application queues, which Queue::fake() has as CallQueuedListener.\npub static QUEUED_LISTENERS: &[&str] = &[\n";
foreach (queuedListeners() as $class) $rust .= '    '.rustString($class).",\n";
$rust .= "];\n\n/// The jobs that the application only dispatches in a batch or when one ends, which Bus::fake() never runs, and whether each is one of the jobs of the batch.\npub static BATCHED: &[(&str, bool)] = &[\n";
foreach (batchedJobs($root, array_keys($ancestors), $parser) as $class) $rust .= '    ('.rustString($class).', '.(in_array(Illuminate\Bus\Batchable::class, class_uses_recursive($class), true) ? 'true' : 'false')."),\n";
$rust .= "];\n\n/// The jobs that a batch may have, and whether their code asks for the batch that they are in.\npub static BATCHABLE: &[(&str, bool)] = &[\n";
foreach (array_keys($ancestors) as $class) if (jobParameters($class) !== null && in_array(Illuminate\Bus\Batchable::class, class_uses_recursive($class), true)) $rust .= '    ('.rustString($class).', '.(asksItsBatch($class) ? 'true' : 'false')."),\n";
$observers = [];
$rust .= "];\n\n/// The closures that a model gives to its events: model, where, and what it does, in PHP.\npub static LISTENERS: &[(&str, &str, &str)] = &[\n";
$heard = '';
foreach (array_keys($models) as $class) foreach (listenerSources($class, $root, $parser, $translator, $observers) as $where => $source) {
    $heard .= $source;
    $rust .= '    '.rustTuple($class, (string) $where, $source).",\n";
}
$rust .= "];\n\n/// The observers of the models: class, the properties that its constructor takes with their types, and when it hears: `` at once, `commit` after the transaction, `queue` in a job.\npub static OBSERVERS: &[(&str, &[(&str, &str)], &str)] = &[\n";
ksort($observers);
foreach (array_keys($observers) as $class) $rust .= '    ('.rustString($class).', &['.implode(', ', array_map(static fn ($name, $type) => rustTuple($name, $type), array_keys($given = observerProperties($class)), $given)).'], '.rustString(observerHears($class))."),\n";
$rust .= "];\n\n/// The methods of the observers (`::` before the static ones), in PHP, with the observer as their first argument.\npub static OBSERVER_METHODS: &[(&str, &str, &str)] = &[\n";
foreach (array_keys($observers) as $class) $factoryStatics += keptStatics($class);
foreach (array_keys($observers) as $class) foreach (observerMethods($class, $parser, $translator) as $name => $source) {
    $heard .= $source;
    $rust .= '    '.rustTuple($class, (string) $name, $source).",\n";
}
preg_match_all('/\\\\(App\\\\[\w\\\\]+)::\w+\(/', $heard, $asked);
// What a request factory of the tests reads of the application is part of what the test sends.
foreach ($used['classes'] as $class => $source) if (is_subclass_of($class, 'Worksome\RequestFactories\RequestFactory')) $heard .= $source;
foreach (array_diff(array_unique($asked[1]), array_keys($observers), array_keys($models)) as $class) foreach (contextMethods($class, $parser, $translator) as $name => $source) $rust .= '    '.rustTuple($class, '::'.$name, $source).",\n";
$listened = listenerMethods($heard, array_keys($observers), array_keys($models), $parser, $translator);
foreach (array_unique(array_column($listened, 0)) as $class) if (isset($models[$class])) $factoryStatics += keptStatics($class, true);
$rust .= "];\n\n/// The static properties of the factories, the observers and what a model that a listener asks keeps for itself: by the class that is asked, `App\\\\Observers\\\\OrderObserver::\$seen`, by the one that declares it, and the first value as JSON.\npub static FACTORY_STATICS: &[(&str, &str, &str)] = &[\n".implode('', $factoryStatics);
$rust .= "];\n\n/// What the listeners, the observers and the request factories of the tests ask of the other classes of the application (`::` before the static ones), in PHP, with the object as their first argument: only while one of them runs.\npub static LISTENER_METHODS: &[(&str, &str, &str)] = &[\n";
foreach ($listened as [$class, $name, $source]) $rust .= '    '.rustTuple($class, $name, $source).",\n";
foreach (array_keys($observers) as $class) {
    $said = said((string) (new ReflectionClass($class))->getFileName(), $parser, $kept);
    foreach ($said['reads'] ?? [] as $node) $used['signatures'] += signatures($node, $said['names'], array_keys($models));
}
$rust .= "];\n\n/// What the container gives to the classes of LISTENER_METHODS: class, and the properties of its constructor with their types.\npub static LISTENER_SERVICES: &[(&str, &[(&str, &str)])] = &[\n";
foreach (array_unique(array_column(array_filter($listened, static fn (array $one): bool => !str_starts_with($one[1], '::')), 0)) as $class)
    if ($given = observerProperties($class)) $rust .= '    ('.rustString($class).', &['.implode(', ', array_map(static fn ($name, $type) => rustTuple($name, $type), array_keys($given), $given))."]),\n";
$rust .= "];\n\n/// What the container gives for a class that they ask for, when it is another: the one that a provider binds, or none when only PHP knows.\npub static LISTENER_BINDINGS: &[(&str, &str)] = &[\n";
$asking = [...array_keys($observers), ...array_column($listened, 0)];
$reached = listenerClasses($heard.implode('', array_column($listened, 2)), array_keys($observers), array_keys($models), $methodSources, $root, $parser, $translator);
foreach (array_unique([...array_merge(...array_map(static fn (string $class): array => array_values(observerProperties($class)), $asking)), ...array_keys($reached)]) as $type)
    if (!in_array($type, [Illuminate\Contracts\Auth\Factory::class, Illuminate\Contracts\Cache\Factory::class], true) && ($made = containerGives($type)) !== $type) $rust .= '    '.rustTuple($type, (string) $made).",\n";
$rust .= "];\n\n/// The classes of the application that the listeners make or ask the container for: class, the file with its PHP (what follows the name, none for one that can't be read whole), why it can't, and why the container's can't be made here.\npub static LISTENER_CLASSES: &[(&str, &str, &str, &str)] = &[\n";
$folder = $output.'.listeners';
if (!is_dir($folder)) mkdir($folder, 0o777, true);
$old = array_flip(glob("$folder/*.php"));
$thrown = $makesThrown = '';
foreach ($reached as $class => [$source, $gap, $made]) {
    if (is_subclass_of($class, Throwable::class) && !isset($used['exceptions'][$class])) {
        $makesThrown .= $makesException($class);
        $thrown .= $exception($class, [...array_values(class_parents($class)), ...array_values(class_implements($class))], in_array((new ReflectionClass($class))->getConstructor()?->getDeclaringClass()->getName(), [Exception::class, Error::class], true));
    }
    if ($source !== '' && (!is_file($file = $folder.'/'.str_replace('\\', '.', $class).'.php') || file_get_contents($file) !== $source)) file_put_contents($file, $source);
    if ($source !== '') unset($old[$file]);
    $rust .= '    '.rustTuple($class, $source === '' ? '' : (string) realpath($file), $gap, $made).",\n";
}
foreach (array_keys($old) as $file) unlink($file);
$rust = str_replace([$ofListeners, $ofThrown], [$thrown, $makesThrown], $rust);
$rust .= "];\n\n/// Those of them that are events, and what hears each one: nothing when it says nothing.\npub static LISTENER_EVENTS: &[(&str, &str)] = &[\n";
foreach ($reached as $class => [$source]) if ($source !== '' && ($hears = hearsEvent($class)) !== null) $rust .= '    '.rustTuple($class, $hears).",\n";
ksort($used['signatures']);
$rust .= "];\n\n/// The parameters, with their defaults in PHP, of what the tests and the observers call with a named argument.\npub static PHP_SIGNATURES: &[(&str, &[(&str, &str)])] = &[\n";
foreach ($used['signatures'] as $name => $params) $rust .= '    ('.rustString((string) $name).', &['.implode(', ', array_map(static fn (array $param) => rustTuple($param[0], $param[1]), $params))."]),\n";
$rust .= "];\n\n/// The properties that the models declare besides their columns, with their first value as JSON.\npub static MODEL_PROPERTIES: &[(&str, &str, &str)] = &[\n";
foreach (array_keys($models) as $class) foreach (modelProperties($class) as $name => $value) $rust .= '    '.rustTuple($class, $name, $value).",\n";
$rust .= "];\n\n/// The casts of the application that may give something for a column without a value.\npub static CASTS_OF_NULL: &[&str] = &[\n";
foreach (array_unique(array_merge(...array_map(static fn (array $model): array => array_values($model['php_casts']), array_values($models)))) as $cast)
    if (readsNull($class = explode(':', $cast)[0])) $rust .= '    '.rustString($class).",\n";
$rust .= "];\n\n/// The models whose `getIncrementing()` is true.\npub static INCREMENTING: &[&str] = &[\n";
foreach ($models as $class => $info) if ($info['incrementing']) $rust .= '    '.rustString($class).",\n";
$rust .= "];\n\n/// What a model's `\$with` loads with every query of it: class and relation.\npub static EAGER: &[(&str, &str)] = &[\n";
foreach (array_keys($models) as $class) foreach ((new ReflectionClass($class))->getDefaultProperties()['with'] ?? [] as $name => $relation)
    $rust .= '    '.rustTuple($class, preg_split('/[.:]/', is_string($name) ? $name : (string) $relation)[0]).",\n";
$rust .= "];\n\n$functions}\n";
file_put_contents($output, $rust);
$kept->save();
fwrite(STDOUT, sprintf("Wrote %d models, %d factories and %d enum cases and constants to %s\n", count($models), count(array_intersect_key($factories, $models)), count($enums), $output));

/**
 * A class with what the traits of the project give it, as its own. A trait of a package, or one with other names for
 * its methods, stays: the evaluator says that it has none.
 */
function withTraits(T\Class_ $node, string $root, PhpParser\Parser $parser): T\Class_
{
    $node = clone $node;
    $has = static fn (string $kind, string $name): bool => (bool) array_filter($node->stmts, static fn (Node $member): bool => match ($kind) {
        'method' => $member instanceof T\ClassMethod && strtolower($member->name->toString()) === strtolower($name),
        'property' => $member instanceof T\Property && array_filter($member->props, static fn ($property) => $property->name->toString() === $name),
        default => $member instanceof T\ClassConst && array_filter($member->consts, static fn ($constant) => $constant->name->toString() === $name),
    });
    for ($at = 0; $at < count($node->stmts); $at++) {
        $use = $node->stmts[$at];
        if (!$use instanceof T\TraitUse || $use->adaptations) continue;
        $left = [];
        foreach ($use->traits as $trait) {
            $name = $trait->toString();
            // run() without events is of the class: an interface says it.
            if ($name === 'Illuminate\Database\Console\Seeds\WithoutModelEvents') {
                $node->implements[] = new Node\Name\FullyQualified($name);
                continue;
            }
            // Its factory() is what the evaluator's own models have.
            $file = trait_exists($name) ? (string) (new ReflectionClass($name))->getFileName() : '';
            if (!str_starts_with($file, $root.'/') || str_starts_with($file, $root.'/vendor/')) {
                $left[] = $trait;
                continue;
            }
            $found = (new PhpParser\NodeFinder)->findFirst(parsed($file, $parser), static fn (Node $node) => $node instanceof T\Trait_ && $node->namespacedName->toString() === $name);
            foreach ($found?->stmts ?? [] as $member) {
                $own = match (true) {
                    $member instanceof T\ClassMethod => $has('method', $member->name->toString()),
                    $member instanceof T\Property => $has('property', $member->props[0]->name->toString()),
                    $member instanceof T\ClassConst => $has('constant', $member->consts[0]->name->toString()),
                    default => false,
                };
                if (!$own) $node->stmts[] = $member;
            }
        }
        if ($left) {
            $node->stmts[$at] = new T\TraitUse($left);
        } else {
            array_splice($node->stmts, $at--, 1);
        }
    }
    return $node;
}

/**
 * The seeders that the tests name, and those that these call or extend; the classes that the files of
 * database/operations return, for the tests that run one, by the name of the file.
 *
 * @param list<string> $makers the classes that make data, some of them seeders that only another one names
 * @return array<string, string>
 */
function seeders(string $root, string $tests, array $makers, PhpParser\Parser $parser, FactoryTranslator $translator): array
{
    $base = 'Illuminate\Database\Seeder';
    preg_match_all('/\\\\?((?:\w+\\\\)+\w+)/', $tests, $named);
    $wanted = [...array_unique($named[1]), ...$makers, 'Database\Seeders\DatabaseSeeder'];
    $found = [];
    preg_match_all('~operations/([\w-]+)\.php~', $tests, $files);
    // `require database_path("operations/{$name}.php")`: the name is in another place of the test.
    preg_match_all('~\b\d{4}_\d\d_\d\d_\d{6}_\w+~', $tests, $dated);
    foreach (array_unique([...$files[1], ...$dated[0]]) as $name) {
        if (!is_file($file = "$root/database/operations/$name.php")) continue;
        try {
            $tree = tree($file, $parser);
        } catch (PhpParser\Error) {
            continue;
        }
        $node = (new PhpParser\NodeFinder)->findFirst($tree, static fn (Node $node) => $node instanceof T\Return_ && $node->expr instanceof E\New_ && $node->expr->class instanceof T\Class_)?->expr->class;
        if (!$node) continue;
        $node = withTraits($node, $root, $parser);
        $found[$class = 'Operations\\'.preg_replace('/\W/', '_', "_$name")] = $translator->classBody($node, $class);
        foreach ((new PhpParser\NodeFinder)->findInstanceOf([$node], Node\Name\FullyQualified::class) as $one) $wanted[] = $one->toString();
        // What the package's class gives them.
        $parent = $node->extends?->toString();
        if (!$parent || isset($found[$parent]) || !class_exists($parent)) continue;
        $type = (new PhpParser\NodeFinder)->findFirst(parsed((string) (new ReflectionClass($parent))->getFileName(), $parser), static fn (Node $node) => $node instanceof T\Class_ && $node->name && $node->namespacedName->toString() === $parent);
        if ($type) $found[$parent] = $translator->classBody($type, $parent);
    }
    while (($class = array_shift($wanted)) !== null) {
        try {
            if (isset($found[$class]) || str_starts_with($class, 'Tests\\') || !class_exists($class)) continue;
            $file = (string) (new ReflectionClass($class))->getFileName();
            // A class beside them, with the rows of several, is data too.
            if (!str_starts_with($file, is_subclass_of($class, $base) ? $root.'/' : $root.'/database/') || str_starts_with($file, $root.'/vendor/') || is_subclass_of($class, Illuminate\Database\Eloquent\Factories\Factory::class)) continue;
            // Some are of thousands of lines: their trees are not kept.
            $tree = tree($file, $parser);
        } catch (Throwable) {
            continue;
        }
        $node = (new PhpParser\NodeFinder)->findFirst($tree, static fn (Node $node) => $node instanceof T\Class_ && $node->name && $node->namespacedName->toString() === $class);
        if (!$node) continue;
        $node = withTraits($node, $root, $parser);
        $found[$class] = $translator->classBody($node, $class);
        foreach ((new PhpParser\NodeFinder)->findInstanceOf([$node], Node\Name\FullyQualified::class) as $name) $wanted[] = $name->toString();
    }
    ksort($found);
    return $found;
}

/**
 * The data classes of spatie/laravel-data that a model casts to or that the tests or the seeders name, as the package itself reads them:
 * what of each has no Rust form, the same of its toArray(), its constructor, its properties, why `new` of it has none,
 * what the application does with the given array before the package, and the methods that the constructor calls.
 *
 * @param list<string> $names
 * @return array<string, array{string, string, string, list<string>, string, list<string>, array<string, string>}>
 */
function dataClasses(array $names, PhpParser\Parser $parser, FactoryTranslator $translator): array
{
    $found = [];
    if (!class_exists(Spatie\LaravelData\Support\DataConfig::class)) return [];
    $config = app(Spatie\LaravelData\Support\DataConfig::class);
    $package = dirname((string) (new ReflectionClass(Spatie\LaravelData\Data::class))->getFileName());
    while ($name = array_shift($names)) {
        $name = ltrim($name, '\\');
        try {
            if (isset($found[$name]) || !class_exists($name) || !is_subclass_of($name, Spatie\LaravelData\Contracts\BaseData::class)) continue;
            $class = $config->getDataClass($name);
            $type = new ReflectionClass($name);
        } catch (Throwable) {
            continue;
        }
        $gaps = $properties = $methods = [];
        if (($before = beforeData($name, $package, $parser, $translator)) === null) $gaps[] = 'an array that it reads in its own way';
        if ($type->isAbstract()) $gaps[] = 'no objects of its own';
        foreach (['normalizers', 'transform', 'toJson', 'jsonSerialize', 'with', 'from', 'getDataContext', 'defaultWrap', 'rules', 'includeProperties', 'excludeProperties', 'onlyProperties', 'exceptProperties'] as $method) {
            if ($method !== 'rules' && $type->hasMethod($method) && !str_starts_with((string) $type->getMethod($method)->getFileName(), $package.'/')) $gaps[] = "a $method() of its own";
        }
        foreach ($class->methods as $method) if (str_starts_with($method->name, 'from')) $gaps[] = $method->name === 'fromArray' ? OWN_FROM_ARRAY : "a $method->name() of its own";
        foreach ($class->properties as $property) {
            $cast = $property->cast;
            $types = [];
            $own = (new ReflectionProperty($name, $property->name))->getType();
            foreach ($own instanceof ReflectionUnionType ? $own->getTypes() : [$own] as $one) {
                if ($one !== null && !$one instanceof ReflectionNamedType) $gaps[] = "a type of its own in $property->name";
                $types[] = $one instanceof ReflectionNamedType ? ltrim($one->getName(), '?') : 'mixed';
            }
            $types = array_values(array_diff($types, ['null', Spatie\LaravelData\Optional::class]));
            foreach ($types as $one) {
                if (is_subclass_of($one, Spatie\LaravelData\Contracts\BaseData::class)) $names[] = $one;
                elseif (!is_subclass_of($one, BackedEnum::class) && !in_array($one, ['int', 'float', 'string', 'bool', 'array', 'mixed'], true)) $gaps[] = "a $one in $property->name";
            }
            if ($cast && get_class($cast) !== Spatie\LaravelData\Casts\EnumCast::class && triesEnum($cast, $property, $types)) $types = ["?$types[0]"];
            elseif ($cast && get_class($cast) !== Spatie\LaravelData\Casts\EnumCast::class || $property->transformer) {
                // The package runs neither for null, so only a value needs PHP.
                if ($property->hasDefaultValue && $property->defaultValue !== null) $gaps[] = "a cast in $property->name";
                else $types[] = '!cast';
            }
            if (is_int($property->inputMappedName) || is_int($property->outputMappedName) || str_contains($property->inputMappedName ?? '', '.') || str_contains($property->outputMappedName ?? '', '.') ||
                $property->computed || $property->hidden || $property->autoLazy !== null || $property->type->kind->isDataCollectable() && $types !== ['array']) $gaps[] = "a rule for $property->name";
            $items = $property->type->kind->isDataCollectable() ? (string) $property->type->dataClass : '';
            if ($items !== '') $names[] = $items;
            if (config('data.features.cast_and_transform_iterables') && ($property->type->iterableItemType ?? null)) $gaps[] = "items with a type in $property->name";
            $default = 'None';
            if ($property->hasDefaultValue) {
                $value = $property->defaultValue instanceof BackedEnum ? $property->defaultValue->value : $property->defaultValue;
                if ($value instanceof Spatie\LaravelData\Optional) $default = 'Some("optional")';
                // `new Options` of another data class, which its own values make again.
                elseif ($value instanceof Spatie\LaravelData\Data && $value::from($value->toArray()) == $value) $default = 'Some('.rustString('new '.$value::class.' '.json_encode($value->toArray(), PLAIN_JSON | JSON_THROW_ON_ERROR)).')';
                elseif (plainValue($value)) $default = 'Some('.rustString(json_encode($value, PLAIN_JSON | JSON_THROW_ON_ERROR)).')';
                else $gaps[] = "the default of $property->name";
            }
            // The package says no default for one that is Optional, and `new` takes it from the constructor.
            if ($default === 'None') foreach ($type->getConstructor()?->getParameters() ?? [] as $param)
                if ($param->getName() === $property->name && $param->isDefaultValueAvailable() && $param->getDefaultValue() instanceof Spatie\LaravelData\Optional) $default = 'Some("optional")';
            $properties[] = '('.rustString($property->name).', &['.implode(', ', array_map(rustString(...), $types)).'], '.($property->type->isOptional ? 'true' : 'false').', '.($property->type->isNullable ? 'true' : 'false').", $default, [".implode(', ', array_map(rustString(...), [$property->inputMappedName ?? '', $property->outputMappedName ?? '', $items])).'])';
        }
        // What the constructor does besides taking its properties.
        $constructor = '';
        $method = $type->getConstructor();
        // `new` gives the parameters in their order, and leaves the casts and the names of the package aside.
        $new = array_values(array_filter($gaps, static fn (string $gap) => str_starts_with($gap, 'the default of ') || str_starts_with($gap, 'a type of its own') || $gap === 'no objects of its own'));
        if (!$method || array_map(static fn (ReflectionParameter $param) => $param->getName(), $method->getParameters()) !== $class->properties->keys()->all()) $new[] = 'a parameter that is no property';
        if ($method && $method->getFileName() !== false) {
            $node = methodNode($method, $parser);
            foreach ($node?->params ?? [] as $param) if (!$param->isPromoted()) $gaps[] = 'a parameter that is no property';
            if ($node?->stmts) {
                // It gets the object that has its properties already, and then what each one was given.
                $constructor = $translator->portable('case', $node->params, $node->stmts, $name) ?? '';
                if ($constructor === '' || array_map(static fn (Node\Param $param) => $param->var->name, $node->params) !== $class->properties->keys()->all()) $gaps[] = $new[] = 'a constructor that does more';
                for ($code = [$constructor]; ($one = array_pop($code)) !== null;) {
                    preg_match_all('/\$case->(\w+)\(/', $one, $called);
                    foreach (array_unique($called[1]) as $own) {
                        if (isset($methods[$own]) || !$type->hasMethod($own) || $type->getMethod($own)->isPublic() || !($body = methodNode($type->getMethod($own), $parser))) continue;
                        if (($source = $translator->portable('case', $body->params, $body->stmts ?? [], $name)) !== null) $code[] = $methods[$own] = $source;
                    }
                }
            }
        }
        // The data that they make in turn.
        preg_match_all('/\\\\((?:\w+\\\\)+\w+)/', implode("\n", [$constructor, ...$before ?? [], ...$methods]), $made);
        array_push($names, ...$made[1]);
        // A toArray() of the class that keeps the answer or writes it another way: PHP says whether it is the package's.
        $array = '';
        if (!str_starts_with((string) $type->getMethod('toArray')->getFileName(), $package.'/')) {
            $sample = [];
            foreach ($class->properties as $property) {
                $own = (new ReflectionProperty($name, $property->name))->getType();
                $kind = array_values(array_filter($own instanceof ReflectionUnionType ? $own->getTypes() : [$own], static fn ($one) => !in_array($one?->getName(), ['null', Spatie\LaravelData\Optional::class], true)))[0] ?? null;
                $kind = $kind?->getName();
                $value = match (true) {
                    $kind === 'int' => 7, $kind === 'float' => 1.5, $kind === 'bool' => true, $kind === 'string' => 'x', $kind === 'array' => ['a' => ['b' => 1]],
                    $kind !== null && is_subclass_of($kind, BackedEnum::class) => $kind::cases()[0]->value,
                    default => null,
                };
                if ($value !== null) $sample[$property->name] = $value;
            }
            try {
                foreach ([[], $sample] as $given) {
                    $made = $name::from($given);
                    if ($made->toArray() !== $made->transform() || $made->toArray() !== $made->transform()) $array = 'its own toArray()';
                }
            } catch (Throwable) {
                $array = 'its own toArray()';
            }
        }
        $found[$name] = [array_values(array_unique($gaps)), $array, $constructor, $properties, implode(', ', $new), $before ?? [], $methods];
    }
    ksort($found);
    return $found;
}

/**
 * What a data class does with the array that it is made from before the package does: its prepareForPipeline(), and the
 * pipes that it puts in front of those of the package, as functions of the array and of the class. Null for another pipeline.
 *
 * @return list<string>|null
 */
function beforeData(string $name, string $package, PhpParser\Parser $parser, FactoryTranslator $translator): ?array
{
    $own = static fn (ReflectionMethod $method): bool => !str_starts_with((string) $method->getFileName(), $package.'/');
    $before = [];
    try {
        $prepare = new ReflectionMethod($name, 'prepareForPipeline');
        if ($own($prepare)) {
            if (!($node = methodNode($prepare, $parser)) || count($node->params) !== 1) return null;
            $before[] = $translator->portable('case', $node->params, $node->stmts ?? [], $name, true);
        }
        if ($own(new ReflectionMethod($name, 'pipeline'))) {
            $read = static fn (Spatie\LaravelData\DataPipeline $pipeline, string $what): array => (new ReflectionProperty(Spatie\LaravelData\DataPipeline::class, $what))->getValue($pipeline);
            [$pipeline, $usual] = [$name::pipeline(), (new class extends Spatie\LaravelData\Data {})::pipeline()];
            $pipes = $read($pipeline, 'pipes');
            $first = count($pipes) - count($read($usual, 'pipes'));
            if ($first < 0 || array_slice($pipes, $first) !== $read($usual, 'pipes') || $read($pipeline, 'normalizers') !== $read($usual, 'normalizers')) return null;
            foreach (array_slice($pipes, 0, $first) as $pipe) {
                if (!is_string($pipe) || !($node = methodNode(new ReflectionMethod($pipe, 'handle'), $parser)) || count($node->params) !== 4) return null;
                [$payload, $class, $properties, $context] = $node->params;
                // What was given and the context say more than an array does.
                foreach ((new PhpParser\NodeFinder)->findInstanceOf($node->stmts ?? [], E\Variable::class) as $variable) if (in_array($variable->name, [$payload->var->name, $context->var->name, 'this'], true)) return null;
                $before[] = $translator->portable('case', [$properties, $class], $node->stmts ?? [], $pipe, true);
            }
        }
    } catch (Throwable) {
        return null;
    }
    return in_array(null, $before, true) ? null : $before;
}

/**
 * Whether a cast of the application gives the case of a value and null for any other value, as tryFrom() of the enum.
 *
 * @param list<string> $types
 */
function triesEnum(object $cast, Spatie\LaravelData\Support\DataProperty $property, array $types): bool
{
    if (count($types) !== 1 || !is_subclass_of($types[0], BackedEnum::class) || !$property->type->isNullable) return false;
    try {
        $context = Spatie\LaravelData\Support\Creation\CreationContextFactory::createFromConfig(Spatie\LaravelData\Data::class)->get();
        $given = static fn (mixed $value) => $cast->cast($property, $value, [], $context);
        foreach ($types[0]::cases() as $case) if ($given($case->value) !== $case || $given($case) !== $case) return false;
        // A number for an enum of texts, or the other way round, is an error of PHP.
        $others = (string) (new ReflectionEnum($types[0]))->getBackingType() === 'string' ? ['', ' no case '] : [-987654321];
        foreach ([...$others, 1.5, true, false, [], ['a' => 1]] as $other) if ($given($other) !== null) return false;
        return true;
    } catch (Throwable) {
        return false;
    }
}

/** The code of a file, with whole names. What stands for its place knows which one it is, wherever it goes. */
function tree(string $file, PhpParser\Parser $parser): array
{
    $tree = (new NodeTraverser(new NameResolver))->traverse($parser->parse((string) file_get_contents($file)) ?? []);
    foreach ((new PhpParser\NodeFinder)->find($tree, static fn (Node $node) => $node instanceof Node\Scalar\MagicConst\Dir || $node instanceof Node\Scalar\MagicConst\File) as $node) $node->setAttribute('file', $file);
    return $tree;
}

/**
 * What a file names, without what any of it is: its names, its constants, and what it reads or calls that testUses()
 * looks for, each once. Null for one that PHP can't read.
 *
 * @return ?array{names: list<string>, constants: list<T\Const_>, reads: list<Node>}
 */
function said(string $file, PhpParser\Parser $parser, Kept $kept): ?array
{
    return $kept->of('said', $file, static function () use ($file, $parser): ?array {
        try {
            $tree = tree($file, $parser);
        } catch (PhpParser\Error) {
            return null;
        }
        $finder = new PhpParser\NodeFinder;
        $dumper = new PhpParser\NodeDumper;
        $names = $constants = $reads = [];
        foreach ($finder->find($tree, static fn (Node $node) => $node instanceof Node\Name || $node instanceof T\Const_ ||
            $node instanceof E\ConstFetch || $node instanceof E\ClassConstFetch || $node instanceof E\PropertyFetch && $node->var instanceof E\FuncCall ||
            $node instanceof E\CallLike || $node instanceof T\Catch_) as $node) {
            if ($node instanceof Node\Name) {
                // Of two classes with one short name, calledOnNamed() takes the last.
                $name = $node->toString();
                unset($names[$name]);
                $names[$name] = true;
                continue;
            }
            if ($node instanceof T\Const_) {
                $constants[] = $node;
                continue;
            }
            $node = match (true) {
                $node instanceof T\Catch_ => new T\Catch_($node->types),
                !$node instanceof E\CallLike || namedArguments($node) => $node,
                // Without a named argument only the class of `new` is asked for.
                $node instanceof E\New_ && $node->class instanceof Node\Name => new E\New_($node->class),
                default => null,
            };
            if ($node) $reads[$dumper->dump($node)] ??= $node;
        }
        return ['names' => array_map(strval(...), array_keys($names)), 'constants' => $constants, 'reads' => array_values($reads)];
    });
}

/** @return list<string> */
function namedArguments(E\CallLike $node): array
{
    return array_map(static fn (Node\Arg $arg) => $arg->name->toString(), array_values(array_filter($node->getRawArgs(), static fn ($arg) => $arg instanceof Node\Arg && $arg->name !== null)));
}

/** The code of a file of the application that is asked for again: its tree is kept. */
function parsed(string $file, PhpParser\Parser $parser): array
{
    static $known = [];
    return $known[$file] ??= tree($file, $parser);
}

/** The code of a method, wherever its class takes it from. */
function methodNode(ReflectionMethod $method, PhpParser\Parser $parser): ?T\ClassMethod
{
    static $known = [];
    $file = (string) $method->getFileName();
    if (!isset($known[$file])) {
        $known[$file] = [];
        foreach ((new PhpParser\NodeFinder)->findInstanceOf(parsed($file, $parser), T\ClassMethod::class) as $node) $known[$file][$node->name->toString().':'.$node->getEndLine()] ??= $node;
    }
    return $known[$file][$method->name.':'.$method->getEndLine()] ?? null;
}

/** Whether all that a method does is `return $this->getConnection()->transaction(fn () => parent::save($options));`, with its own name and parameters. */
function onlyWraps(T\ClassMethod $method): bool
{
    $one = static fn (array $stmts) => count($stmts) === 1 && $stmts[0] instanceof T\Return_ ? $stmts[0]->expr : null;
    $call = $one($method->stmts ?? []);
    $connection = $call instanceof E\MethodCall && $call->name instanceof Node\Identifier && $call->name->toString() === 'transaction' && count($call->getArgs()) === 1 ? $call->var : null;
    if (!$connection instanceof E\MethodCall || !$connection->name instanceof Node\Identifier || $connection->name->toString() !== 'getConnection' || $connection->args ||
        !$connection->var instanceof E\Variable || $connection->var->name !== 'this') return false;
    $inside = $call->getArgs()[0]->value;
    $parent = $inside instanceof E\ArrowFunction ? $inside->expr : ($inside instanceof E\Closure ? $one($inside->stmts) : null);
    return $parent instanceof E\StaticCall && isParent($parent->class) && $parent->name instanceof Node\Identifier &&
        $parent->name->toString() === $method->name->toString() && !$parent->isFirstClassCallable() &&
        array_map(static fn ($given) => !$given->unpack && !$given->name && $given->value instanceof E\Variable ? $given->value->name : null, $parent->getArgs()) ===
        array_map(static fn ($param) => $param->var instanceof E\Variable && !$param->variadic ? $param->var->name : '', $method->params);
}

/** @return array<string, string> what the application wrote for a model, but its scopes, accessors and the relations that need no argument. */
function modelMethods(string $class, PhpParser\Parser $parser, FactoryTranslator $translator, Kept $kept): array
{
    $found = [];
    $app = app_path().'/';
    // An enum has a line or more for each of its cases.
    $most = enum_exists($class) ? 400 : 60;
    foreach ((new ReflectionClass($class))->getMethods() as $method) {
        $file = (string) $method->getFileName();
        $type = $method->getReturnType();
        if ($method->isAbstract() || !str_starts_with($file, $app) || $method->getEndLine() - $method->getStartLine() > $most || str_starts_with($method->name, '__') ||
            preg_match('/^scope[A-Z]|^(boot|booted|booting|casts|newFactory|newEloquentBuilder|newCollection)$|^(get|set)\w+Attribute$/', $method->name) ||
            relationType($method) !== '' && !$method->getNumberOfRequiredParameters() || $type instanceof ReflectionNamedType && is_a($type->getName(), Illuminate\Database\Eloquent\Casts\Attribute::class, true) ||
            $method->getAttributes('Illuminate\Database\Eloquent\Attributes\Scope')) {
            // One that has no Rust form is here without its source: the column alone isn't what PHP reads.
            if (($get = reads($method, $class)) !== null) $found[$get[0]] = accessor($method, $class, $parser, $translator, $kept) ?? '';
            if (($column = changes($method, $class)) !== null) $found["set:$column"] = mutator($method, $class, $parser, $translator, $kept) ?? '';
            if (in_array($method->name, OVERRIDDEN, true) && !$method->isAbstract() && str_starts_with($file, $app)) $found[$method->name] = '';
            continue;
        }
        // One that only puts Eloquent's in a transaction of its connection writes the same: Eloquent's answers it. Any other
        // is here without its source when it has no Rust form: Eloquent's would write another row.
        $overrides = in_array($method->name, OVERRIDDEN, true) && !$method->isStatic();
        if ($overrides && ($node = methodNode($method, $parser)) && onlyWraps($node)) continue;
        $source = $kept->method('method', $method, $class, $translator, static fn (): ?string => ($node = methodNode($method, $parser)) ? $translator->portable('model', $node->params, $node->stmts ?? [], $class, $method->isStatic()) : null);
        if ($overrides) $source ??= '';
        if ($source !== null) $found[($method->isStatic() ? '::' : '').$method->name] = $source;
    }
    return $found;
}

/** @return array<string, string> the enum, or `array`, that each method of the application's class says it gives. */
function returned(string $class): array
{
    $found = [];
    if (is_subclass_of($class, Illuminate\Database\Eloquent\Model::class)) foreach ((new ReflectionClass($class))->getMethods() as $method) {
        $type = ($get = reads($method, $class)) ? $get[1]?->getReturnType() : null;
        if ($type instanceof ReflectionNamedType && is_subclass_of($type->getName(), BackedEnum::class)) $found[$get[0]] = $type->getName();
    }
    foreach ((new ReflectionClass($class))->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
        $type = $method->getReturnType();
        // `$x->map()` of a test is more likely of a collection than of a model that has one too.
        if (!$type instanceof ReflectionNamedType || !str_starts_with((string) $method->getFileName(), app_path().'/') || !$method->isStatic() && method_exists(Illuminate\Support\Collection::class, $method->name)) continue;
        $name = in_array($type->getName(), ['self', 'static'], true) ? $class : $type->getName();
        if ($name === 'array' || is_subclass_of($name, BackedEnum::class)) $found[($method->isStatic() ? '::' : '').$method->name] = $name;
    }
    return $found;
}

/** @return array<string, string> the enum, `array`, `collection` or `date` that each method of a service says it gives. */
function serviceReturns(string $class): array
{
    $found = [];
    foreach ((new ReflectionClass($class))->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
        $type = $method->getReturnType();
        // A call is read without its class: a name that a collection or a query also has says nothing.
        $shared = [Illuminate\Support\Collection::class, Illuminate\Database\Eloquent\Builder::class, Illuminate\Database\Query\Builder::class];
        if (!$type instanceof ReflectionNamedType || !str_starts_with((string) $method->getFileName(), app_path().'/') ||
            !$method->isStatic() && array_filter($shared, static fn (string $other) => method_exists($other, $method->name))) continue;
        $name = $type->getName();
        $kind = match (true) {
            $name === 'array', enum_exists($name) => $name,
            is_a($name, Illuminate\Support\Enumerable::class, true) => 'collection',
            is_a($name, DateTimeInterface::class, true) => 'date',
            default => null,
        };
        if ($kind !== null) $found[($method->isStatic() ? '::' : '').$method->name] = $kind;
    }
    return $found;
}

/**
 * The name `get:column` of what a method of a model reads, and the function that does, when the method is an accessor of the application.
 *
 * @return array{string, ReflectionFunctionAbstract|null}|null
 */
function reads(ReflectionMethod $method, string $class): ?array
{
    if ($method->isStatic() || $method->isAbstract() || !str_starts_with((string) $method->getFileName(), app_path().'/')) return null;
    if (preg_match('/^get(\w+)Attribute$/', $method->name, $name)) return ['get:'.Illuminate\Support\Str::snake($name[1]), $method];
    $type = $method->getReturnType();
    if (!$type instanceof ReflectionNamedType || !is_a($type->getName(), Illuminate\Database\Eloquent\Casts\Attribute::class, true)) return null;
    $get = 'get:'.Illuminate\Support\Str::snake($method->name);
    try {
        $read = $method->invoke(new $class)->get;
        return $read === null ? null : [$get, $read instanceof Closure ? new ReflectionFunction($read) : null];
    } catch (Throwable) {
        return [$get, null];
    }
}

/** The function that reads an accessor: `getNameAttribute($value)`, or the one that Attribute::get() and make() have. */
function accessor(ReflectionMethod $method, string $class, PhpParser\Parser $parser, FactoryTranslator $translator, Kept $kept): ?string
{
    $file = (string) $method->getFileName();
    $old = preg_match('/^get\w+Attribute$/', $method->name) === 1;
    $type = $method->getReturnType();
    if ($method->isStatic() || !str_starts_with($file, app_path().'/') || !$old && !($type instanceof ReflectionNamedType && is_a($type->getName(), Illuminate\Database\Eloquent\Casts\Attribute::class, true))) return null;
    return $kept->method('accessor', $method, $class, $translator, static fn (): ?string => ($node = methodNode($method, $parser)) ? accessorSource($node, $class, $old, $translator) : null);
}

function accessorSource(T\ClassMethod $node, string $class, bool $old, FactoryTranslator $translator, string $end = 'get'): ?string
{
    if ($old) return $translator->portable('model', $node->params, $node->stmts ?? [], $class);
    $made = count($node->stmts ?? []) === 1 && $node->stmts[0] instanceof T\Return_ ? $node->stmts[0]->expr : null;
    // The evaluator reads it again each time, which is what this asks.
    if ($made instanceof E\MethodCall && $made->name instanceof Node\Identifier && $made->name->toString() === 'withoutObjectCaching') $made = $made->var;
    if ((!$made instanceof E\StaticCall && !$made instanceof E\New_) || !$made->class instanceof Node\Name || ltrim($made->class->toString(), '\\') !== Illuminate\Database\Eloquent\Casts\Attribute::class) return null;
    if ($made instanceof E\StaticCall && (!$made->name instanceof Node\Identifier || !in_array($made->name->toString(), [$end, 'make'], true))) return null;
    $get = null;
    // `Attribute::set()` takes only its own function, and the others both.
    $places = $made instanceof E\StaticCall && $made->name instanceof Node\Identifier && $made->name->toString() === $end ? [$end] : ['get', 'set'];
    foreach ($made->getArgs() as $index => $arg) if (($arg->name?->toString() ?? $places[$index] ?? '') === $end) $get = $arg->value;
    if (!$get instanceof E\ArrowFunction && !$get instanceof E\Closure || $get instanceof E\Closure && $get->uses) return null;
    return $translator->portable('model', $get->params, $get->getStmts(), $class);
}

/** The column whose value a method of a model changes before the model has it, when the method is a mutator of the application. */
function changes(ReflectionMethod $method, string $class): ?string
{
    if ($method->isStatic() || $method->isAbstract() || !str_starts_with((string) $method->getFileName(), app_path().'/')) return null;
    if (preg_match('/^set(\w+)Attribute$/', $method->name, $name)) return Illuminate\Support\Str::snake($name[1]);
    $type = $method->getReturnType();
    if (!$type instanceof ReflectionNamedType || !is_a($type->getName(), Illuminate\Database\Eloquent\Casts\Attribute::class, true)) return null;
    $column = Illuminate\Support\Str::snake($method->name);
    try {
        return $method->invoke(new $class)->set === null ? null : $column;
    } catch (Throwable) {
        return $column;
    }
}

/**
 * The function that a mutator is: `setNameAttribute($value)`, or the one that Attribute::set() and make() have. Both take
 * the value and the attributes of the model; the first gives the attributes as it leaves them.
 */
function mutator(ReflectionMethod $method, string $class, PhpParser\Parser $parser, FactoryTranslator $translator, Kept $kept): ?string
{
    $old = preg_match('/^set\w+Attribute$/', $method->name) === 1;
    return $kept->method('mutator', $method, $class, $translator, static function () use ($method, $class, $parser, $translator, $old): ?string {
        if (!$node = methodNode($method, $parser)) return null;
        return $old ? mutatorSource($node, $class, $translator) : accessorSource($node, $class, false, $translator, 'set');
    });
}

function mutatorSource(T\ClassMethod $node, string $class, FactoryTranslator $translator): ?string
{
    if (count($node->params) !== 1 || $node->params[0]->byRef || $node->params[0]->variadic) return null;
    $visitor = new class extends PhpParser\NodeVisitorAbstract {
        public bool $whole = true;
        private int $within = 0;

        public function enterNode(Node $node)
        {
            if ($node instanceof Node\FunctionLike) $this->within++;
            // What it changes in the model by another way than its attributes would be lost.
            $written = $node instanceof E\Assign || $node instanceof E\AssignOp || $node instanceof E\AssignRef || $node instanceof E\PreInc || $node instanceof E\PreDec || $node instanceof E\PostInc || $node instanceof E\PostDec ? $node->var : null;
            while ($written instanceof E\ArrayDimFetch) $written = $written->var;
            if ($written instanceof E\PropertyFetch && !self::isAttributes($written) || $node instanceof E\AssignRef || $node instanceof T\Unset_ ||
                $node instanceof E\Variable && $node->name === 'attributes' ||
                $node instanceof E\MethodCall && (!$node->name instanceof Node\Identifier || preg_match('/^(set|fill|forceFill|mergeAttributes|syncOriginal|unset|save|update)/', $node->name->toString())) ||
                self::isAttributes($node) && $this->within) $this->whole = false;
            return null;
        }

        public function leaveNode(Node $node)
        {
            if ($node instanceof Node\FunctionLike) $this->within--;
            if (self::isAttributes($node)) return new E\Variable('attributes');
            if (!$node instanceof T\Return_ || $this->within) return null;
            // Nobody reads what it returns.
            $given = new T\Return_(new E\Variable('attributes'));
            return $node->expr === null ? $given : [new T\Expression($node->expr), $given];
        }

        private static function isAttributes(Node $node): bool
        {
            return $node instanceof E\PropertyFetch && $node->var instanceof E\Variable && $node->var->name === 'this' && $node->name instanceof Node\Identifier && $node->name->toString() === 'attributes';
        }
    };
    $stmts = (new NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor, $visitor))->traverse($node->stmts ?? []);
    if (!$visitor->whole) return null;
    return $translator->portable('model', [...$node->params, new Node\Param(new E\Variable('attributes'))], [...$stmts, new T\Return_(new E\Variable('attributes'))], $class);
}

/** Which of Laravel's uuids a new one is: only orderedUuid() begins with the time in ticks of 10 microseconds, and the order of the rows depends on it. */
function uuidKind(string $key): string
{
    if ($key[14] !== '4') return 'uuid';
    return abs(hexdec(substr(str_replace('-', '', $key), 0, 12)) - microtime(true) * 100000) < 100000 * 60 ? 'ordered uuid' : 'uuid4';
}

/** The kind of key that newUniqueId() of a model gives, whatever trait it comes from. */
function ownKey(Illuminate\Database\Eloquent\Model $model): ?string
{
    try {
        if (!method_exists($model, 'newUniqueId') || !in_array($model->getKeyName(), $model->uniqueIds(), true)) return null;
        $key = $model->newUniqueId();
        return match (true) {
            Illuminate\Support\Str::isUuid($key) => uuidKind($key),
            Illuminate\Support\Str::isUlid($key) => 'ulid',
            default => null,
        };
    } catch (Throwable) {
        return null;
    }
}

/**
 * @param array<string, string> $testClasses
 * @return array{list<string>, array<string, string>}|null the classes and traits of a test case, and its properties
 */
function testCase(string $class, array $testClasses): ?array
{
    try {
        // A trait too: a file gives it to its cases with uses().
        $trait = trait_exists($class);
        if (!$trait && (!class_exists($class) || !is_subclass_of($class, PHPUnit\Framework\TestCase::class))) return null;
        $order = $properties = [];
        for ($type = new ReflectionClass($class); $type && isset($testClasses[$type->getName()]); $type = $type->getParentClass()) {
            $order[] = $type->getName();
            $traits = $type->getTraitNames();
            while ($trait = array_shift($traits)) {
                if (!isset($testClasses[$trait]) || in_array($trait, $order, true)) continue;
                $order[] = $trait;
                $traits = [...$traits, ...(new ReflectionClass($trait))->getTraitNames()];
            }
        }
        $type = new ReflectionClass($class);
        foreach ($type->getDefaultProperties() as $name => $value) {
            $property = $type->getProperty($name);
            if ($property->isStatic() || !$property->hasDefaultValue() || !isset($testClasses[$property->getDeclaringClass()->getName()]) || !plainValue($value)) continue;
            $properties[$name] = json_encode($value, PLAIN_JSON | JSON_THROW_ON_ERROR);
        }
        return [$order, $properties];
    } catch (Throwable) {
        return null;
    }
}

/**
 * `uses(...)->beforeEach(...)->in('Feature/Orders')` of tests/Pest.php and of the files that it loads out of any function.
 *
 * @return list<array{list<string>, list<string|null>, string}>
 */
function folderHooks(string $root, PhpParser\Parser $parser, FactoryTranslator $translator): array
{
    $literal = static function (?Node $path, string $folder) use (&$literal): ?string {
        return match (true) {
            $path instanceof Node\Scalar\String_ => $path->value,
            $path instanceof Node\Scalar\MagicConst\Dir => $folder,
            $path instanceof E\BinaryOp\Concat => ($left = $literal($path->left, $folder)) === null || ($right = $literal($path->right, $folder)) === null ? null : $left.$right,
            default => null,
        };
    };
    $found = $read = [];
    $files = ["$root/tests/Pest.php"];
    while ($file = array_shift($files)) {
        $file = (string) realpath($file);
        if (!is_file($file) || isset($read[$file])) continue;
        $read[$file] = true;
        try {
            $tree = parsed($file, $parser);
        } catch (PhpParser\Error) {
            continue;
        }
        while ($statement = array_shift($tree)) {
            if ($statement instanceof T\Namespace_) array_unshift($tree, ...$statement->stmts);
            if (!$statement instanceof T\Expression) continue;
            if ($statement->expr instanceof E\Include_ && ($loaded = $literal($statement->expr->expr, dirname($file))) !== null) $files[] = $loaded;
            $hooks = $targets = [];
            for ($call = $statement->expr; $call instanceof E\MethodCall && $call->name instanceof Node\Identifier; $call = $call->var) {
                if ($call->name->toString() === 'beforeEach' && $call->args) array_unshift($hooks, $call->args[0]->value);
                if ($call->name->toString() !== 'in') continue;
                foreach ($call->args as $arg) {
                    $target = $literal($arg->value, dirname($file));
                    // One that is not a text could be of any file: its cases know that they miss it.
                    $targets = [...$targets, ...($target === null ? ["$root/tests"] : array_map(realpath(...), glob(str_starts_with($target, '/') ? $target : dirname($file)."/$target") ?: []))];
                    if ($target === null) $hooks = [null];
                }
            }
            if (!$hooks || !$targets || !$call instanceof E\FuncCall || !$call->name instanceof Node\Name || !in_array($call->name->toString(), ['uses', 'pest'], true)) continue;
            $targets = array_map(static fn (string $target) => ltrim(substr($target, strlen((string) realpath($root))), '/'), $targets);
            foreach ($hooks as $hook) {
                $line = ltrim(substr($file, strlen((string) realpath($root))), '/').':'.($hook ?? $statement)->getStartLine();
                if (!$hook instanceof E\Closure && !$hook instanceof E\ArrowFunction || $hook instanceof E\Closure && $hook->uses) {
                    $found[] = [$targets, [null], $line];
                    continue;
                }
                if (!$body = array_values(array_filter($hook->getStmts(), static fn (Node $node) => !ofProcess($node)))) continue;
                // Each statement alone, so that one that is not read leaves the others: those that share a variable go together.
                $shares = (new PhpParser\NodeFinder)->findFirst($body, static fn (Node $node) => $node instanceof T\Return_ && $hook instanceof E\Closure || $node instanceof E\Assign && $node->var instanceof E\Variable && $node->var->name !== 'this');
                $found[] = [$targets, array_map(static fn (array $part) => $translator->portable('case', [], $part), $shares ? [$body] : array_map(static fn (Node $one) => [$one], $body)), $line];
            }
        }
    }
    return $found;
}

/** @return array<string, string> the methods that a class or a trait of the tests writes. */
function testMethods(string $class, string $file, PhpParser\Parser $parser, FactoryTranslator $translator): array
{
    $found = [];
    try {
        $type = (new PhpParser\NodeFinder)->findFirst(parsed($file, $parser), static fn (Node $node) => ($node instanceof T\Class_ || $node instanceof T\Trait_) && $node->name && $node->namespacedName->toString() === $class);
    } catch (PhpParser\Error) {
        return [];
    }
    $methods = $type?->getMethods() ?? [];
    // Those of a trait that the application has out of tests/, which the evaluator finds nowhere else. A class that is
    // not the first of its file has no file that the autoloader knows.
    foreach ($type && (class_exists($class) || trait_exists($class)) ? class_uses_recursive($class) : [] as $trait) {
        $from = (string) (new ReflectionClass($trait))->getFileName();
        if (str_contains($from, '/vendor/') || str_contains($from, '/tests/')) continue;
        $written = (new PhpParser\NodeFinder)->findFirst(parsed($from, $parser), static fn (Node $node) => $node instanceof T\Trait_ && $node->namespacedName->toString() === $trait);
        foreach ($written?->getMethods() ?? [] as $method) if (!$type->getMethod($method->name->toString())) $methods[] = $method;
    }
    foreach ($methods as $method) {
        $name = $method->name->toString();
        if ($method->stmts === null || str_starts_with($name, '__') || $name === 'tearDown') continue;
        // The one of Laravel makes the application, which is there.
        $statements = $name !== 'setUp' ? $method->stmts : array_values(array_filter($method->stmts, static fn (Node $node) => !($node instanceof T\Expression && $node->expr instanceof E\StaticCall && $node->expr->class instanceof Node\Name && $node->expr->class->toString() === 'parent' && $node->expr->name instanceof Node\Identifier && $node->expr->name->toString() === 'setUp')));
        if (($source = $translator->portable('case', $method->params, $statements, $class, $method->isStatic())) !== null) $found[($method->isStatic() ? '::' : '').$name] = $source;
    }
    return $found;
}

/**
 * The classes that make the data of the tests outside of tests/: those of database/ but its factories and its
 * migrations, and those of the folders and files of the application that `[rust] data` names. Only the ones that the tests or a
 * factory name, and the ones that these name in turn.
 *
 * @return array<string, string> the file of each class
 */
function dataMakers(string $root, PhpParser\Parser $parser, Kept $kept): array
{
    $known = [];
    $files = static function (string $folder, string $but = '/^$/') use ($root): array {
        if (is_file("$root/$folder")) return ["$root/$folder"];
        if (!is_dir("$root/$folder")) return [];
        $found = [];
        foreach (phpFiles("$root/$folder") as $file) {
            if (!preg_match($but, substr($file->getPathname(), strlen("$root/$folder")))) $found[] = $file->getPathname();
        }
        sort($found);
        return $found;
    };
    $folders = json_decode((string) getenv('LARAVEL_TEST_DATA_FOLDERS'), true) ?: [];
    foreach ([...$files('database', '#^/(factories|migrations)/#'), ...array_merge([], ...array_map($files, $folders))] as $file) {
        $source = (string) file_get_contents($file);
        if (preg_match('/^namespace\s+([^;]+);/m', $source, $namespace) &&
            preg_match_all('/^(?:final\s+|abstract\s+|readonly\s+)*class\s+(\w+)/m', $source, $declared)) foreach ($declared[1] as $class) $known[$namespace[1].'\\'.$class] = $file;
    }
    $named = static fn (string $file): array => array_intersect_key($known, array_flip(said($file, $parser, $kept)['names'] ?? []));
    $found = [];
    for ($next = [...$files('tests'), ...$files('database/factories'), ...$files('database/seeders/DatabaseSeeder.php')]; $next; $next = $more) {
        $more = [];
        foreach ($next as $file) foreach (array_diff_key($named($file), $found) as $class => $path) $more[] = $found[$class] = $path;
    }
    return $found;
}

/**
 * `app(Service::class)->table`, a public property that has its value from its declaration: `Service->table` and the
 * value. None when a class of the object writes it, or the container may give another object.
 *
 * @return array{string, mixed}|null
 */
function declaredProperty(E\PropertyFetch $node): ?array
{
    $made = $node->var;
    if (!$node->name instanceof Node\Identifier || !$made instanceof E\FuncCall || !$made->name instanceof Node\Name || !in_array($made->name->getLast(), ['app', 'resolve'], true) || count($made->args) !== 1) return null;
    $class = $made->args[0] instanceof Node\Arg ? $made->args[0]->value : null;
    if (!$class instanceof E\ClassConstFetch || !$class->class instanceof Node\Name || !$class->name instanceof Node\Identifier || $class->name->toString() !== 'class') return null;
    [$class, $name] = [$class->class->toString(), $node->name->toString()];
    if (!class_exists($class) || app()->bound($class) || !($reflection = new ReflectionClass($class))->isInstantiable() || !$reflection->hasProperty($name)) return null;
    $property = $reflection->getProperty($name);
    if (!$property->isPublic() || $property->isStatic() || !$property->hasDefaultValue()) return null;
    $writes = '/->\s*'.preg_quote($name, '/').'\s*(\[[^\]]*\]\s*)*([-+.*\/?|&%^]{0,2}=(?![=>])|\+\+|--)/';
    for ($above = $reflection; $above; $above = $above->getParentClass() ?: null) {
        foreach ([$above, ...$above->getTraits()] as $part) if ($part->isInternal() || preg_match($writes, (string) file_get_contents((string) $part->getFileName()))) return null;
    }
    return [$class.'->'.$name, $property->getDefaultValue()];
}

/**
 * What the PHP of the tests reads of PHP itself, of the framework and of its own classes.
 *
 * @param array<string, string> $testClasses
 * @param array<string, string> $makers
 * @param list<string> $models
 * @return array{constants: array<string, string>, signatures: array<string, list<array{string, string}>>, exceptions: array<string, array{list<string>, bool}>, collections: array<string, true>, classes: array<string, string>}
 */
function testUses(string $root, array $testClasses, array $makers, PhpParser\Parser $parser, FactoryTranslator $translator, array $models, Kept $kept): array
{
    // What a date answers for the time between two changes with it.
    $carbon = class_exists(Composer\InstalledVersions::class) && Composer\InstalledVersions::isInstalled('nesbot/carbon') ? (int) ltrim((string) Composer\InstalledVersions::getVersion('nesbot/carbon'), 'v') : 0;
    $found = ['constants' => $carbon ? ['the version of Carbon' => (string) $carbon] : [], 'signatures' => [], 'exceptions' => [], 'collections' => [], 'classes' => [], 'functions' => []];
    // Date::use(CarbonImmutable::class): a method like addDay() of now() makes another date, and doesn't change it.
    if (class_exists(Illuminate\Support\DateFactory::class) && (new Illuminate\Support\DateFactory)->now() instanceof DateTimeImmutable) $found['constants']['now() is immutable'] = 'true';
    if (!is_dir($root.'/tests')) return $found;
    $declared = $twice = $values = [];
    $finder = new PhpParser\NodeFinder;
    $json = static fn (mixed $value): string|false => plainValue($value) ? json_encode($value, PLAIN_JSON) : false;
    $exception = static function (string $class) use (&$found): void {
        if (!class_exists($class) || !is_subclass_of($class, Throwable::class)) return;
        $constructor = (new ReflectionClass($class))->getConstructor()?->getDeclaringClass()->getName();
        $found['exceptions'][ltrim($class, '\\')] = [[...array_values(class_parents($class)), ...array_values(class_implements($class))], in_array($constructor, [Exception::class, Error::class], true)];
    };
    $files = iterator_to_array(phpFiles($root.'/tests'), false);
    usort($files, static fn ($a, $b) => strcmp($a->getPathname(), $b->getPathname()));
    foreach ($files as $file) {
        $said = said($file->getPathname(), $parser, $kept);
        if ($said === null) continue;
        // The functions of the files that the tests share. Those of a test's own file come with its cases.
        if (!str_ends_with($file->getFilename(), 'Test.php')) foreach ($finder->findInstanceOf(parsed($file->getPathname(), $parser), T\Function_::class) as $function) {
            $source = $translator->portable('', $function->params, $function->stmts, null, true);
            if ($source !== null) $found['functions'][$function->namespacedName->toString()] ??= $source;
        }
        // A class that a test's file declares for its cases, by what its code says: only running the file loads it.
        elseif (preg_match('/^\s*((final|abstract|readonly)\s+)*class\s+\w/mi', (string) file_get_contents($file->getPathname()))) foreach ($finder->findInstanceOf(parsed($file->getPathname(), $parser), T\Class_::class) as $class) {
            $name = $class->namespacedName?->toString();
            if ($name === null || str_ends_with((string) $class->extends?->toString(), 'TestCase')) continue;
            try {
                $source = $translator->classBody(withTraits($class, $root, $parser), $name);
            } catch (Throwable) {
                continue;
            }
            // Two files that call theirs the same: the evaluator doesn't know which is of its case.
            if (isset($declared[$name]) && $declared[$name] !== $source) $twice[$name] = true;
            $declared[$name] = $source;
        }
        // const LIMIT = 5; of a test's file, which PHP would define when it runs it.
        foreach ($said['constants'] as $constants) foreach ($constants->consts as $constant) {
            try {
                $value = $translator->constant($constant->value);
            } catch (Throwable) {
                continue;
            }
            $name = ($constant->namespacedName ?? $constant->name)->toString();
            if (!defined($name)) define($name, $value);
            if (($value = $json($value)) !== false) $found['constants'][$constant->name->toString()] ??= $value;
        }
        foreach ($said['reads'] as $node) {
            if ($node instanceof T\Catch_) {
                foreach ($node->types as $type) $exception($type->toString());
                continue;
            }
            if ($node instanceof E\ConstFetch) {
                $name = $node->name->toString();
                if (in_array(strtolower($name), ['true', 'false', 'null'], true) || !defined($name) || ($value = $json(constant($name))) === false) continue;
                $found['constants'][$name] ??= $value;
                continue;
            }
            if ($node instanceof E\PropertyFetch) {
                [$name, $value] = declaredProperty($node) ?? [null, null];
                if ($name !== null && ($value = $json($value)) !== false) $found['constants'][$name] ??= $value;
                continue;
            }
            if ($node instanceof E\ClassConstFetch) {
                if (!$node->class instanceof Node\Name || !$node->name instanceof Node\Identifier) continue;
                // `->throws(NotEnough::class)`: what the application throws there may be made by a method of its own.
                if ($node->name->toString() === 'class') {
                    $exception($node->class->toString());
                    continue;
                }
                try {
                    $constant = new ReflectionClassConstant($node->class->toString(), $node->name->toString());
                    if ($constant->isEnumCase() || ($value = $json($constant->getValue())) === false) continue;
                    $found['constants'][$node->class->toString().'::'.$node->name->toString()] ??= $value;
                } catch (Throwable) {
                }
                continue;
            }
            if ($node instanceof E\New_ && $node->class instanceof Node\Name) {
                $exception($class = $node->class->toString());
                if (class_exists($class) && is_subclass_of($class, 'Illuminate\Support\Collection') && !str_starts_with($class, 'Illuminate\\')) $found['collections'][$class] = true;
                if (!isset($values[$class = ltrim($class, '\\')])) $values[$class] = valueSource($class, $parser, $translator);
            }
            $found['signatures'] += signatures($node, $said['names'], $models);
        }
    }
    $found['classes'] = array_diff_key($declared, $twice) + array_filter($values, is_string(...));
    foreach ([...$testClasses, ...$makers] as $class => $path) {
        try {
            $node = $finder->findFirst(parsed($path, $parser), static fn (Node $node) => $node instanceof T\Class_ && $node->name && $node->namespacedName->toString() === $class);
            if (!$node || !class_exists($class) || is_subclass_of($class, 'PHPUnit\Framework\TestCase') || is_subclass_of($class, Illuminate\Database\Seeder::class)) continue;
        } catch (Throwable) {
            continue;
        }
        $found['classes'][$class] = $translator->classBody(withTraits($node, $root, $parser), $class);
    }
    ksort($found['constants']);
    ksort($found['signatures']);
    ksort($found['exceptions']);
    ksort($found['collections']);
    return $found;
}

/**
 * The source of a class of a package that only keeps what its constructor takes, as `new Target($key)`: PHP and Rust
 * have the same one, since nothing of it is of the application. Null for any other class.
 */
function valueSource(string $class, PhpParser\Parser $parser, FactoryTranslator $translator): ?string
{
    if (!class_exists($class) || preg_match('/^(Illuminate|Laravel|Symfony|Carbon|Mockery|PHPUnit|Pest)\\\\/', $class)) return null;
    $reflection = new ReflectionClass($class);
    if (!str_contains(strtr((string) $reflection->getFileName(), '\\', '/'), '/vendor/') || $reflection->getParentClass() || $reflection->getTraits() || $reflection->isAbstract()) return null;
    $constructor = $reflection->getConstructor();
    if (!$constructor?->isPublic() || array_any($constructor->getParameters(), static fn (ReflectionParameter $param): bool => !$param->isPromoted())) return null;
    try {
        $node = (new PhpParser\NodeFinder)->findFirst(parsed($reflection->getFileName(), $parser), static fn (Node $node) => $node instanceof T\Class_ && $node->namespacedName?->toString() === $class);
        return $node instanceof T\Class_ && $node->getMethod('__construct')?->stmts === [] ? $translator->classBody($node, $class) : null;
    } catch (Throwable) {
        return null;
    }
}

/**
 * The parameters, with their defaults, of what this call with named arguments may run.
 *
 * @param list<string> $names the classes that its file names
 * @param list<string> $models
 * @return array<string, list<array{string, string}>>
 */
function signatures(Node $node, array $names, array $models): array
{
    if (!$node instanceof E\CallLike || !$named = namedArguments($node)) return [];
    return array_map(static fn (ReflectionFunctionAbstract $function): array => array_map(static function (ReflectionParameter $param): array {
        try {
            $default = $param->isDefaultValueAvailable() ? $param->getDefaultValue() : '';
        } catch (Throwable) {
            return [$param->name, ''];
        }
        return [$param->name, $param->isDefaultValueAvailable() && plainValue($default) ? var_export($default, true) : ''];
    }, array_values(array_filter($function->getParameters(), static fn (ReflectionParameter $param) => !$param->isVariadic()))), calledWith($node, $named, $models) ?: calledOnNamed($node, $named, $names));
}

/**
 * The function that a call of the tests runs, by the name the evaluator looks for. The object of a method isn't known
 * from the code: the framework's class that has the method with those parameters, under `?::method`.
 *
 * @param list<string> $named
 * @param list<string> $models
 * @return array<string, ReflectionFunctionAbstract>
 */
function calledWith(E\CallLike $node, array $named, array $models): array
{
    $short = static fn (string $class): string => substr((string) strrchr('\\'.$class, '\\'), 1);
    try {
        if ($node instanceof E\FuncCall && $node->name instanceof Node\Name) {
            $name = $node->name->toString();
            return function_exists($name) ? [$name => new ReflectionFunction($name)] : [];
        }
        if ($node instanceof E\New_ && $node->class instanceof Node\Name) {
            $class = $node->class->toString();
            $constructor = class_exists($class) ? (new ReflectionClass($class))->getConstructor() : null;
            return $constructor ? [$short($class).'::__construct' => $constructor] : [];
        }
        if ($node instanceof E\StaticCall && $node->class instanceof Node\Name && $node->name instanceof Node\Identifier) {
            $class = $node->class->toString();
            $method = $node->name->toString();
            if (!class_exists($class)) return [];
            $on = method_exists($class, $method) || !is_subclass_of($class, Illuminate\Support\Facades\Facade::class) ? $class : get_class($class::getFacadeRoot());
            return method_exists($on, $method) ? [$short($class).'::'.$method => new ReflectionMethod($on, $method)] : [];
        }
        if (($node instanceof E\MethodCall || $node instanceof E\NullsafeMethodCall) && $node->name instanceof Node\Identifier) {
            $method = $node->name->toString();
            // `resolve(Search::class)->find(term: 'x')`: a service that the application makes.
            $made = $node->var instanceof E\FuncCall && $node->var->name instanceof Node\Name && in_array($node->var->name->getLast(), ['resolve', 'app'], true) ? ($node->var->args[0]->value ?? null) : null;
            if ($made instanceof E\ClassConstFetch && $made->class instanceof Node\Name && method_exists($made->class->toString(), $method)) {
                return [$short($made->class->toString()).'::'.$method => new ReflectionMethod($made->class->toString(), $method)];
            }
            foreach ([Illuminate\Database\Eloquent\Builder::class, Illuminate\Database\Query\Builder::class, Illuminate\Database\Eloquent\Model::class, Illuminate\Support\Collection::class, Illuminate\Http\Client\PendingRequest::class,
                Illuminate\Testing\TestResponse::class, Illuminate\Http\Testing\FileFactory::class, Illuminate\Database\Eloquent\Factories\Factory::class, Illuminate\Support\Stringable::class, Illuminate\Filesystem\FilesystemAdapter::class] as $class) {
                if (!method_exists($class, $method)) continue;
                $function = new ReflectionMethod($class, $method);
                if (!array_diff($named, array_column($function->getParameters(), 'name'))) return ['?::'.$method => $function];
            }
            // One that a model of the application has: its class is known when it runs.
            $found = [];
            foreach ($models as $class) {
                if (!method_exists($class, $method)) continue;
                $function = new ReflectionMethod($class, $method);
                if (!array_diff($named, array_column($function->getParameters(), 'name'))) $found[$short($class).'::'.$method] = $function;
            }
            return $found;
        }
    } catch (Throwable) {
    }
    return [];
}

/**
 * What a method with named arguments may be of, when no model nor class of the framework has it: a class of the application
 * that the same file names, as `resolve(Invoices::class)` and `new Invoices` do.
 *
 * @return array<string, ReflectionMethod>
 */
function calledOnNamed(E\CallLike $node, array $named, array $names): array
{
    if (!($node instanceof E\MethodCall || $node instanceof E\NullsafeMethodCall) || !$node->name instanceof Node\Identifier) return [];
    $method = $node->name->toString();
    $found = [];
    foreach ($names as $class) {
        try {
            if (!class_exists($class) || !method_exists($class, $method)) continue;
            $function = new ReflectionMethod($class, $method);
        } catch (Throwable) {
            continue;
        }
        if ($function->isUserDefined() && !array_diff($named, array_column($function->getParameters(), 'name'))) $found[substr((string) strrchr('\\'.$class, '\\'), 1).'::'.$method] = $function;
    }
    return $found;
}

/** Whether a statement only changes the process of PHP: its limits, or what a class of Laravel keeps in it. */
function ofProcess(Node $statement): bool
{
    if (!$statement instanceof T\Expression) return $statement instanceof T\Nop;
    $call = $statement->expr instanceof E\ErrorSuppress ? $statement->expr->expr : $statement->expr;
    if ($call instanceof E\FuncCall && $call->name instanceof Node\Name && in_array($call->name->getLast(), ['set_time_limit', 'ini_set', 'gc_collect_cycles', 'gc_disable', 'gc_enable', 'pcntl_alarm'], true)) return true;
    $finder = new PhpParser\NodeFinder;
    $kept = $finder->findInstanceOf([$statement], E\StaticPropertyFetch::class);
    $calls = $finder->find([$statement], static fn (Node $node) => $node instanceof E\StaticCall || $node instanceof E\New_ || $node instanceof E\FuncCall && $node->name instanceof Node\Name || $node instanceof E\MethodCall && !($node->name instanceof Node\Identifier && $node->name->toString() === 'bindTo'));

    return $kept && !$calls && !array_filter($kept, static fn (E\StaticPropertyFetch $one) => !$one->class instanceof Node\Name || !str_starts_with(ltrim($one->class->toString(), '\\'), 'Illuminate\\'));
}

/** @return array<string, class-string> the class of each command, by its name. None is built: one that the tests don't use may not be able to. */
function commandNames(): array
{
    $kernel = app(Illuminate\Contracts\Console\Kernel::class);
    $kernel->bootstrap();
    $artisan = (fn () => $this->getArtisan())->call($kernel);
    $built = Closure::bind(fn (): array => $this->commands, $artisan, Symfony\Component\Console\Application::class)();
    $lazy = Closure::bind(fn (): array => $this->commandMap, $artisan, Illuminate\Console\Application::class)();
    $names = [];
    foreach ($built as $command) $names[(string) $command->getName()] = $command::class;
    return $names + array_map(static fn (string|object $command): string => is_object($command) ? $command::class : $command, $lazy);
}

/**
 * What `JsonApi::server($name)->schemas()->schemaForModel($model)` gives, by the container of each server.
 *
 * @param list<class-string> $models
 * @return list<array{string, string, string, string, string}>
 */
function resourcesOfModels(array $models): array
{
    $rows = [];
    if (!class_exists(LaravelJsonApi\Core\Facades\JsonApi::class)) return [];
    foreach (array_keys((array) config('jsonapi.servers')) as $server) {
        try {
            $schemas = LaravelJsonApi\Core\Facades\JsonApi::server((string) $server)->schemas();
        } catch (Throwable) {
            // The test that asks for this server says that it needs PHP.
            continue;
        }
        foreach ($models as $model) {
            try {
                if (!$schemas->existsForModel($model)) continue;
                $schema = $schemas->schemaForModel($model);
                $id = $schema->id();
                if ($id instanceof LaravelJsonApi\Eloquent\Fields\ID) $rows[] = [(string) $server, $model, $schema::type(), $schema::class, (string) $id->column()];
            } catch (Throwable) {
            }
        }
    }
    return $rows;
}

/** @return array{array<string, string>, array<string, array{string, string}>} the MCP servers with their addresses, and what they serve. */
function mcpServers(string $root): array
{
    $servers = $primitives = [];
    if (!class_exists(Laravel\Mcp\Server::class)) return [[], []];
    foreach (app('router')->getRoutes()->getRoutes() as $route) {
        $closure = $route->getAction('uses');
        if (!$closure instanceof Closure || !in_array('POST', $route->methods(), true)) continue;
        $class = (new ReflectionFunction($closure))->getStaticVariables()['serverClass'] ?? null;
        if (is_string($class)) $servers[ltrim($class, '\\')] = $route->uri();
    }
    foreach (phpFiles($root.'/app') as $file) {
        if (!preg_match('/^namespace\s+([^;]+);/m', $source = contents($file), $namespace) ||
            !preg_match('/^(?:final\s+|readonly\s+)*class\s+(\w+)/m', $source, $declared)) continue;
        $class = $namespace[1].'\\'.$declared[1];
        try {
            if (!is_subclass_of($class, Laravel\Mcp\Server\Primitive::class)) {
                if (is_subclass_of($class, Laravel\Mcp\Server::class)) $servers[$class] ??= '';
                continue;
            }
            $primitive = app($class);
            $kind = $primitive instanceof Laravel\Mcp\Server\Tool ? 'tool' : ($primitive instanceof Laravel\Mcp\Server\Prompt ? 'prompt' : 'resource');
            $primitives[$class] = [$kind, (string) array_values($primitive->toMethodCall())[0]];
        } catch (Throwable) {
        }
    }
    ksort($servers);
    ksort($primitives);
    return [$servers, $primitives];
}

/** @return array<string, string> the scopes of a model whose code the evaluator can run on a query. */
function scopes(string $class, PhpParser\Parser $parser, FactoryTranslator $translator): array
{
    $found = [];
    $finder = new PhpParser\NodeFinder;
    foreach ((new $class)->getGlobalScopes() as $name => $scope) {
        if ($scope instanceof Illuminate\Database\Eloquent\SoftDeletingScope) continue;
        $function = $scope instanceof Closure ? new ReflectionFunction($scope) : new ReflectionMethod($scope, 'apply');
        if (!$function->getFileName()) continue;
        $node = $finder->findFirst(parsed($function->getFileName(), $parser), static fn (Node $node) => ($node instanceof E\Closure || $node instanceof E\ArrowFunction || $node instanceof T\ClassMethod && $node->name->toString() === 'apply') &&
            $node->getStartLine() === $function->getStartLine());
        if ($node && ($source = scope($node, $translator, $scope instanceof Closure ? $class : $scope::class, $parser)) !== null) $found[(string) $name] = $source;
    }
    // scopeActive(), and active() with #[Scope].
    foreach ((new ReflectionClass($class))->getMethods() as $method) {
        $marked = $method->getAttributes('Illuminate\Database\Eloquent\Attributes\Scope') !== [];
        if (!$marked && !preg_match('/^scope[A-Z]/', $method->name) || $method->isStatic() || !$method->getFileName() || str_contains($method->getFileName(), '/vendor/')) continue;
        if (($node = methodNode($method, $parser)) && ($source = scope($node, $translator, $class, $parser)) !== null) $found['scope:'.($marked ? $method->name : lcfirst(substr($method->name, 5)))] = $source;
    }
    return $found;
}

/** A scope as a function of the query that gives the query with its conditions. */
function scope(E\Closure|E\ArrowFunction|T\ClassMethod $node, FactoryTranslator $translator, string $class, PhpParser\Parser $parser): ?string
{
    if (!$node->params || !is_string($node->params[0]->var->name ?? null)) return null;
    $query = $node->params[0]->var->name;
    $stmts = scopeStatements($node, $class, $parser);
    $rest = array_slice($node->params, 1);
    // The query is the function's first argument: `$this`, the model, is another thing.
    $reads = (new PhpParser\NodeFinder)->findFirst($stmts, static fn (Node $node) => $node instanceof E\Variable && $node->name === 'this' || $node instanceof E\StaticCall && $node->class instanceof Node\Name && in_array(strtolower($node->class->toString()), ['self', 'static', 'parent'], true));
    if ($reads) return null;
    return $translator->portable($query, array_map(static function (Node\Param $param): Node\Param { $param = clone $param; $param->default ??= new E\ConstFetch(new Node\Name('null')); return $param; }, $rest), $stmts, $class);
}

/**
 * What a scope does, or a method that it leaves its query to, with each change of the query as an assignment.
 *
 * @param list<string> $within the methods that lead here
 * @return list<Node\Stmt>
 */
function scopeStatements(E\Closure|E\ArrowFunction|T\ClassMethod $node, string $class, PhpParser\Parser $parser, array $within = []): array
{
    $query = $node->params[0]->var->name;
    $stmts = $node instanceof E\ArrowFunction ? [new T\Return_($node->expr)] : ($node->stmts ?? []);
    // `self::constrain($query, ...)`, a static method of the class that only changes the query it is given.
    $helper = static function (Node $call) use ($query, $class, $parser, $within): ?E\Closure {
        if (!$call instanceof E\StaticCall || !$call->class instanceof Node\Name || !in_array(strtolower($call->class->toString()), ['self', 'static'], true) || !$call->name instanceof Node\Identifier) return null;
        $first = $call->args[0] ?? null;
        $name = $call->name->toString();
        if (!$first instanceof Node\Arg || $first->name !== null || !$first->value instanceof E\Variable || $first->value->name !== $query || in_array($name, $within, true) || !method_exists($class, $name)) return null;
        $method = new ReflectionMethod($class, $name);
        if (!$method->isStatic() || !$method->getFileName() || str_contains($method->getFileName(), '/vendor/')) return null;
        $node = (new PhpParser\NodeFinder)->findFirst(parsed($method->getFileName(), $parser), static fn (Node $node) => $node instanceof T\ClassMethod && $node->name->toString() === $method->name &&
            $node->getStartLine() <= $method->getStartLine() && $node->getEndLine() === $method->getEndLine());
        if (!$node || !is_string($node->params[0]->var->name ?? null) || array_filter($node->params, static fn (Node\Param $param) => $param->byRef)) return null;
        return new E\Closure(['params' => $node->params, 'stmts' => scopeStatements($node, $class, $parser, [...$within, $name])]);
    };
    // The model of a global scope's second argument only names its columns.
    $visitor = new class ($query, $helper) extends PhpParser\NodeVisitorAbstract {
        public function __construct(private string $query, private Closure $helper) {}

        public function enterNode(Node $node)
        {
            // What a closure inside does and returns is of its own query.
            if ($node instanceof Node\FunctionLike) return NodeVisitor::DONT_TRAVERSE_CHILDREN;
            return null;
        }

        public function leaveNode(Node $node)
        {
            if ($node instanceof T\Return_ && $node->expr === null) return new T\Return_(new E\Variable($this->query));
            if (!$node instanceof T\Expression) return null;
            $root = $node->expr;
            if ($does = ($this->helper)($root)) return new T\Expression(new E\Assign(new E\Variable($this->query), new E\FuncCall($does, $root->args)));
            while ($root instanceof E\MethodCall) $root = $root->var;
            return $node->expr instanceof E\MethodCall && $root instanceof E\Variable && $root->name === $this->query
                ? new T\Expression(new E\Assign(new E\Variable($this->query), $node->expr)) : null;
        }
    };
    $columns = new class extends PhpParser\NodeVisitorAbstract {
        public function leaveNode(Node $node)
        {
            return $node instanceof E\MethodCall && $node->name instanceof Node\Identifier && $node->name->toString() === 'qualifyColumn' && count($node->args) === 1 && $node->args[0] instanceof Node\Arg ? $node->args[0]->value : null;
        }
    };
    $stmts = (new NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor))->traverse($stmts);
    $stmts = (new NodeTraverser($visitor))->traverse((new NodeTraverser($columns))->traverse($stmts));
    $stmts[] = new T\Return_(new E\Variable($query));
    return $stmts;
}

/** Whether a column of a definition is a variable too, which another one reads: `'total' => $total = fake()->randomNumber()`. */
function assignsWithin(E\Array_ $definition): bool
{
    return (new PhpParser\NodeFinder)->findFirstInstanceOf($definition, E\Assign::class) !== null;
}

/**
 * The methods without arguments of an enum that the tests or the enums name: what each case answers, and the static
 * ones (`::values`), what the enum does. One whose answer changes with the language has it for each, as `label@es`.
 * One that reads the clock, the configuration, the database, the user or the cache has none: its PHP says it in each test.
 *
 * @param array<string, true> $called the names of the methods that the tests and the enums call
 */
function enumMethods(string $class, array $called): array
{
    $found = [];
    $locale = app()->getLocale();
    $locales = array_unique(['en', 'es', 'zz', $locale, ...array_map(basename(...), glob(lang_path('*'), GLOB_ONLYDIR) ?: []), ...array_map(static fn (string $file) => basename($file, '.json'), glob(lang_path('*.json')) ?: [])]);
    $plain = static fn (mixed $value): mixed => match (true) {
        $value instanceof BackedEnum => $value->value,
        is_array($value) => array_map(static fn (mixed $item) => $item instanceof BackedEnum ? $item->value : $item, $value),
        default => $value,
    };
    // It reads the configuration when it is made.
    app('translator');
    foreach ((new ReflectionEnum($class))->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
        if ($method->getNumberOfRequiredParameters() || !$method->isUserDefined() || !isset($called[$method->name])) continue;
        // The clock of Carbon moves none of these.
        $code = implode('', array_slice((array) file((string) $method->getFileName()), $method->getStartLine() - 1, $method->getEndLine() - $method->getStartLine() + 1));
        if (preg_match('/(?<![>:\w$])(?<!function )(?:(?:micro|hr|mk|gmmk|strto|local)?time|g?m?date|idate|getdate|(?:mt_)?rand|random_int|random_bytes|uniqid)\s*\(|\bnew\s+\\\\?DateTime/i', $code)) continue;
        $answers = [];
        try {
            foreach ($locales as $language) {
                app()->setLocale($language);
                foreach ($method->isStatic() ? [null] : $class::cases() as $case) {
                    $said = steady(static fn (): mixed => $plain($method->invoke($case)), ['config', 'db', 'auth', 'auth.driver', 'cache']);
                    if ($said === null || !plainValue($said[0])) continue 3;
                    $flags = PLAIN_JSON | JSON_THROW_ON_ERROR;
                    $answers[$language][] = [json_encode($case?->value, $flags), json_encode($said[0], $flags)];
                }
            }
        } catch (Throwable) {
            continue;
        } finally {
            app()->setLocale($locale);
        }
        $name = ($method->isStatic() ? '::' : '').$method->name;
        if (count(array_unique(array_map(serialize(...), $answers))) === 1) $answers = ['' => $answers[$locale]];
        foreach ($answers as $language => $said) $found["$class::$name@$language"] = [$class, $language === '' ? $name : "$name@$language", $said];
    }
    return $found;
}

/**
 * The type that a static method of an enum, of a model or of the tests declares: the evaluator has a list and a
 * collection as the same array.
 *
 * @param list<string> $classes
 * @return array<string, string>
 */
function listTypes(array $classes): array
{
    $found = [];
    foreach ($classes as $class) {
        try {
            $type = new ReflectionClass($class);
        } catch (Throwable) {
            continue;
        }
        foreach ($type->getMethods(ReflectionMethod::IS_STATIC | ReflectionMethod::IS_PUBLIC) as $method) {
            // `$model->name()` is read without its class: a name that a collection or a query also has says nothing.
            if (!$method->isStatic() && (method_exists(Illuminate\Support\Collection::class, $method->name) || method_exists(Illuminate\Database\Eloquent\Builder::class, $method->name) || method_exists(Illuminate\Database\Query\Builder::class, $method->name))) continue;
            $returns = $method->getReturnType();
            if (!$method->isUserDefined() || !$returns instanceof ReflectionNamedType || str_contains((string) $method->getFileName(), '/vendor/')) continue;
            if ($returns->getName() === 'array' || is_a($returns->getName(), Illuminate\Support\Enumerable::class, true)) $found["$class::{$method->name}"] = $returns->getName() === 'array' ? 'array' : 'collection';
        }
    }
    return $found;
}

/**
 * What the methods of the application's other classes declare: `array`, `collection` or an enum.
 *
 * @param array<string> $classes
 * @return array<string, string>
 */
function classTypes(array $classes): array
{
    $found = listTypes($classes);
    foreach ($classes as $class) {
        if (!class_exists($class)) continue;
        foreach (returned($class) as $name => $type) if ($type !== 'array') $found[$class.'::'.ltrim($name, ':')] = $type;
    }
    return $found;
}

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

/** @return ?list<array{string, string, string}> what the constructor of a job takes: the name, the default in JSON (none for what has no JSON) and the type. */
function jobParameters(string $class): ?array
{
    $job = new ReflectionClass($class);
    if (!$job->hasMethod('handle') || is_subclass_of($class, Illuminate\Contracts\Mail\Mailable::class) || is_subclass_of($class, Illuminate\Notifications\Notification::class)) return null;
    return methodParameters($job->getConstructor());
}

/** @return list<array{string, string, string}> the parameters of a method, as jobParameters() gives them. */
function methodParameters(?ReflectionMethod $method): array
{
    $params = [];
    foreach ($method?->getParameters() ?? [] as $param) {
        $default = $param->isDefaultValueAvailable() ? json_encode($param->getDefaultValue(), PLAIN_JSON) : '';
        $type = $param->getType();
        $params[] = [$param->getName(), (string) $default, $type instanceof ReflectionNamedType ? $type->getName() : ''];
    }
    return $params;
}

/** Whether a job names its batch anywhere in its code, its parents' or its traits', but for Laravel's. */
function asksItsBatch(string $class): bool
{
    foreach ([$class, ...class_parents($class), ...class_uses_recursive($class)] as $part) {
        if (str_starts_with($part, 'Illuminate\\')) continue;
        $file = (new ReflectionClass($part))->getFileName();
        if (!$file || preg_match('/batch(?!able\b)/i', (string) preg_replace('~/\*.*?\*/|//[^\n]*~s', '', (string) file_get_contents($file)))) return true;
    }
    return false;
}

/**
 * Which of these jobs the application only makes for a batch: with Batchable where it calls Bus::batch(), or in what the
 * batch does when it ends. One that it dispatches anywhere else too is none of them.
 *
 * @return list<string>
 */
function batchedJobs(string $root, array $jobs, PhpParser\Parser $parser): array
{
    $finder = new PhpParser\NodeFinder;
    $jobs = array_flip(array_filter($jobs, static fn (string $class): bool => jobParameters($class) !== null));
    $isBatch = static fn (Node $node): bool => $node instanceof E\StaticCall && $node->class instanceof Node\Name && $node->name instanceof Node\Identifier &&
        in_array($node->class->toString(), [Illuminate\Support\Facades\Bus::class, 'Bus'], true) && $node->name->toString() === 'batch';
    // `new SendJob(...)` and `SendJob::dispatch(...)`.
    $made = static fn (Node $node): ?string => match (true) {
        !$node instanceof E\New_ && !($node instanceof E\StaticCall && $node->name instanceof Node\Identifier && str_starts_with($node->name->toString(), 'dispatch')),
        !$node->class instanceof Node\Name, !isset($jobs[$node->class->toString()]) => null,
        default => $node->class->toString(),
    };
    $files = [];
    foreach (['app', 'routes'] as $folder) {
        if (is_dir("$root/$folder")) foreach (phpFiles("$root/$folder") as $file) $files[$file->getPathname()] = contents($file);
    }
    $batched = $alone = [];
    foreach ($files as $file => $text) {
        if (!str_contains($text, 'Bus::batch(')) continue;
        $tree = parsed($file, $parser);
        $around = $within = $dispatched = [];
        foreach ($finder->find($tree, static fn (Node $node) => $node instanceof T\ClassMethod || $node instanceof E\Closure || $node instanceof E\ArrowFunction) as $function) {
            if ($finder->findFirst([$function], $isBatch) !== null) foreach ($finder->findInstanceOf([$function], E\New_::class) as $node) $around[spl_object_id($node)] = true;
        }
        foreach ($finder->findInstanceOf($tree, E\MethodCall::class) as $call) {
            if (!$call->name instanceof Node\Identifier || !in_array($call->name->toString(), ['then', 'catch', 'finally', 'progress'], true) || $finder->findFirst([$call->var], $isBatch) === null) continue;
            foreach ($finder->find($call->args, static fn (Node $node) => $made($node) !== null) as $node) $within[spl_object_id($node)] = true;
        }
        // `dispatch(new SendJob)` beside a batch.
        foreach ($finder->findInstanceOf($tree, E\CallLike::class) as $call) {
            $name = $call instanceof E\New_ ? null : $call->name;
            if (!($name instanceof Node\Identifier || $name instanceof Node\Name) || !str_starts_with($name->toString(), 'dispatch') || $call->isFirstClassCallable()) continue;
            foreach ($call->getArgs() as $arg) $dispatched[spl_object_id($arg->value)] = true;
        }
        foreach ($finder->find($tree, static fn (Node $node) => $made($node) !== null) as $node) {
            $class = $made($node);
            $id = spl_object_id($node);
            $isPart = isset($around[$id]) && !isset($dispatched[$id]) && in_array(Illuminate\Bus\Batchable::class, class_uses_recursive($class), true);
            if (isset($within[$id]) || $isPart) $batched[$class] = true;
            else $alone[$class] = true;
        }
    }
    foreach ($files as $file => $text) {
        if (str_contains($text, 'Bus::batch(')) continue;
        $named = array_filter(array_keys($batched), static fn (string $class): bool => str_contains($text, substr($class, (int) strrpos($class, '\\') + 1)));
        if ($named !== []) foreach ($finder->find(parsed($file, $parser), static fn (Node $node) => in_array($made($node), $named, true)) as $node) $alone[$made($node)] = true;
    }
    $only = array_keys(array_diff_key($batched, $alone));
    sort($only);
    return $only;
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

/** Whether a listener of this file is what franzose/closure-table does for the rows of a tree. */
function isClosureTable(string $class, string $file): bool
{
    $entity = 'Franzose\\ClosureTable\\Models\\Entity';
    return is_subclass_of($class, $entity) && $file === (new ReflectionClass($entity))->getFileName();
}

/**
 * What franzose/closure-table does on an event of a row of a tree, asked of the public queries of the models: its own code
 * keeps what it needs in private properties and in SQL. The row takes its place among its siblings before it is saved, and
 * the table of its ancestors follows its parent.
 */
function closureTableListener(string $class, string $event): ?string
{
    $entity = new $class;
    $closure = (fn () => $this->closure)->call($entity);
    [$parent, $position, $key] = array_map(static fn ($name) => var_export($name, true), [$entity->getParentIdColumn(), $entity->getPositionColumn(), $entity->getKeyName()]);
    [$ancestor, $descendant, $depth] = array_map(static fn ($name) => var_export($name, true), [$closure->getAncestorColumn(), $closure->getDescendantColumn(), $closure->getDepthColumn()]);
    $rows = '\\Illuminate\\Support\\Facades\\DB::table('.var_export(placed($closure), true).')';
    return match ($event) {
        'saving' => "function (\$entity) {
            if (! \$entity->isDirty($position) && \$entity->exists) {
                return;
            }
            // The package doesn't set the null that a new row is given.
            \$given = \$entity->isDirty($position) && (\$entity->exists || \$entity->getAttribute($position) !== null);
            \$last = \\$class::query()->where($parent, \$entity->getAttribute($parent))->max($position) ?? -1;
            \$entity->setAttribute($position, \$given ? max(0, min((int) \$entity->getAttribute($position), \$last)) : \$last + 1);
        }",
        'created' => "function (\$entity) {
            foreach ({$rows}->where($descendant, \$entity->getAttribute($parent) ?? \$entity->getKey())->get() as \$above) {
                {$rows}->insert([$ancestor => \$above->{$closure->getAncestorColumn()}, $descendant => \$entity->getKey(), $depth => \$above->{$closure->getDepthColumn()} + 1]);
            }
            {$rows}->insert([$ancestor => \$entity->getKey(), $descendant => \$entity->getKey(), $depth => 0]);
        }",
        // What a row was before is what the package keeps in the object, which isn't always the last thing saved.
        'saved' => "function (\$entity) {
            \$moved = \$entity->isDirty($parent);
            if (! \$moved && ! \$entity->isDirty($position)) {
                return;
            }
            \$id = \$entity->getKey();
            \$under = \$entity->getAttribute($parent);
            \$place = \$entity->getAttribute($position);
            \$before = \$entity->previousInTree($position);
            if (\$before !== null) {
                \$from = \$entity->previousInTree($parent);
                \\$class::query()->where($key, '<>', \$id)->where($position, '>', \$before)->where($parent, \$from)->decrement($position);
            }
            \\$class::query()->where($parent, \$under)->where($key, '<>', \$id)->where($position, '>=', \$place)->increment($position);
            if (! \$moved || \$under === \$id) {
                return;
            }
            \$below = {$rows}->where($ancestor, \$id)->get();
            \$above = {$rows}->where($descendant, \$id)->where($ancestor, '<>', \$id)->pluck($ancestor)->all();
            {$rows}->whereIn($descendant, \$below->pluck($descendant)->all())->whereIn($ancestor, \$above)->delete();
            if (\$under === null) {
                return;
            }
            foreach ({$rows}->where($descendant, \$under)->get() as \$over) {
                foreach (\$below as \$row) {
                    {$rows}->insert([$ancestor => \$over->{$closure->getAncestorColumn()}, $descendant => \$row->{$closure->getDescendantColumn()}, $depth => \$over->{$closure->getDepthColumn()} + \$row->{$closure->getDepthColumn()} + 1]);
                }
            }
        }",
        default => null,
    };
}

/** @return list<array{string, string}> the model's events with a listener of the application: event, where. */
function modelListeners(string $class, string $root): array
{
    $events = ['retrieved', 'creating', 'created', 'updating', 'updated', 'saving', 'saved', 'deleting', 'deleted', 'trashed', 'restoring', 'restored', 'replicating', 'forceDeleting', 'forceDeleted'];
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
                if (isClosureTable($class, $file)) {
                    if (closureTableListener($class, $event) !== null) $out[] = [$event, "closure-table.php:$event"];
                    continue;
                }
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

/**
 * The closures of the application that listen to a model, by their place; its observers go to $observers.
 *
 * @param array<string, true> $observers
 * @return array<string, string>
 */
function listenerSources(string $class, string $root, PhpParser\Parser $parser, FactoryTranslator $translator, array &$observers): array
{
    $found = $places = [];
    [$listeners, $wildcards] = rawListeners();
    foreach (modelListeners($class, $root) as [$event, $where]) {
        if (!str_contains($where, '.php:')) $observers[explode('@', $where)[0]] = true;
        $places[$where] = $event;
    }
    foreach ($places as $where => $event) {
        if (!str_contains($where, '.php:')) continue;
        $name = "eloquent.$event: $class";
        $candidates = $listeners[$name] ?? [];
        foreach ($wildcards as $pattern => $given) if (Illuminate\Support\Str::is($pattern, $name)) array_push($candidates, ...$given);
        [$file, $line] = explode(':', $where);
        if ($file === 'closure-table.php') {
            $node = $parser->parse('<?php '.closureTableListener($class, $event).';')[0]->expr;
            if (($source = listenerSource($node, [], $class, $translator)) !== null) $found[$where] = $source;
            continue;
        }
        foreach ($candidates as $listener) {
            if (!$listener instanceof Closure) continue;
            $function = new ReflectionFunction($listener);
            if ((string) $function->getFileName() !== "$root/$file" || $function->getStartLine() !== (int) $line) continue;
            $nodes = (new PhpParser\NodeFinder)->find(parsed("$root/$file", $parser), static fn (Node $node) => ($node instanceof E\Closure || $node instanceof E\ArrowFunction) &&
                $node->getStartLine() === (int) $line && $node->getEndLine() === $function->getEndLine());
            // Two functions of one line: nothing says which one listens.
            if (count($nodes) !== 1 || ($source = listenerSource($nodes[0], $function->getStaticVariables(), $class, $translator)) === null) continue;
            $found[$where] = $source;
        }
    }
    return $found;
}

/** @param array<string, mixed> $captured */
function listenerSource(E\Closure|E\ArrowFunction $node, array $captured, string $class, FactoryTranslator $translator): ?string
{
    $finder = new PhpParser\NodeFinder;
    if ($finder->findFirst($node, static fn (Node $inner) => $inner instanceof E\Variable && $inner->name === 'this')) return null;
    $stmts = $node instanceof E\ArrowFunction ? [new T\Return_($node->expr)] : $node->stmts;
    foreach ($captured as $name => $value) {
        if (!$finder->findFirst($stmts, static fn (Node $inner) => $inner instanceof E\Variable && $inner->name === $name)) continue;
        try {
            array_unshift($stmts, new T\Expression(new E\Assign(new E\Variable($name), PhpParser\BuilderHelpers::normalizeValue($value))));
        } catch (LogicException) {
            return null;
        }
    }
    return $translator->portable('__listener', $node->params, $stmts, $class, true);
}

/** @return array<string, string> the methods of an observer, those of its traits and parents too. */
function observerMethods(string $class, PhpParser\Parser $parser, FactoryTranslator $translator): array
{
    $found = [];
    foreach ((new ReflectionClass($class))->getMethods() as $method) {
        $file = (string) $method->getFileName();
        if ($method->isAbstract() || !str_starts_with($file, app_path().'/') || str_starts_with($method->name, '__')) continue;
        if (($node = methodNode($method, $parser)) && ($source = $translator->portable('__observer', $node->params, $node->stmts ?? [], $class, $method->isStatic(), $class, $method->getDeclaringClass()->getName())) !== null) $found[($method->isStatic() ? '::' : '').$method->name] = $source;
    }
    return $found;
}

/** The static properties of a class that the evaluator keeps for each case, with their first values: all of them, or only its private
 * ones. A child shares those of its parents, whose methods read their own private ones: each has the name by which it is
 * asked, and the one of the class that declares it.
 *
 * @return array<string, string> what the table says of each, by the name that asks for it
 */
function keptStatics(string $class, bool $private = false): array
{
    $found = [];
    for ($asked = new ReflectionClass($class); $asked && !str_starts_with($asked->getName(), 'Illuminate\\'); $asked = $private ? false : $asked->getParentClass()) {
        foreach ($asked->getProperties(ReflectionProperty::IS_STATIC) as $property) {
            $declares = $property->getDeclaringClass();
            if ($private && !$property->isPrivate() || str_starts_with($declares->getName(), 'Illuminate\\')) continue;
            $value = $declares->getDefaultProperties()[$property->name] ?? null;
            if (plainValue($value)) $found[$name = $asked->getName().'::$'.$property->name] = '    '.rustTuple($name, $declares->getName().'::$'.$property->name, json_encode($value, PLAIN_JSON | JSON_THROW_ON_ERROR)).",\n";
        }
    }
    return $found;
}

/**
 * The static methods that only read or write Laravel's context, of a class that a listener asks: they are a name for
 * a value of the process, and nothing of the application runs in them. What they call has the name of the repository
 * behind the facade, for a test that uses the facade itself asks for what the application may have written there.
 *
 * @return array<string, string>
 */
function contextMethods(string $class, PhpParser\Parser $parser, FactoryTranslator $translator): array
{
    $found = [];
    foreach (class_exists($class) ? (new ReflectionClass($class))->getMethods(ReflectionMethod::IS_STATIC) : [] as $method) {
        if (!str_starts_with((string) $method->getFileName(), app_path().'/') || !($node = methodNode($method, $parser))) continue;
        $calls = (new PhpParser\NodeFinder)->find($node->stmts ?? [], static fn (Node $inner) => $inner instanceof E\CallLike || $inner instanceof E\Include_ || $inner instanceof E\Eval_);
        $others = array_filter($calls, static fn (Node $call) => !$call instanceof E\StaticCall || !$call->class instanceof Node\Name || $call->class->toString() !== Illuminate\Support\Facades\Context::class);
        if (!$calls || $others || ($source = $translator->portable('__context', $node->params, $node->stmts ?? [], $class, true)) === null) continue;
        $found[$method->name] = str_replace('\\Illuminate\\Support\\Facades\\Context::', '\\Illuminate\\Log\\Context\\Repository::', $source);
    }
    return $found;
}

/**
 * The methods of the classes that a listener asks, by their name or through a property of its own, and those that
 * they ask in turn. Of a class that keeps anything but the objects that the container gives it, only the static ones.
 *
 * @param string $heard what the listeners, the observers and the request factories do, in PHP
 * @param list<class-string> $observers
 * @param list<class-string> $models
 * @return list<array{string, string, string}>
 */
function listenerMethods(string $heard, array $observers, array $models, PhpParser\Parser $parser, FactoryTranslator $translator): array
{
    $found = $seen = [];
    $asks = static function (string $source, array $given) use (&$waiting): void {
        preg_match_all('/\\\\(App\\\\[\w\\\\]+)::(\w+)\(/', $source, $static, PREG_SET_ORDER);
        foreach ($static as [, $class, $name]) $waiting[] = [$class, $name, true];
        preg_match_all('/->(\w+)\(/', $source, $called);
        foreach ($given as $class) foreach (array_unique($called[1]) as $name) $waiting[] = [$class, $name, false];
    };
    $waiting = [];
    $asks($heard, array_merge(...array_map(static fn (string $class): array => array_values(array_map(givenClass(...), observerProperties($class))), $observers)));
    while ([$class, $name, $static] = array_shift($waiting)) {
        if ($static && in_array($class, $models, true) && !isset($seen["$class::$name"])) {
            $seen["$class::$name"] = true;
            if (($source = countedMethod($class, $name, $parser, $translator)) !== null) $found[] = [$class, "::$name", $source];
            continue;
        }
        if (isset($seen["$class::$name"]) || in_array($class, $observers, true) || in_array($class, $models, true) || enum_exists($class) || !class_exists($class) || !method_exists($class, $name)) continue;
        $seen["$class::$name"] = true;
        $reflection = new ReflectionClass($class);
        $method = $reflection->getMethod($name);
        if ($method->isAbstract() || !str_starts_with((string) $method->getFileName(), app_path().'/')) continue;
        if (!$method->isStatic() && ($static || !onlyGiven($reflection, $parser))) continue;
        if (!($node = methodNode($method, $parser)) || ($source = $translator->portable('__observer', $node->params, $node->stmts ?? [], $class, $method->isStatic())) === null) continue;
        $found[] = [$class, ($method->isStatic() ? '::' : '').$name, $source];
        $asks($source, $method->isStatic() ? [] : [$class, ...array_values(array_map(givenClass(...), observerProperties($class)))]);
    }
    return $found;
}

/**
 * The classes of the application that the listeners make (`new Label(...)`), ask the container for (`app(Numbers::class)`)
 * or call a static method of, and those that these name in turn: an object of one is its own PHP, as one of a class of the
 * tests. What PHP would do with it and the evaluator can't see is a gap, and then nothing of the class is read.
 *
 * @param string $heard what the listeners, the observers and what they ask do, in PHP
 * @param list<class-string> $observers
 * @param list<class-string> $models
 * @param array<string, list<string>> $methods what the methods of the models and the enums do, by their names
 * @return array<class-string, array{string, string, string}> the PHP, why it has none, and why the container's has none
 */
function listenerClasses(string $heard, array $observers, array $models, array $methods, string $root, PhpParser\Parser $parser, FactoryTranslator $translator): array
{
    $found = $called = [];
    $waiting = array_map(givenClass(...), array_merge([], ...array_map(static fn (string $class): array => array_values(observerProperties($class)), $observers)));
    $reads = static function (string $source) use (&$reads, &$waiting, &$called, $methods): void {
        preg_match_all('/\\\\(App\\\\[\w\\\\]+)/', $source, $named);
        array_push($waiting, ...array_unique($named[1]));
        preg_match_all('/(?:->|::)(\w+)\(/', $source, $asked);
        foreach (array_unique($asked[1]) as $name) {
            if (isset($called[$name])) continue;
            $called[$name] = true;
            foreach ($methods[$name] ?? [] as $one) $reads($one);
        }
    };
    $reads($heard);
    array_push($waiting, ...$observers);
    while (($class = array_shift($waiting)) !== null) {
        if (isset($found[$class]) || in_array($class, $models, true) || enum_exists($class) || !class_exists($class) && !interface_exists($class)) continue;
        $reflection = new ReflectionClass($class);
        if (!str_starts_with((string) $reflection->getFileName(), app_path().'/')) continue;
        // The evaluator has these in another way, or none.
        if (jobParameters($class) !== null || array_any([Illuminate\Database\Eloquent\Model::class, Illuminate\Contracts\Mail\Mailable::class, Illuminate\Notifications\Notification::class], static fn (string $kind): bool => is_subclass_of($class, $kind))) continue;
        // The methods of an observer have a table of their own: only one that keeps something needs more.
        $observes = in_array($class, $observers, true);
        if ($observes && onlyGiven($reflection, $parser)) continue;
        $class = $reflection->getName();
        if (($given = containerGives($class)) !== null && $given !== $class) $waiting[] = $given;
        if ($reflection->isInterface()) {
            $found[$class] = ['', 'an interface', ''];
            continue;
        }
        $node = (new PhpParser\NodeFinder)->findFirst(parsed((string) $reflection->getFileName(), $parser), static fn (Node $node) => $node instanceof T\Class_ && $node->namespacedName?->toString() === $class);
        $gap = $node instanceof T\Class_ ? listenerGap($reflection, $node = withTraits($node, $root, $parser), $observes) : 'no code of its own';
        $found[$class] = [$gap === '' ? $source = withTypes($node, $reflection, $translator) : '', $gap, containerGap($reflection)];
        if ($gap === '') $reads($source);
    }
    ksort($found);
    return $found;
}

/** @return list<class-string> the traits of Laravel for an event, which do nothing until it is dispatched */
function ofEvents(): array
{
    return [Illuminate\Foundation\Events\Dispatchable::class, Illuminate\Broadcasting\InteractsWithSockets::class, Illuminate\Queue\SerializesModels::class];
}

/** What PHP does with an event of this class, nothing when nobody hears it. Null for a class that doesn't say that it is one. */
function hearsEvent(string $class): ?string
{
    if (!in_array(Illuminate\Foundation\Events\Dispatchable::class, class_uses_recursive($class), true)) return null;
    $events = app('events');
    if (!$events instanceof Illuminate\Events\Dispatcher) return 'the application has a dispatcher of its own';
    if (is_subclass_of($class, Illuminate\Contracts\Broadcasting\ShouldBroadcast::class)) return 'it goes to a channel';
    return $events->getListeners($class) === [] ? '' : 'a listener of the application hears it';
}

/** What an object of this class does in PHP that its code, read as that of a class of the tests, doesn't say. */
function listenerGap(ReflectionClass $class, T\Class_ $node, bool $observes): string
{
    $finder = new PhpParser\NodeFinder;
    $parent = $class->getParentClass();
    if ($parent && !str_starts_with((string) $parent->getFileName(), app_path().'/')) return 'a parent that is no class of the application, '.$parent->getName();
    // The evaluator keeps those of the observers.
    foreach ($observes ? [] : $class->getProperties(ReflectionProperty::IS_STATIC) as $property) return "the static property \$$property->name, which other code may have changed";
    foreach ($class->getMethods() as $method) {
        if (in_array(strtolower($method->name), ['__get', '__set', '__isset', '__unset', '__call', '__callstatic', '__clone', '__destruct', '__set_state', '__debuginfo'], true)) return "its $method->name()";
        foreach ($method->getParameters() as $param) if ($param->isPassedByReference()) return "\$$param->name of $method->name(), which it takes by reference";
        if ($method->returnsReference()) return "$method->name(), which gives a reference";
    }
    foreach ($class->getTraits() as $name => $trait) if (!str_starts_with((string) $trait->getFileName(), app_path().'/') && !in_array($name, ofEvents(), true)) return "the trait $name";
    foreach ($node->stmts as $member) if ($member instanceof T\TraitUse && ($member->adaptations || array_diff(array_map(static fn (Node\Name $name): string => $name->toString(), $member->traits), ofEvents()))) return 'a trait with changes';
    if (property_exists(T\Property::class, 'hooks') && $finder->findFirst($node, static fn (Node $one): bool => ($one instanceof T\Property || $one instanceof Node\Param) && $one->hooks !== [])) return 'a property with hooks';
    if ($finder->findFirst($node, static fn (Node $one): bool => $one instanceof E\Yield_ || $one instanceof E\YieldFrom)) return 'a generator';
    for ($above = $parent; $above; $above = $above->getParentClass()) {
        // `static` of a method is the class of the object, and the code of a class has the one that it is written in.
        $code = (string) file_get_contents((string) $above->getFileName());
        if (preg_match('/\bnew static\b|\bstatic::|\binstanceof static\b/', $code)) return 'a parent that asks for its `static`, '.$above->getName();
        foreach ($above->getProperties(ReflectionProperty::IS_PRIVATE) as $property)
            if ($class->hasProperty($property->name) && $class->getProperty($property->name)->getDeclaringClass()->getName() !== $above->getName()) return "the property \$$property->name, which a parent has apart";
        foreach ($above->getMethods(ReflectionMethod::IS_PRIVATE) as $method)
            if ($class->hasMethod($method->name) && $class->getMethod($method->name)->getDeclaringClass()->getName() !== $above->getName()) return "the method $method->name(), which a parent has apart";
    }
    return '';
}

/** Why the object that the container gives for this class is not one that its constructor makes from what it asks for. */
function containerGap(ReflectionClass $class): string
{
    $name = $class->getName();
    if (containerGives($name) !== $name) return 'what a provider of the application says of it';
    if (!$class->isInstantiable()) return 'it makes no objects';
    foreach ($class->getAttributes() as $attribute) if (str_starts_with($attribute->getName(), 'Illuminate\\Container\\Attributes\\')) return 'its attribute '.$attribute->getName();
    $given = observerProperties($name);
    if (app()->isShared($name)) foreach ($class->getProperties() as $property)
        if (!$property->isStatic() && !isset($given[$property->name])) return "the application has one of it for everybody, which keeps \$$property->name";
    foreach ($class->getConstructor()?->getParameters() ?? [] as $param) {
        $type = $param->getType();
        if ($param->getAttributes()) return "the attribute of \$$param->name in its constructor";
        if ($param->isVariadic()) return "\$$param->name of its constructor, which takes any number";
        if ($type instanceof ReflectionNamedType && !$type->isBuiltin() ? $param->isOptional() : !$param->isOptional()) return "\$$param->name of its constructor";
    }
    return '';
}

/**
 * The properties of an object in the order in which PHP gives them, `public` or not, those of the parents first. None of one
 * with a value whose JSON the evaluator can't tell from its text, such as a date.
 *
 * @return array<string, string> `public`, `public?` when its type may be of a class, or ``
 */
function visibleProperties(ReflectionClass $class): array
{
    $found = ($parent = $class->getParentClass()) ? visibleProperties($parent) : [];
    foreach ($class->getProperties() as $property) {
        if ($property->isStatic() || $property->getDeclaringClass()->getName() !== $class->getName()) continue;
        $types = $property->getType() instanceof ReflectionUnionType ? $property->getType()->getTypes() : [$property->getType()];
        $plain = array_all($types, static fn (?ReflectionType $type): bool => $type instanceof ReflectionNamedType && ($type->isBuiltin() && !in_array($type->getName(), ['mixed', 'object', 'iterable', 'callable'], true) || enum_exists($type->getName()) || str_starts_with($type->getName(), 'App\\')));
        $found[$property->name] = $property->isPublic() ? ($plain ? 'public' : 'public?') : '';
    }
    return $found;
}

/** The code of a class with what PHP makes of its values by their types: those of its properties, and those that its methods give. */
function withTypes(T\Class_ $node, ReflectionClass $class, FactoryTranslator $translator): string
{
    $written = static function (?ReflectionType $type): string {
        $types = $type instanceof ReflectionUnionType ? $type->getTypes() : [$type];
        $names = array_map(static fn (?ReflectionType $one): string => $one instanceof ReflectionNamedType ? strtolower($one->getName()) : '', $types);
        if ($type?->allowsNull() && !in_array('null', $names, true)) $names[] = 'null';
        // Of a class, or of anything: PHP changes no value for it.
        return array_diff($names, ['int', 'float', 'string', 'bool', 'array', 'null']) ? '' : implode('|', $names);
    };
    $properties = $returns = [];
    foreach ($class->getProperties() as $property) if (($type = $written($property->getType())) !== '') $properties[$property->name] = $type;
    foreach ($class->getMethods() as $method) if (($type = $written($method->getReturnType())) !== '') $returns[strtolower($method->name)] = $type;
    $kinds = [];
    foreach ($class->getProperties() as $property) if (($type = $property->getType()) instanceof ReflectionNamedType && !$type->isBuiltin()) {
        if (enum_exists($type->getName())) $kinds[$property->name] = 'enum:'.$type->getName();
        elseif (is_a($type->getName(), DateTimeInterface::class, true)) $kinds[$property->name] = 'datetime';
    }
    $constants = ['__kinds' => $kinds, '__properties' => $properties, '__returns' => $returns, '__visible' => visibleProperties($class)];
    // A file without strict types, where PHP makes an integer of a text with one.
    if (!preg_match('/\bdeclare\s*\(\s*strict_types\s*=\s*1\s*\)/', (string) file_get_contents((string) $class->getFileName()))) $constants['__weak'] = true;
    $node = clone $node;
    $node->stmts = array_values(array_filter($node->stmts, static fn (Node $member): bool => !$member instanceof T\TraitUse));
    foreach ($constants as $name => $value) array_unshift($node->stmts, new T\ClassConst([new Node\Const_($name, PhpParser\BuilderHelpers::normalizeValue($value))]));
    return $translator->classBody($node, $class->getName());
}

/**
 * A static method of a model that only reads or writes what the class keeps for itself, `self::$generation++`: nothing
 * of the application runs in it, and a listener that calls it changes no row. Null for any other, and for one whose
 * property a test could read by itself, which has to ask the application in Rust.
 *
 * @param class-string $class
 */
function countedMethod(string $class, string $name, PhpParser\Parser $parser, FactoryTranslator $translator): ?string
{
    if (!method_exists($class, $name)) return null;
    $method = new ReflectionMethod($class, $name);
    if (!$method->isStatic() || $method->getDeclaringClass()->getName() !== $class || !($node = methodNode($method, $parser))) return null;
    $finder = new PhpParser\NodeFinder;
    $kept = $finder->findInstanceOf($node->stmts ?? [], E\StaticPropertyFetch::class);
    $own = static fn (E\StaticPropertyFetch $one): bool => isSelf($one->class) && $one->name instanceof Node\VarLikeIdentifier && property_exists($class, $one->name->name) && (new ReflectionProperty($class, $one->name->name))->isPrivate();
    if (!$kept || array_filter($kept, static fn (E\StaticPropertyFetch $one): bool => !$own($one)) || $finder->findFirst($node->stmts ?? [], static fn (Node $inner): bool => $inner instanceof E\CallLike || $inner instanceof E\Include_ || $inner instanceof E\Eval_)) return null;
    return $translator->portable('__observer', $node->params, $node->stmts ?? [], $class, true, $class);
}

/** Whether an object of the class is its methods and the objects that the container gives to its constructor, which does nothing else. */
function onlyGiven(ReflectionClass $class, PhpParser\Parser $parser): bool
{
    $given = observerProperties($class->getName());
    foreach ($class->getProperties() as $property) if (!$property->isStatic() && !isset($given[$property->name])) return false;
    $made = $class->getConstructor();
    return !$made || $class->isInstantiable() && $made->getNumberOfParameters() === count($given) && $made->getDeclaringClass()->getName() === $class->getName() && ($node = methodNode($made, $parser)) && !$node->stmts;
}

/** @return array<string, string> the objects that the container gives to an observer, by the property that keeps each. */
function observerProperties(string $class): array
{
    $found = [];
    foreach ((new ReflectionClass($class))->getConstructor()?->getParameters() ?? [] as $parameter) {
        $type = $parameter->getType();
        if ($parameter->isPromoted() && $type instanceof ReflectionNamedType && !$type->isBuiltin()) $found[$parameter->name] = $type->getName();
    }
    return $found;
}

/**
 * The class of what the container gives for another in this application: the one itself when nothing says more, the one
 * that a provider binds by its name, and null when only the container knows, which may run code of the application.
 */
function containerGives(string $type, int $depth = 0): ?string
{
    $container = app();
    $type = $container->getAlias($type);
    $of = static fn (string $name): array => (fn () => $this->{$name} ?? [])->call($container);
    // One that each class gets its own of.
    foreach ($of('contextual') as $given) if (isset($given[$type])) return null;
    foreach (['extenders', 'instances', 'resolvingCallbacks', 'beforeResolvingCallbacks', 'afterResolvingCallbacks'] as $changes)
        foreach (array_keys($of($changes)) as $known) if ($known === $type || $changes !== 'extenders' && $changes !== 'instances' && is_a($type, (string) $known, true)) return null;
    if (class_exists($type) || interface_exists($type)) foreach ((new ReflectionClass($type))->getAttributes() as $attribute) if (str_starts_with($attribute->getName(), 'Illuminate\\Container\\Attributes\\Bind')) return null;
    if (!$container->bound($type)) return $type;
    $made = $of('bindings')[$type]['concrete'] ?? null;
    // Laravel's own function around the name of a class: any other is the application's.
    if (!$made instanceof Closure || (new ReflectionFunction($made))->getFileName() !== (new ReflectionClass(Illuminate\Container\Container::class))->getFileName()) return null;
    $concrete = (new ReflectionFunction($made))->getStaticVariables()['concrete'] ?? null;
    return !is_string($concrete) || $depth > 8 ? null : ($concrete === $type ? $type : containerGives($concrete, $depth + 1));
}

/** The class of an object that the container gives to an observer or a service, for the methods that it has. */
function givenClass(string $type): string
{
    return containerGives($type) ?? $type;
}

/** When an observer hears its events: `queue`, `commit`, or at once. */
function observerHears(string $class): string
{
    if (is_subclass_of($class, Illuminate\Contracts\Queue\ShouldQueue::class)) return 'queue';
    return is_subclass_of($class, 'Illuminate\Contracts\Events\ShouldHandleEventsAfterCommit') || ((new ReflectionClass($class))->getDefaultProperties()['afterCommit'] ?? false) ? 'commit' : '';
}

/** @return array<string, string> */
function serviceProperties(string $class): array
{
    $reflection = new ReflectionClass($class);
    $made = $reflection->getConstructor();
    if ($made?->isInternal()) return [];
    $code = $made ? sourceOf($made) : '';
    // One that calls another method may set anything there.
    if (preg_match('/\$this->\w+\s*\(|parent::|static::|self::/', $code)) return [];
    $found = [];
    foreach ($reflection->getProperties(ReflectionProperty::IS_PUBLIC) as $property) {
        if ($property->isStatic() || $property->isPromoted() || !$property->hasDefaultValue() || !str_starts_with((string) $property->getDeclaringClass()->getFileName(), app_path().'/')) continue;
        $value = $property->getDefaultValue();
        if ((is_scalar($value) || $value === null && $property->hasType()) && !preg_match('/\$this->'.$property->name.'\b/', $code)) $found[$property->name] = json_encode($value, JSON_THROW_ON_ERROR | JSON_PRESERVE_ZERO_FRACTION);
    }
    return $found;
}

/** Whether get() of this cast of the application may give something for null: unless its code is sure to give null. */
function readsNull(string $class): bool
{
    if (!class_exists($class) || !method_exists($class, 'get')) return false;
    $get = new ReflectionMethod($class, 'get');
    if (!str_starts_with((string) $get->getFileName(), app_path().'/')) return false;
    if ($get->hasReturnType() && !$get->getReturnType()->allowsNull()) return true;
    $value = ($get->getParameters()[2] ?? null)?->getName();
    try {
        $code = (new ParserFactory())->createForHostVersion()->parse('<?php class Cast { '.sourceOf($get).' }');
    } catch (PhpParser\Error) {
        return true;
    }
    return $value === null || !givesNull($code[0]->stmts[0]->stmts ?? [], $value);
}

/** Whether these statements are sure to return null when the variable is null. @param list<T> $statements */
function givesNull(array $statements, string $value): bool
{
    foreach ($statements as $statement) {
        if ($statement instanceof T\Nop) continue;
        if ($statement instanceof T\Return_) return !$statement->expr || isNull($statement->expr, $value);
        if (!$statement instanceof T\If_ || $statement->elseifs || $statement->else) return false;
        $holds = holdsForNull($statement->cond, $value);
        if ($holds === false) continue;
        return $holds === true && givesNull($statement->stmts, $value);
    }
    return true;
}

/** Whether this expression is sure to be null when the variable is. */
function isNull(E $expr, string $value): bool
{
    if ($expr instanceof E\Variable) return $expr->name === $value;
    if ($expr instanceof E\ConstFetch) return $expr->name->toLowerString() === 'null';
    if ($expr instanceof E\BinaryOp\Coalesce) return isNull($expr->left, $value) && isNull($expr->right, $value);
    if ($expr instanceof E\Ternary) {
        $holds = holdsForNull($expr->cond, $value);
        $then = $expr->if ? isNull($expr->if, $value) : $holds === false;
        return ($holds === false || $then) && ($holds === true || isNull($expr->else, $value));
    }
    if ($expr instanceof E\NullsafeMethodCall || $expr instanceof E\NullsafePropertyFetch) return isNull($expr->var, $value);
    // What follows a ?-> in the same chain isn't run either.
    for ($from = $expr; $from instanceof E\MethodCall || $from instanceof E\PropertyFetch || $from instanceof E\ArrayDimFetch;) $from = $from->var;
    return $from !== $expr && ($from instanceof E\NullsafeMethodCall || $from instanceof E\NullsafePropertyFetch) && isNull($from, $value);
}

/** What a condition gives when the variable is null, or null when that isn't known. */
function holdsForNull(E $condition, string $value): ?bool
{
    $itself = static fn (?Node $node): bool => $node instanceof E\Variable && $node->name === $value;
    if ($itself($condition)) return false;
    if ($condition instanceof E\BooleanNot) return ($holds = holdsForNull($condition->expr, $value)) === null ? null : !$holds;
    if ($condition instanceof E\Instanceof_ && $itself($condition->expr)) return false;
    if ($condition instanceof E\Empty_ && $itself($condition->expr)) return true;
    if ($condition instanceof E\Isset_) return array_filter($condition->vars, $itself) ? false : null;
    if ($condition instanceof E\FuncCall && $condition->name instanceof Node\Name && count($condition->args) === 1 && $condition->args[0] instanceof Node\Arg && $itself($condition->args[0]->value)) return match ($condition->name->toLowerString()) {
        'is_null', 'blank' => true,
        'filled', 'is_string', 'is_array', 'is_int', 'is_float', 'is_bool', 'is_numeric', 'is_object', 'is_scalar' => false,
        default => null,
    };
    if ($condition instanceof E\BinaryOp\BooleanOr || $condition instanceof E\BinaryOp\BooleanAnd) {
        $sides = [holdsForNull($condition->left, $value), holdsForNull($condition->right, $value)];
        $decides = $condition instanceof E\BinaryOp\BooleanOr;
        return in_array($decides, $sides, true) ? $decides : (in_array(null, $sides, true) ? null : !$decides);
    }
    if ($condition instanceof E\BinaryOp\Identical || $condition instanceof E\BinaryOp\NotIdentical) {
        $other = $itself($condition->left) ? $condition->right : ($itself($condition->right) ? $condition->left : null);
        $null = $other instanceof E\ConstFetch && $other->name->toLowerString() === 'null';
        if (!$null && !$other instanceof Node\Scalar && !$other instanceof E\Array_ && !$other instanceof E\UnaryMinus) return null;
        return $null === $condition instanceof E\BinaryOp\Identical;
    }
    return null;
}

/** @return array<string, string> what the application declares in its model that Eloquent has no use for: empty for one that its own setAttribute() changes, which doesn't run here. */
function modelProperties(string $class): array
{
    $found = [];
    $setter = new ReflectionMethod($class, 'setAttribute');
    $setterSource = str_starts_with((string) $setter->getFileName(), app_path().'/') ? sourceOf($setter) : '';
    $defaults = (new ReflectionClass($class))->getDefaultProperties();
    // One of Eloquent, which is on unless the class says otherwise.
    if (!$defaults['timestamps']) $found['timestamps'] = 'false';
    foreach ((new ReflectionClass($class))->getProperties() as $property) {
        if ($property->isStatic() || property_exists(Illuminate\Database\Eloquent\Model::class, $property->name) || !str_starts_with((string) $property->getDeclaringClass()->getFileName(), app_path().'/')) continue;
        $json = json_encode($defaults[$property->name] ?? null, PLAIN_JSON);
        if ($json !== false && (!$property->hasType() || array_key_exists($property->name, $defaults))) $found[$property->name] = preg_match('/\$this->'.preg_quote($property->name, '/').'\b/', $setterSource) ? '' : $json;
    }
    return $found;
}
