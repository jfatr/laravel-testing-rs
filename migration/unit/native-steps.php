<?php
declare(strict_types=1);

use PhpParser\Node\{Arg, Identifier, Name};
use PhpParser\Node\Expr as E;
use PhpParser\Node\Scalar as S;
use PhpParser\Node\Stmt as T;

// Writes the PHP of a step as Rust when testing.rs has its words for it: factories with their
// states, and the attributes, keys and saves of a model. It reads the steps that RustTidy
// joined, so each one is a whole PHP expression; any other stays in php!(...).
final class RustSteps
{
    private const array MODEL = ['getRouteKey'=>'route_key','getKey'=>'key','fresh'=>'fresh','refresh'=>'refresh','save'=>'save','delete'=>'delete'];
    // Methods of testing.rs's Factory: a state with one of these names goes through call().
    private const array FACTORY = ['call','count','create','make','state','for_'];

    // State in Rust => its parameters, for this file's states! { ... }
    public array $states = [];
    private static ?PhpParser\Parser $parser = null;
    private string $php = '';
    private string $macro = '';
    // Variables of the step: name => its Rust expression, or null for the Rust variable of that name.
    private array $args = [];
    private array $values = [];
    // How many steps the Rust written so far takes, and which of its arguments it has read.
    private int $steps = 0;
    private array $read = [];

    // $model: PHP class => its name in this file's models!, or null. $class: a name in a snippet => PHP class.
    public function __construct(private Closure $model, private Closure $class) {}

    public function apply(string $code): string
    {
        $mask = RustSource::mask($code);
        $out = '';
        $at = 0;
        while (preg_match('~\b(php(?:_strict)?!)\(app, ~',$mask,$m,PREG_OFFSET_CAPTURE,$at)) {
            $start = $m[0][1];
            $open = $start+strlen($m[1][0]);
            $end = RustSource::close($mask,$open);
            $inner = substr($code,$open+1,$end-$open-1);
            $next = $code[$end+1] ?? '';
            $out .= substr($code,$at,$start-$at);
            $at = $end+1;
            $before = $this->states;
            $new = $this->step($m[1][0],$inner,substr($code,0,$start),$next==='?');
            if ($new===null) {
                $this->states = $before;
                // The values that the step takes can have steps of their own.
                $new = $m[1][0].'('.$this->apply($inner).')';
            } elseif ($next==='?') ++$at;
            $out .= $new;
        }
        return $out.substr($code,$at);
    }

    private function step(string $macro, string $inner, string $before, bool $fails): ?string
    {
        $parts = RustSource::split($inner);
        $php = self::text($parts[1] ?? '');
        // Without `?` the step gives a Result, which only a whole step of PHP does.
        if (!$fails || $php===null || str_contains($php,'/*') || !preg_match('~^\$\w+->|::factory\(~',$php)) return null;
        self::$parser ??= (new PhpParser\ParserFactory)->createForHostVersion();
        try {
            $tree = self::$parser->parse("<?php $php;");
        } catch (PhpParser\Error) {
            return null;
        }
        if (count($tree)!==1 || !$tree[0] instanceof T\Expression) return null;
        $this->php = "<?php $php;";
        $this->macro = $macro;
        $this->args = $this->values = $this->read = [];
        $this->steps = 0;
        // The variables of this function, which starts at the last `fn`.
        $scope = RustSource::mask(substr($before,(int)strrpos($before,"\nfn ")));
        if (($public=strrpos($before,"\npub fn "))!==false && $public>(int)strrpos($before,"\nfn ")) $scope = RustSource::mask(substr($before,$public));
        foreach (array_slice($parts,2) as $part) {
            if (!preg_match('~\A([a-z_]\w*)(?:\s*=\s*(.+))?\z~s',$part,$m)) return null;
            $this->args[$m[1]] = isset($m[2]) ? $this->apply($m[2]) : null;
            $this->values[$m[1]] = preg_match('~\blet (?:mut )?'.$m[1].'\b|\b'.$m[1].': Value\b~',$scope)===1;
        }
        $rust = $this->value($tree[0]->expr);
        // Every value that the step was given has its place in the Rust one.
        return $rust===null || array_diff_key($this->args,$this->read) || $this->steps===0 ? null : $rust[1];
    }

    private static function text(string $literal): ?string
    {
        if (preg_match('~\Ar(#*)"(.*)"\1\z~s',$literal,$m)) return $m[2];
        return preg_match('~\A"[^"\\\\]*"\z~s',$literal) ? substr($literal,1,-1) : null;
    }

