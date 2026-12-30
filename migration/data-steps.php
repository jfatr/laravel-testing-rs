<?php
declare(strict_types=1);

use PhpParser\Node\{Arg, Identifier, Name};
use PhpParser\Node\Expr as E;

// Whether the evaluator of unit/backend.rs answers a step of a browser test, before anything is compiled. A step that it
// can't answer sends its case to PHP with the reason. What this misses fails when the test runs, with `needs PHP`: the
// evaluator never guesses.
final class DataSteps
{
    // What the facades keep in the PHP process, or the application in Rust can't be asked the same way.
    private const array APART=['Mail'=>'fake','Queue'=>'fake','Bus'=>'fake','Notification'=>'fake','Event'=>'fake','Http'=>'fake','Storage'=>'disk',
        'Cache'=>'cache','Session'=>'session','Config'=>'configuration','Artisan'=>'command','Process'=>'fake','Sanctum'=>'token','Feature'=>'feature flag',
        'Log'=>'log','Redis'=>'Redis connection','Gate'=>'policy','Schema'=>'schema','Auth'=>'session of the PHP process'];
    private const array SETTINGS=['config','cache','session','app','resolve','event','fake','encrypt','decrypt','auth','dispatch','dispatch_sync','storage_path','base_path','view','trans','__'];
    private const array CREATES=['create','factory','firstOrCreate','updateOrCreate','createMany','forceCreate','createOne','createQuietly','insert'];
    private const array FACTORY=['make'=>1,'makeOne'=>1,'raw'=>1,'afterCreating'=>1,'afterMaking'=>1,'recycle'=>1,'lazy'=>1,'configure'=>1,'connection'=>1,'crossJoinSequence'=>1];
    private array $known;
    private static ?PhpParser\Parser $parser=null;

    // $models: App\Models\Task => {gap, updates, states: {name: gap}, relations: {name: class}, accessors: [], columns: []}
    public function __construct(private array $models, private array $functions=[])
    {
        $evaluator=file_get_contents(__DIR__.'/unit/backend.rs').file_get_contents(__DIR__.'/unit/language.rs').file_get_contents(__DIR__.'/unit/models.rs').file_get_contents(__DIR__.'/unit/browser.rs');
        preg_match_all('/"(\w+)"/',$evaluator,$names);
        $this->known=array_fill_keys($names[1],true);
    }