    // [kind, Rust]: `name` is a Rust variable, `text` converts to a value and `value` is one.
    private function value($x): ?array
    {
        if ($x instanceof E\Variable) {
            if (!is_string($x->name) || !array_key_exists($x->name,$this->args)) return null;
            $rust = $this->args[$x->name];
            if ($rust===null) {
                $this->read[$x->name] = true;
                return ['name',$x->name];
            }
            // Rust evaluated it before the rest of the step, and once.
            if (isset($this->read[$x->name]) || ($this->steps && preg_match('~[(!?]~',$rust))) return null;
            $this->read[$x->name] = true;
            return ['text',$rust];
        }
        if ($x instanceof S\String_) return ['text',quoteRs($x->value)];
        if ($x instanceof S\Int_) return ['text',(string)$x->value];
        if ($x instanceof E\ConstFetch) return match (strtolower((string)$x->name)) {
            'null'=>['text','Null'], 'true'=>['text','true'], 'false'=>['text','false'], default=>null,
        };
        if ($x instanceof E\Array_) return $this->items($x);
        if ($x instanceof E\PropertyFetch && $x->name instanceof Identifier) {
            $on = $this->receiver($x->var);
            return $on===null ? null : $this->done("$on.attr(".quoteRs((string)$x->name).')?');
        }
        if ($x instanceof E\Assign && $x->var instanceof E\PropertyFetch && $x->var->name instanceof Identifier &&
            $x->var->var instanceof E\Variable && $x->var->var->name==='this') {
            // A factory in the assignment can have PHP steps, which need the application that set_attr() holds.
            $value = $this->value($x->expr);
            return $value===null || str_contains($value[1],'(app, ') ? null
                : $this->done('app.set_attr('.quoteRs((string)$x->var->name).', '.$this->argument($value).')?');
        }
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier) return null;
        $name = (string)$x->name;
        if (isset(self::MODEL[$name]) && !$x->args) {
            // Those of the test itself are the test's.
            if ($x->var instanceof E\Variable && $x->var->name==='this') return null;
            $on = $this->receiver($x->var);
            return $on===null ? null : $this->done("$on.".self::MODEL[$name].'()?');
        }
        return $name==='create' || $name==='make' ? $this->factory($x) : null;
    }

    private function done(string $rust): array
    {
        ++$this->steps;
        return ['value',$rust];
    }

    private function receiver($x): ?string
    {
        if ($x instanceof E\Variable && $x->name==='this') return 'app';
        $on = $this->value($x);
        return $on===null || $on[0]==='text' ? null : $on[1];
    }

    private function argument(array $value): string
    {
        if ($value[0]!=='name') return $value[1];
        return $this->values[$value[1]] ? '&'.$value[1] : $value[1].'.clone()';
    }

    private function items(E\Array_ $x): ?array
    {
        $keys = $values = [];
        foreach ($x->items as $item) {
            if (!$item || $item->unpack || $item->byRef) return null;
            if ($item->key && (!$item->key instanceof S\String_ || is_numeric($item->key->value))) return null;
            $value = $this->given($item->value);
            if ($value===null) return null;
            if ($item->key) $keys[] = quoteRs($item->key->value);
            $values[] = $value;
        }
        if (!$keys) return ['text','list!['.implode(', ',$values).']'];
        if (count($keys)!==count($values)) return null;
        return ['text','json!({ '.implode(', ',array_map(static fn($key,$value)=>"$key: ".self::member($value),$keys,$values)).' })'];
    }

    // A value inside json!({ ... }), whose macro takes one token tree.
    private static function member(string $rust): string
    {
        if ($rust==='Null') return 'null';
        if (preg_match('~\A&([a-z_]\w*)\z~',$rust,$m)) return $m[1];
        if (preg_match('~\A(?:json!\((\{.*\})\)|list!(\[\]))\z~s',$rust,$m)) return $m[1] ?: $m[2];
        return preg_match('~\A(?:\d+|true|false|"(?:\\\\.|[^"\\\\])*")\z~s',$rust) ? $rust : "($rust)";
    }

    // A value for a factory: in Rust, or else the step of PHP that gives it.
    private function given($x): ?string
    {
        [$steps,$read,$states] = [$this->steps,$this->read,$this->states];
        $value = $this->value($x);
        if ($value!==null) return $this->argument($value);
        [$this->steps,$this->read,$this->states] = [$steps,$read,$states];
        $php = substr($this->php,$x->getStartFilePos(),$x->getEndFilePos()+1-$x->getStartFilePos());
        $list = '';
        foreach ($this->args as $name=>$rust) {
            if (!preg_match('~\$'.$name.'\b~',$php)) continue;
            if ($rust!==null && (isset($this->read[$name]) || ($this->steps && preg_match('~[(!?]~',$rust)))) return null;
            $this->read[$name] = true;
            $list .= ", $name".($rust===null ? '' : " = $rust");
        }
        ++$this->steps;
        return $this->macro.'(app, '.RustSource::literal($php).$list.')?';
    }

    private static function arguments(array $args): ?array
    {
        foreach ($args as $arg) if (!$arg instanceof Arg || $arg->name || $arg->unpack || $arg->byRef) return null;
        return array_map(static fn($arg)=>$arg->value,$args);
    }

    // Tag::factory()->item()->withCompany($company)->create(['name' => 'x'])
    private function factory(E\MethodCall $x): ?array
    {
        $given = self::arguments($x->args);
        if ($given===null || count($given)>1) return null;
        $calls = [];
        for ($base=$x->var;$base instanceof E\MethodCall;$base=$base->var) {
            if (!$base->name instanceof Identifier || ($args=self::arguments($base->args))===null) return null;
            array_unshift($calls,[(string)$base->name,$args]);
        }
        if (!$base instanceof E\StaticCall || !$base->class instanceof Name || !$base->name instanceof Identifier ||
            (string)$base->name!=='factory' || $base->class->isSpecialClassName()) return null;
        if ($base->args) {
            $first = self::arguments($base->args);
            if ($first===null || count($first)!==1 || !$first[0] instanceof S\Int_) return null;
            array_unshift($calls,['count',$first]);
        }
        $model = ($this->model)(($this->class)((string)$base->class->toCodeString()));
        if ($model===null) return null;
        $chain = '';
        foreach ($calls as [$name,$args]) {
            $values = [];
            foreach ($args as $arg) {
                $value = $this->given($arg);
                if ($value===null) return null;
                $values[] = $value;
            }
            $chain .= $this->state($name,$args,$values);
        }
        $columns = [];
        if ($given && $given[0] instanceof E\Array_ && (string)$x->name==='create') {
            foreach ($given[0]->items as $item) {
                if (!$item || !$item->key instanceof S\String_ || !preg_match('/^[a-z_][a-z0-9_]*$/D',$item->key->value) ||
                    $item->unpack || $item->byRef || isset($columns[$item->key->value])) { $columns = null; break; }
                $columns[$item->key->value] = $item->value;
            }
        } elseif ($given) $columns = null;
        if ($columns===null) {
            // create($attributes) is state($attributes)->create() in Laravel too.
            if (($value=$this->given($given[0]))===null) return null;
            $chain .= ".state($value)";
            $columns = [];
        }
        foreach ($columns as $column=>$value) {
            if (($value=$this->given($value))===null) return null;
            $columns[$column] = (self::keyword($column) ? 'r#' : '')."$column: $value";
        }
        return $this->done($columns ? "create!($model::factory()$chain { ".implode(', ',$columns).' }).await?'
            : "$model::factory()$chain.{$x->name}().await?");
    }

    private function state(string $name, array $args, array $values): string
    {
        $list = implode(', ',$values);
        if (($name==='count' || $name==='state') && count($values)===1) return ".$name($list)";
        if ($name==='for' && count($values)===1) return ".for_($list)";
        $rust = strtolower(preg_replace('/(?<=[a-z0-9])(?=[A-Z])/','_',$name));
        $back = lcfirst(str_replace('_','',ucwords($rust,'_')));
        $names = [];
        foreach ($args as $arg) {
            $base = match (true) {
                $arg instanceof E\Variable && is_string($arg->name)=>$arg->name,
                $arg instanceof E\PropertyFetch && $arg->name instanceof Identifier=>(string)$arg->name,
                default=>'value',
            };
            $base = strtolower(preg_replace('/(?<=[a-z0-9])(?=[A-Z])/','_',$base));
            if (!preg_match('/^[a-z][a-z0-9_]*$/D',$base) || preg_match('/^arg\d/',$base) || self::keyword($base)) $base = 'value';
            for ($parameter=$base,$i=2;in_array($parameter,$names,true);++$i) $parameter = $base.'_'.$i;
            $names[] = $parameter;
        }
        // Rust has no optional parameters: a second form of a state gives its PHP name.
        if ($back!==$name || in_array($rust,self::FACTORY,true) || self::keyword($rust) ||
            count($this->states[$rust] ?? $names)!==count($names)) return '.call('.quoteRs($name).", list![$list])";
        $this->states[$rust] ??= $names;
        return ".$rust($list)";
    }

    private static function keyword(string $name): bool
    {
        return in_array($name,['as','async','await','box','break','const','continue','crate','do','dyn','else','enum','extern','false','final',
            'fn','for','gen','if','impl','in','let','loop','macro','match','mod','move','mut','override','priv','pub','ref','return','self',
            'static','struct','super','trait','true','try','type','typeof','unsafe','unsized','use','virtual','where','while','yield','abstract','become'],true);
    }
}