    public function __invoke(string $php): ?string
    {
        self::$parser??=(new PhpParser\ParserFactory)->createForHostVersion();
        try {
            $tree=self::$parser->parse("<?php ($php);") ?? [];
        } catch (PhpParser\Error) {
            return 'a step that is not one expression: '.self::shorter($php);
        }
        foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree,PhpParser\Node\Expr::class) as $x) {
            if ($why=$this->gap($x)) return $why;
        }
        return null;
    }

    private static function shorter(string $php): string
    {
        $php=trim(preg_replace('/\s+/',' ',$php));
        return mb_strlen($php)>90 ? mb_substr($php,0,87).'...' : $php;
    }

    private function gap(E $x): ?string
    {
        if ($x instanceof E\FuncCall && $x->name instanceof Name) {
            $name=ltrim((string)$x->name,'\\');
            if (str_starts_with($name,'PestRustUnit\\')) $name=substr($name,13);
            if ($name==='config' && $x->args) return 'config() of the PHP application';
            if (in_array($name,self::SETTINGS,true)) return "$name() of the PHP application";
            return isset($this->known[$name]) || in_array($name,$this->functions,true) ? null : "$name() has no Rust form";
        }
        if ($x instanceof E\StaticCall && $x->class instanceof Name && $x->name instanceof Identifier) {
            $class=ltrim((string)$x->class,'\\');
            $method=(string)$x->name;
            if ($model=$this->models[$class] ?? null) {
                if (in_array($method,self::CREATES,true) && ($model['gap'] ?? null)) return $model['gap'];
                return isset($this->known[$method]) ? null : "$class::$method() has no Rust form";
            }
            $short=substr(strrchr('\\'.$class,'\\'),1);
            if ($what=self::APART[$short] ?? null) return "$short::$method(): the $what is in the PHP process";
            return in_array($short,['DB','Carbon','CarbonImmutable','Date','Str','Hash','Arr'],true) && isset($this->known[$method]) ? null : "$short::$method() has no Rust form";
        }
        if ($x instanceof E\New_) {
            $class=$x->class instanceof Name ? ltrim((string)$x->class,'\\') : 'class';
            if (!isset($this->models[$class])) return "new $class has no Rust form";
            return $this->models[$class]['gap'] ?? null;
        }
        if (($x instanceof E\MethodCall || $x instanceof E\NullsafeMethodCall) && $x->name instanceof Identifier) return $this->method($x,(string)$x->name);
        if (($x instanceof E\PropertyFetch || $x instanceof E\NullsafePropertyFetch) && $x->name instanceof Identifier) {
            $name=(string)$x->name;
            $column=array_any($this->models,static fn($model)=>in_array($name,$model['columns'],true));
            foreach ($this->models as $class=>$model) if (!$column && in_array($name,$model['accessors'],true)) return "->$name of $class is an accessor of PHP";
        }
        if ($x instanceof E\Include_ || $x instanceof E\Eval_ || $x instanceof E\ShellExec) return 'PHP that it runs from elsewhere';
        return null;
    }

    private function method(E\MethodCall|E\NullsafeMethodCall $x, string $method): ?string
    {
        $class=self::factoryOf($x);
        if ($class!==null && isset($this->models[$class])) {
            $model=$this->models[$class];
            if (isset(self::FACTORY[$method])) return "$class::factory()->$method() has no Rust form";
            if (array_key_exists($method,$model['states'])) return $model['states'][$method];
            foreach ($x->args as $arg) if ($arg instanceof Arg && ($arg->value instanceof E\Closure || $arg->value instanceof E\ArrowFunction) &&
                in_array($method,['state','create','sequence','set'],true)) return "$class::factory()->$method() with a function";
            if (preg_match('/^(has|for)([A-Z]\w*)$/',$method,$magic) && $method!=='hasAttached') {
                $relation=lcfirst($magic[2]);
                $related=$model['relations'][$relation] ?? null;
                if ($related===null) return "$class has no relation $relation";
                return $this->models[$related]['gap'] ?? null;
            }
            if (($model['afterCreating'] ?? false) && in_array($method,['has','hasAttached'],true)) return "$class::factory()->$method() before its afterCreating()";
            return isset($this->known[$method]) ? null : "$class::factory()->$method() has no Rust form";
        }
        if (preg_match('/^(add|sub)(Second|Minute|Hour|Day|Week|Month|Year)s?$/',$method)) return null;
        if (in_array($method,['utc','setTimezone','tz','timezone','shiftTimezone'],true)) return "->$method() of a date, which the evaluator keeps in the application's timezone";
        // $project->tasks()->create(): the class that the relation makes.
        if (in_array($method,self::CREATES,true) && $x->var instanceof E\MethodCall && $x->var->name instanceof Identifier) {
            foreach ($this->models as $model) if ($related=$model['relations'][(string)$x->var->name] ?? null) if ($gap=$this->models[$related]['gap'] ?? null) return $gap;
        }
        if (isset($this->known[$method]) || array_any($this->models,static fn($model)=>isset($model['relations'][$method]))) return null;
        return "->$method() has no Rust form";
    }

    // The model of `Model::factory()->...`, or null.
    private static function factoryOf(E $x): ?string
    {
        while ($x instanceof E\MethodCall) $x=$x->var;
        return $x instanceof E\StaticCall && $x->class instanceof Name && $x->name instanceof Identifier && (string)$x->name==='factory' ? ltrim((string)$x->class,'\\') : null;
    }
}
