<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

/** PHP refuses an arrow function after |> without parentheses, and the printer of the parser can leave them out. */
final class UnitPrinter extends PhpParser\PrettyPrinter\Standard
{
    protected function pExpr_BinaryOp_Pipe(E\BinaryOp\Pipe $node, int $precedence, int $lhsPrecedence): string
    {
        return '(('.$this->p($node->left).') |> ('.$this->p($node->right).'))';
    }
}

// Application fixtures often loop in pure PHP: a map() callback, a row builder or
// a helper called thousands of times. Crossing the bridge for every step costs far
// more than the step. Keep such a body in PHP when it makes no check, touches no
// testing API and only captures values. Test bodies and their checks stay in Rust.
trait UnitNative
{
    private const NATIVE_FUNCTIONS = '/^(?:array_\w+|str_\w+|mb_(?:str\w*|substr\w*|convert_case|chr|ord)|is_\w+|ctype_\w+|json_(?:encode|decode|last_error|last_error_msg|validate)|preg_\w+|'.
        'str(?:len|tok|pos|rpos|ipos|str|rev|tolower|toupper|tr|cmp|casecmp|natcmp|ncmp|rchr|totime|val)|substr\w*|[a-z]?sort|u[ak]?sort|[ak]r?sort|rsort|natsort|natcasesort|[lr]?trim|chop|'.
        'implode|explode|join|sprintf|vsprintf|number_format|ucfirst|lcfirst|ucwords|nl2br|wordwrap|chunk_split|chr|ord|addslashes|htmlspecialchars|html_entity_decode|htmlentities|strip_tags|'.
        'count|sizeof|in_array|range|compact|current|key|next|prev|reset|end|iterator_\w+|shuffle|min|max|abs|round|floor|ceil|intdiv|fmod|pow|sqrt|log|exp|pi|'.
        'mt_srand|mt_rand|mt_getrandmax|srand|rand|random_int|random_bytes|uniqid|intval|floatval|boolval|settype|gettype|get_debug_type|get_class|get_parent_class|'.
        'method_exists|property_exists|class_exists|interface_exists|enum_exists|trait_exists|get_declared_classes|scandir|is_a|is_subclass_of|spl_object_id|spl_object_hash|call_user_func|call_user_func_array|'.
        'base64_encode|base64_decode|bin2hex|hex2bin|md5|sha1|hash|hash_hmac|crc32|serialize|unserialize|http_build_query|parse_str|parse_url|rawurlencode|rawurldecode|urlencode|urldecode|'.
        'pack|unpack|gz(?:compress|uncompress|encode|decode|deflate|inflate)|date|mktime|gmdate|checkdate|basename|dirname|pathinfo|version_compare|similar_text|levenshtein|'.
        'app|resolve|config|route|url|request|tenancy|collect|now|today|data_get|data_set|data_fill|data_forget|head|last|tenant|fake|optional|value|tap|with|transform|blank|filled|e|__|trans|trans_choice|'.
        'class_basename|class_uses_recursive|image\w+|getimagesize\w*|mime_content_type|simplexml_load_string|libxml_\w+|iconv|utf8_\w+|filesize|filemtime|file|file_exists|file_get_contents|glob|realpath|'.
        'token_get_all|token_name|hash_file|md5_file|sha1_file|fclose|fread|fgets|fgetcsv|fputcsv|feof|rewind|ftell|fseek|stream_get_contents|microtime|hrtime|time|usleep|memory_get_usage|'.
        'base_path|app_path|database_path|resource_path|lang_path|config_path|throw_if|throw_unless|once|literal|fluent|logger|str)$/D';
    private const NATIVE_CLASSES = '/^\\\\(?:App\\\\|Database\\\\|Carbon\\\\|Ramsey\\\\Uuid\\\\|PhpOffice\\\\|Spatie\\\\Permission\\\\|Laravel\\\\Pennant\\\\Feature$|Symfony\\\\Component\\\\ExpressionLanguage\\\\|LaravelJsonApi\\\\|GuzzleHttp\\\\|Psr\\\\|Symfony\\\\Component\\\\HttpFoundation\\\\|'.
        'Faker\\\\|Tests\\\\(?!(?:\\w+\\\\)*\\w*TestCase$)|Laravel\\\\Sanctum\\\\Sanctum$|Illuminate\\\\Testing\\\\TestResponse$|Worksome\\\\RequestFactories\\\\|Illuminate\\\\(?:Database|Contracts|Validation)\\\\|Illuminate\\\\Http\\\\(?:UploadedFile|Request|Client\\\\(?:Request|Response|\\w+Exception))$|'.
        'Illuminate\\\\Support\\\\(?:Once|Str|Arr|Collection|LazyCollection|Carbon|Number|Fluent|Stringable|HtmlString|MessageBag)$|'.
        'Illuminate\\\\Support\\\\Facades\\\\(?:Http|Config|URL|DB|Storage|Validator|Hash|Crypt|Lang|Date|Schema|Route)$|'.
        '(?:PhpToken|Symfony\\\\Component\\\\Finder\\\\(?:Finder|SplFileInfo)|SplFileInfo|FilesystemIterator|Recursive\w+|DateTime\w*|DateInterval|DatePeriod|Array(?:Object|Iterator)|stdClass|Closure|Generator|WeakMap|SplObjectStorage|Stringable|JsonSerializable|Traversable|Iterator\w*|Countable|'.
        'Reflection\w+|\w*Exception|\w*Error|Throwable|UnitEnum|BackedEnum|DOM\w+|SimpleXMLElement|Imagick\w*|ZipArchive|finfo|NumberFormatter|IntlDateFormatter|Normalizer)$)/D';
    // Writers only run through a guard that keeps them in the temporary or storage roots.
    private const NATIVE_WRITERS = ['file_put_contents','unlink','mkdir','rmdir','touch','rename','copy','fopen'];
    private const FILE_READERS = ['allFiles','files','directories','get','exists','missing','isFile','isDirectory','isReadable',
        'glob','lines','json','hash','size','lastModified','extension','name','basename','dirname','mimeType','type'];

    // What needs the test itself, or the scope where the closure is written.
    private const NOT_KEPT = ['expect','visit','test','it','extract','get_defined_vars','func_get_args','func_get_arg','func_num_args','eval','exit','die'];

    private int $fuseFloor = 0;
    private array $issued = [];

    // $this->service->find($id) reads as three calls: the context, its property and the
    // method. When the previous call only feeds this one, send both as one expression.
    // PHP evaluates the operands in the same order, so nothing else changes.
    private function fuse(string $symbol, array $args): array
    {
        $limit=PHP_INT_MAX;
        while (true) {
            // Only plain calls whose operands are evaluated exactly once, before the call.
            if (strlen($symbol)>1200 || preg_match('/\$args(?!\[\d+\])|\?\?|\?:|\s\?\s|&&|\|\||\binstanceof\b|\bisset\b|\bempty\b|^@|\bmatch\b|\bthrow\b|\byield\b/',$symbol) ||
                (preg_match('/\bfn\s*\(|\bfunction\s*\(/',$symbol) && !preg_match('/^\(static fn\([^()$]+\$v\) => \$v\)\(\$args\[0\]\)$/D',$symbol)) ||
                preg_match('/^\\\\?(?:array_(?:push|pop|shift|unshift|splice|multisort|walk\w*)|[a-z]*sort|shuffle|end|reset|next|prev|current|key|each|data_(?:set|fill|forget)|settype|preg_match\w*|str_i?replace|similar_text|compact|extract|unset|new class|\(\$args\[0\] )/i',$symbol))
                return [$symbol,$args];
            for ($at=count($this->lines)-1;$at>=0 && ($this->lines[$at]==='' || self::isSourceMarker($this->lines[$at]));--$at);
            if ($at<$this->fuseFloor) return [$symbol,$args];
            $position=null;
            foreach ($args as $i=>$arg) if (isset($this->issued[$arg]) && $this->issued[$arg][2]===$this->lines[$at]) {
                if ($position!==null) return [$symbol,$args];
                $position=$i;
            }
            if ($position===null || $position>=$limit) return [$symbol,$args];
            [$inner,$inputs,,$fresh]=$this->issued[$args[$position]];
            if ((int)$inner[0]!==(int)$this->strict) return [$symbol,$args];
            $inner=substr($inner,1);
            if (preg_match('/\$args(?!\[\d+\])|^throw\b|^@/',$inner) || substr_count($symbol,'$args['.$position.']')!==1) return [$symbol,$args];
            foreach ($args as $i=>$arg) if ($i!==$position &&
                (str_contains($arg,$args[$position]) || preg_match('/app\.|[{]|_checks/',$arg))) return [$symbol,$args];
            // The operands must stay in the order in which Rust computed them.
            preg_match_all('/\$args\[(\d+)\]/',$symbol,$order);
            $order=array_map(intval(...),$order[1]);
            $sorted=$order;
            sort($sorted);
            if ($order!==$sorted || count(array_unique($order))!==count($order)) return [$symbol,$args];
            $shift=count($inputs)-1;
            $inner=preg_replace_callback('/\$args\[(\d+)\]/',static fn($m)=>'$args['.($m[1]+$position).']',$inner);
            if (!preg_match('/^(?:context\(\)|\$args\[\d+\]|\\\\?[A-Za-z][\w\\\\]*(?:::\w+)?(?:\(\))?|new \S+\(\))(?:->\w+(?:\(\))?)*$/D',$inner) || str_starts_with($inner,'new '))
                $inner='('.$inner.')';
            $symbol=preg_replace_callback('/\$args\[(\d+)\]/',static fn($m)=>(int)$m[1]===$position ? $inner :
                '$args['.($m[1]>$position ? $m[1]+$shift : $m[1]).']',$symbol);
            array_splice($args,$position,1,$inputs);
            $previous=$this->issued[array_key_first(array_filter($this->issued,fn($entry)=>$entry[2]===$this->lines[$at]))];
            if ($fresh && array_key_last($this->bindings)===$previous[0]) array_pop($this->bindings);
            $this->lines[$at]='';
            $limit=$position+1;
        }
    }

    private array $nativeFunctions = [];
    private array $nativeHelpers = [];
    private array $nativeFresh = [];
    private int $nativeDepth = 0;

    private function needsFreshApplication(string $code): bool
    {
        if (str_contains($code,'\\Illuminate\\Support\\Facades\\') ||
            preg_match('/\b(?:app|resolve|filament|request|session|cache|auth|event|config|route|redirect|view)\(/i',$code) || $this->callsPackage($code)) return true;
        preg_match_all('/PestRustUnit\\\\(native_\w+)/',$code,$match);
        foreach ($match[1] as $name) if ($this->nativeFresh[$name] ?? true) return true;
        return false;
    }

    // The closure of a case that serves its application, as PHP has it: a request, an event or a fake can call it
    // while Rust waits for the browser. It takes no page and makes no check that the test has to count.
    private bool $isKept = false;
    private function keptClosure(E\Closure|E\ArrowFunction $fn): ?string
    {
        $this->isKept=true;
        try { return $this->nativeClosure($fn); } finally { $this->isKept=false; }
    }

    private function nativeClosure(E\Closure|E\ArrowFunction $fn): ?string
    {
        if ($this->browser && !$this->isKept || $fn->byRef || $fn->attrGroups) return null;
        $captured=$shared=[];
        if ($fn instanceof E\Closure) {
            foreach ($fn->uses as $use) {
                if (!isset($this->variables[$use->var->name])) return null;
                if ($use->byRef) {
                    // The variable of the test and that of the closure are the same property of a PHP object.
                    if (!$this->isKept || !str_starts_with($this->references[$use->var->name] ?? '','_promoted_')) return null;
                    $shared[$use->var->name]=true;
                }
                $captured[$use->var->name]=true;
            }
        } else {
            foreach ((new PhpParser\NodeFinder)->findInstanceOf([$fn->expr],E\Variable::class) as $variable) {
                if (!is_string($variable->name)) return null;
                if ($variable->name!=='this' && isset($this->variables[$variable->name])) $captured[$variable->name]=true;
                // PHP has no page to give it.
                elseif ($this->isKept && (isset($this->pageNames()[$variable->name]) || isset($this->inlineClosures[$variable->name]) || isset($this->pageObjects[$variable->name]))) return null;
            }
            foreach ($fn->params as $param) unset($captured[$param->var->name]);
        }
        if (isset($captured['args']) || isset($captured['this'])) return null;
        $code=$this->nativeCode($fn,$self);
        if ($code===null) return null;
        $setup='';
        $values=[];
        foreach (array_keys($captured) as $name) {
            $setup.='$'.$name.(isset($shared[$name]) ? ' = &$args['.count($values).']->value; ' : ' = $args['.count($values).']; ');
            $values[]=isset($shared[$name]) ? $this->references[$name].'.clone()' : $this->localValue($name);
        }
        if ($self) {
            $this->context=true;
            $code='bindContext('.$code.')';
        }
        $php = $captured ? '(static function(array $args) { '.$setup.'return '.$code.'; })($args)' : '('.$code.')';
        $result = $this->invoke($php,$values);
        $this->nativePhp = [$php,count($values),(bool)$self];
        return $result;
    }

    // A loop that builds fixtures makes a round trip per step. Run the whole loop in PHP
    // when nativeCode accepts it, and bring back the locals it writes.
    // Only a loop that calls PHP gains anything.
    // memory_get_usage() before and after a step measures what PHP keeps. Between two bridge calls
    // the value lives in Rust instead, so run the measured statements in PHP as one block.
    private function measuredRuns(array $stmts): array
    {
        $finder=new PhpParser\NodeFinder;
        $measures=static fn($node)=>(bool)$finder->findFirst([$node],static fn($n)=>
            $n instanceof E\FuncCall && $n->name instanceof Name && strtolower($n->name->toString())==='memory_get_usage');
        $out=[];
        for ($i=0;$i<count($stmts);$i++) {
            $stmt=$stmts[$i];
            if ($stmt instanceof T\For_ || $stmt instanceof T\Foreach_ || $stmt instanceof T\While_ || $stmt instanceof T\Do_) {
                $stmt=clone $stmt;
                $stmt->stmts=$this->measuredRuns($stmt->stmts);
            }
            if ($stmt instanceof T\Expression && $stmt->expr instanceof E\Assign && $measures($stmt->expr->expr)) {
                for ($j=$i+1;$j<count($stmts) && !$measures($stmts[$j]);$j++);
                if ($j<count($stmts)) {
                    $out[]=new T\Block(array_slice($stmts,$i,$j-$i+1));
                    $i=$j;
                    continue;
                }
            }
            $out[]=$stmt;
        }
        return $out;
    }

    // Each matcher with the number of arguments it takes before the optional message.
    // Attributes of the parser and of the native translation itself. Any other one is a lowering.
    private const NATIVE_ATTRIBUTES = ['startLine'=>1,'endLine'=>1,'startFilePos'=>1,'endFilePos'=>1,'startTokenPos'=>1,
        'endTokenPos'=>1,'comments'=>1,'kind'=>1,'rawValue'=>1,'docLabel'=>1,'docIndentation'=>1,'origNode'=>1,
        'sourceDirectory'=>1,'nativeCheck'=>1,'enumGuard'=>1];

    private const NATIVE_MATCHERS = ['toBe'=>1,'toBeTrue'=>0,'toBeFalse'=>0,'toBeNull'=>0,'toHaveCount'=>1,'toContain'=>1,
        'toBeGreaterThan'=>1,'toBeLessThan'=>1,'toBeGreaterThanOrEqual'=>1,'toBeLessThanOrEqual'=>1,'toBeEmpty'=>0,
        'toHaveKey'=>1,'toBeInstanceOf'=>1,'toStartWith'=>1,'toEndWith'=>1,'toBeString'=>0,'toBeInt'=>0,'toBeArray'=>0,
        'toBeBool'=>0,'toBeFloat'=>0,'toEqual'=>1,'toEqualCanonicalizing'=>1,'toEqualWithDelta'=>2];

    // expect($a)->toBeTrue($why)->and($b)->toBe($c) inside a loop becomes calls to
    // native_check, so the loop can run in PHP. Other expectations keep the loop in Rust.
    private function nativeChecks(PhpParser\Node $loop): array
    {
        $copy=(new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor))->traverse([$loop])[0];
        $visitor=new class(self::NATIVE_MATCHERS) extends PhpParser\NodeVisitorAbstract {
            public bool $checked=false;
            public function __construct(private array $matchers) {}
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof PhpParser\Node\FunctionLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                return null;
            }
            public function leaveNode(PhpParser\Node $node) {
                if (!$node instanceof T\Expression || !($call=$node->expr) instanceof E\MethodCall) return null;
                $chain=[];
                while ($call instanceof E\MethodCall || $call instanceof E\PropertyFetch) {
                    if (!$call->name instanceof Identifier) return null;
                    if ($call instanceof E\PropertyFetch) {
                        if ((string)$call->name!=='not') return null;
                    } else {
                        if ($call->isFirstClassCallable()) return null;
                        foreach ($call->args as $arg) if (!$arg instanceof PhpParser\Node\Arg || $arg->unpack || $arg->name) return null;
                    }
                    array_unshift($chain,$call);
                    $call=$call->var;
                }
                if (!$call instanceof E\FuncCall || !$call->name instanceof Name || strtolower($call->name->toString())!=='expect' ||
                    count($call->args)!==1 || !$call->args[0] instanceof PhpParser\Node\Arg || $call->args[0]->unpack) return null;
                $subject=$call->args[0]->value;
                $stmts=[];
                $negated=false;
                foreach ($chain as $link) {
                    $name=(string)$link->name;
                    if ($link instanceof E\PropertyFetch) {
                        if ($negated) return null;
                        $negated=true;
                        continue;
                    }
                    if ($name==='and') {
                        if ($negated || count($link->args)!==1) return null;
                        $subject=$link->args[0]->value;
                        continue;
                    }
                    $arity=$this->matchers[$name] ?? null;
                    if ($arity===null || count($link->args)<$arity || count($link->args)>$arity+1) return null;
                    $stmts[]=new T\Expression(new E\FuncCall(new Name\FullyQualified('PestRustUnit\\native_check'),[
                        new PhpParser\Node\Arg(new E\Variable('__checks')),new PhpParser\Node\Arg(new S\String_($name)),
                        new PhpParser\Node\Arg(new E\ConstFetch(new Name($negated ? 'true' : 'false'))),
                        new PhpParser\Node\Arg(new S\Int_($link->getStartLine())),new PhpParser\Node\Arg($subject),...$link->args],
                        ['nativeCheck'=>true]));
                    $negated=false;
                }
                if (!$stmts || $negated) return null;
                $this->checked=true;
                return $stmts;
            }
        };
        $copy=(new PhpParser\NodeTraverser($visitor))->traverse([$copy])[0];
        return $visitor->checked ? [$copy,true] : [$loop,false];
    }

    // Whether a loop has another inside and neither checks anything nor uses the test case: Rust says
    // what was expected at each step, and it makes the requests. PHP works on copies of the locals and
    // gives them back at the end, so one shared with a closure or with a catch() keeps the loop in Rust.
    private function onlyNestedWork(T\For_|T\Foreach_|T\While_ $loop): bool
    {
        $finder=new PhpParser\NodeFinder;
        $nested=$finder->findFirst($loop->stmts,static fn($n)=>$n instanceof T\For_ || $n instanceof T\Foreach_ ||
            $n instanceof T\While_ || $n instanceof T\Do_);
        return $nested!==null && !$finder->findFirst([$loop],function ($n): bool {
            // A name with @ is a mark of the translation.
            if ($n instanceof E\Variable) return !is_string($n->name) || $n->name==='this' || $n->name[0]==='@' ||
                isset($this->references[$n->name]);
            if (!$n instanceof E\CallLike || $n instanceof E\New_) return false;
            if (!$n->name instanceof Name && !$n->name instanceof Identifier) return false;
            $name=strtolower($n->name instanceof Name ? $n->name->getLast() : $n->name->toString());
            return in_array($name,['expect','fail','compact','extract','get_defined_vars'],true) || str_starts_with($name,'assert') || str_starts_with($name,'should');
        });
    }

    // Whether a break or continue goes to a loop outside of these nodes.
    private function leaves(array $nodes, int $depth = 0): bool
    {
        foreach ($nodes as $node) {
            if (is_array($node) ? $this->leaves($node,$depth) : false) return true;
            if (!$node instanceof PhpParser\Node || $node instanceof PhpParser\Node\FunctionLike) continue;
            if ($node instanceof T\Break_ || $node instanceof T\Continue_) {
                if (($node->num instanceof S\Int_ ? $node->num->value : 1)>$depth) return true;
                continue;
            }
            $inner=$depth+(int)($node instanceof T\For_ || $node instanceof T\Foreach_ || $node instanceof T\While_ ||
                $node instanceof T\Do_ || $node instanceof T\Switch_);
            foreach ($node->getSubNodeNames() as $name) if ($this->leaves([$node->$name],$inner)) return true;
        }
        return false;
    }

    private function nativeLoop(T\For_|T\Foreach_|T\While_|T\Block $loop): bool
    {
        if ($this->browser) return false;
        $finder=new PhpParser\NodeFinder;
        if ($this->leaves([$loop])) return false;
        [$loop,$checked]=$this->nativeChecks($loop);
        if ($checked && $finder->findFirst([$loop],static fn($n)=>$n instanceof T\TryCatch)) return false;
        // A loop whose calls Rust answers by itself stays in Rust. One that calls PHP crosses the
        // bridge on each step, so it runs whole in PHP. One that returns cannot leave a closure,
        // and a reference that foreach leaves behind cannot leave it either.
        if ((!$loop instanceof T\Block && count($finder->find([$loop],static fn($n)=>$n instanceof E\FuncCall || $n instanceof E\MethodCall ||
                $n instanceof E\StaticCall || $n instanceof E\New_))<3 && !$this->callsPhp([$loop])) ||
            $finder->findFirst([$loop],static fn($n)=>$n instanceof T\Return_ || $n instanceof T\Static_ || ($n instanceof T\Foreach_ && $n->byRef) ||
                ($n instanceof E\Closure && array_filter($n->uses,static fn($use)=>$use->byRef)))) return false;
        $inner=[];
        foreach ($finder->find([$loop],static fn($n)=>$n instanceof E\Closure || $n instanceof E\ArrowFunction) as $fn)
            foreach ($finder->find($fn instanceof E\Closure ? $fn->stmts : [$fn->expr],static fn()=>true) as $n) $inner[spl_object_id($n)]=true;
        $root=static function($target) {
            while ($target instanceof E\ArrayDimFetch) $target=$target->var;
            return $target instanceof E\Variable && is_string($target->name) ? $target->name : null;
        };
        $read=$written=$needed=$guarded=$caughtNames=$reads=$set=[];
        foreach ($finder->find([$loop],static fn()=>true) as $n) {
            if ($n instanceof E\Match_ && $this->ambiguousMatch($n)) return false;
            // isset(), empty() and ?? take a variable without a value. A parameter and the error of a catch have their own.
            $safe=$n instanceof E\Isset_ ? $n->vars : ($n instanceof E\Empty_ ? [$n->expr] : ($n instanceof E\BinaryOp\Coalesce ? [$n->left] : ($n instanceof E\AssignOp\Coalesce ? [$n->var] :
                ($n instanceof PhpParser\Node\Param ? [$n->var] : ($n instanceof T\Catch_ && $n->var ? [$n->var] : [])))));
            if ($n instanceof T\Catch_ && $n->var) $caughtNames[$n->var->name]=true;
            foreach ($finder->findInstanceOf($safe,E\Variable::class) as $variable) $guarded[spl_object_id($variable)]=true;
            // An arrow function reads the locals around it, so its reads count. Its writes stay inside.
            if ($n instanceof E\Variable) {
                if (!is_string($n->name)) return false;
                $read[$n->name]=true;
            }
            if (called($n,['extract','get_defined_vars'])) return false;
            // compact('name') reads the local of that name.
            if (called($n,['compact'])) foreach ($n->args as $argument) {
                if (!($argument->value ?? null) instanceof S\String_ || $argument->name) return false;
                $read[$argument->value->value]=true;
            }
            if (isset($inner[spl_object_id($n)])) continue;
            if ($n instanceof E\Variable && !isset($guarded[spl_object_id($n)])) $needed[$n->name]=true;
            $targets=[];
            if ($n instanceof E\Variable) {
            } elseif ($n instanceof E\Assign || $n instanceof E\AssignOp || $n instanceof E\PreInc || $n instanceof E\PostInc ||
                $n instanceof E\PreDec || $n instanceof E\PostDec) $targets[]=$n->var;
            elseif ($n instanceof E\AssignRef) return false;
            elseif ($n instanceof T\Foreach_) array_push($targets,$n->keyVar,$n->valueVar);
            elseif ($n instanceof T\Unset_) array_push($targets,...$n->vars);
            // A call may take an argument by reference, such as array_push($items,...). Bringing back
            // a local the loop did not change costs nothing.
            elseif ($n instanceof E\CallLike && !$n->isFirstClassCallable())
                foreach ($n->getArgs() as $i=>$argument) {
                    $targets[]=$argument->value;
                    // One that a function of PHP only reads needs its value.
                    if ($n instanceof E\FuncCall && $n->name instanceof Name && $argument->value instanceof E\Variable && function_exists((string)$n->name) &&
                        !((new ReflectionFunction((string)$n->name))->getParameters()[$i] ?? null)?->isPassedByReference()) $reads[$argument->value->name]=true;
                }
            foreach ($targets as $target) {
                if ($target instanceof E\List_ || $target instanceof E\Array_) {
                    foreach ($finder->findInstanceOf([$target],E\Variable::class) as $item) $written[$item->name]=$set[$item->name]=true;
                } elseif (($name=$root($target))!==null) {
                    $written[$name]=true;
                    if (!$n instanceof E\CallLike) $set[$name]=true;
                }
            }
        }
        unset($read['this'],$written['this']);
        if (isset($read['args'])) return false;
        // Rust does not have its value: PHP would run the loop without it.
        if (array_diff_key($needed,$this->variables,array_diff_key($written,$reads)+$set,$caughtNames,['this'=>true])) return false;
        foreach (array_keys($written) as $name) {
            if (str_starts_with($this->variables[$name] ?? '','_promoted_')) return false;
        }
        $inputs=array_values(array_filter(array_keys($read),fn($name)=>isset($this->variables[$name])));
        // A Rust closure called inside the loop could change a shared local while PHP holds a copy.
        if (array_intersect_key($this->references,$read+$written))
            foreach ($inputs as $name) if (str_starts_with($this->variables[$name],'_callback_') ||
                isset($this->fixtureReceivers['call:$'.$name])) return false;
        $outputs=array_keys($written);
        $args=new E\Variable('args');
        $stmts=[];
        foreach ($inputs as $i=>$name)
            $stmts[]=new T\Expression(new E\Assign(new E\Variable($name),new E\ArrayDimFetch($args,new S\Int_($i))));
        if ($checked) array_unshift($stmts,new T\Expression(new E\Assign(new E\Variable('__checks'),new S\Int_(0))));
        // What it wrote before an exception stays written for the catch, which is of Rust.
        $caught=$this->tries>0 && $outputs;
        if ($caught) {
            $stmts[]=new T\TryCatch([$loop],[new T\Catch_([new Name\FullyQualified('Throwable')],new E\Variable('__error'))]);
        } else $stmts[]=$loop;
        $stmts[]=new T\Return_(new E\Array_(array_map(static fn($name)=>new PhpParser\Node\ArrayItem(
            new E\BinaryOp\Coalesce(new E\Variable($name),new E\ConstFetch(new Name('null')))),$caught ? [...$outputs,'__error'] : $outputs)));
        $fn=new E\Closure(['params'=>[new PhpParser\Node\Param($args,null,new Identifier('array'))],'stmts'=>$stmts]);
        $code=$this->nativeCode($fn,$self);
        if ($code===null) return false;
        if ($self) {
            $this->context=true;
            $code='bindContext('.$code.')';
        }
        $result=$this->invoke('('.$code.')($args)',array_map($this->localValue(...),$inputs));
        foreach ($outputs as $i=>$name) {
            if ($name==='__checks') {
                $this->lines[]="if let Int(n) = $result.get(&Int($i))? { _checks.set(_checks.get() + n as usize); }";
                ++$this->checks;
                continue;
            }
            $local='_native_'.count($this->lines);
            $this->lines[]="let $local = $result.get(&Int($i))?;";
            $this->assignLocal($name,$local);
            unset($this->callbackOutputs['$'.$name],$this->fixtureReceivers['$'.$name],$this->fixtureReceivers['call:$'.$name]);
        }
        if ($caught) {
            $local='_native_'.count($this->lines);
            $this->lines[]="let $local = $result.get(&Int(".count($outputs).'))?;';
            $this->invoke('(static function($error) { if ($error) throw $error; })($args[0])',[$local.'.clone()']);
        }
        return true;
    }

    // The functions that Rust answers for plain operands (see invoke()), and expect() with its matchers.
    private const RUST_FUNCTIONS = ['strrchr','is_array','in_array','ltrim','rtrim','trim','implode','str_replace',
        'array_key_exists','array_unique','array_pop','array_shift','array_push','strlen','str_starts_with',
        'str_ends_with','is_string','strpos','substr','explode','array_values','count','expect'];

    // Whether these nodes call PHP: a function that Rust does not answer, a method or property
    // other than an expectation's, a static method or property, or a new object.
    private function callsPhp(array $nodes): bool
    {
        return (new PhpParser\NodeFinder)->findFirst($nodes,static function ($n): bool {
            if ($n instanceof E\FuncCall) {
                // An expectation that nativeChecks() rewrote is still a check that Rust makes.
                return !$n->getAttribute('nativeCheck') &&
                    (!$n->name instanceof Name || !in_array(strtolower($n->name->toString()),self::RUST_FUNCTIONS,true));
            }
            if ($n instanceof E\MethodCall || $n instanceof E\NullsafeMethodCall || $n instanceof E\PropertyFetch || $n instanceof E\NullsafePropertyFetch) {
                $root=$n;
                while ($root instanceof E\MethodCall || $root instanceof E\NullsafeMethodCall || $root instanceof E\PropertyFetch ||
                    $root instanceof E\NullsafePropertyFetch) $root=$root->var;
                // $this->value of an expectation extension is Rust's own. Methods of $this never run natively.
                if ($root instanceof E\Variable && $root->name==='this') return $n instanceof E\MethodCall || $n instanceof E\NullsafeMethodCall;
                return !($root instanceof E\FuncCall && $root->name instanceof Name && strtolower($root->name->toString())==='expect');
            }
            return $n instanceof E\StaticCall || $n instanceof E\StaticPropertyFetch || $n instanceof E\New_;
        })!==null;
    }

    // The name of the PHP copy of a pure helper, or null when Rust has to run it.
    private function nativeHelper(string $name): ?string
    {
        if ($this->browser && !$this->isKept) return null;
        [$fn,$imports,$strict]=$this->helpers[$name]+[null,null,null];
        // A trait method that never reads $this, self or static is a plain function.
        if ($fn instanceof T\ClassMethod && $fn->stmts!==null && !(new PhpParser\NodeFinder)->findFirst($fn->stmts,static fn($n)=>
                ($n instanceof E\Variable && $n->name==='this') || ($n instanceof Name && $n->isSpecialClassName()) ||
                $n instanceof S\MagicConst)) {
            $function=new T\Function_($fn->name,['byRef'=>$fn->byRef,'params'=>$fn->params,'returnType'=>$fn->returnType,
                'stmts'=>$fn->stmts,'attrGroups'=>$fn->attrGroups],$fn->getAttributes());
            $original=$fn;
            $fn=$function;
        }
        if (!$fn instanceof T\Function_ || $fn->byRef || $fn->attrGroups) return null;
        // The cache keeps the source node alive, so its object id cannot name another helper.
        $original??=$fn;
        $key=spl_object_id($original).'|'.(int)$strict.($this->isKept ? '|kept' : '');
        if (array_key_exists($key,$this->nativeHelpers)) return $this->nativeHelpers[$key][1];
        if ($this->nativeDepth>12) return null;
        $target='native_'.preg_replace('/\W/','_',$name).'_'.$fn->getStartFilePos();
        // Reserve the name first: a helper may call itself.
        $this->nativeHelpers[$key]=[$original,$target];
        $saved=[$this->imports,$this->namespaced,$this->constants,$this->strict];
        ++$this->nativeDepth;
        try {
            if ($imports!==null) {
                $this->imports=$imports;
                $this->namespaced=false;
                $this->constants=$this->fixtureConstants;
            }
            $this->strict=$strict;
            $self=false;
            $copy=clone $fn;
            $copy->name=new Identifier($target);
            $code=$this->nativeCode($copy,$self);
        } finally {
            --$this->nativeDepth;
            [$this->imports,$this->namespaced,$this->constants,$this->strict]=$saved;
        }
        if ($code===null || $self) {
            $this->nativeHelpers[$key]=[$original,null];
            return null;
        }
        $existing=$this->nativeFunctions[(int)$strict][$target] ?? null;
        if ($existing!==null && $existing!==$code) {
            $target.='_'.substr(hash('sha256',$code),0,12);
            $code=preg_replace('/^function \w+/','function '.$target,$code);
            $this->nativeHelpers[$key]=[$original,$target];
        }
        $this->nativeFunctions[(int)$strict][$target]=$code;
        // Keep the lifecycle rule of invoke() for what the copy does inside.
        $this->nativeFresh[$target]=$this->needsFreshApplication($code);
        return $target;
    }

    // A constant that PHP computes the same way wherever it is written: literals, class names and their joins.
    private function constantValue($x): bool
    {
        if ($x instanceof E\BinaryOp\Concat) return $this->constantValue($x->left) && $this->constantValue($x->right);
        if (!$x instanceof E\Array_) return $this->literalValue($x,true);
        foreach ($x->items as $item) {
            if (!$item || $item->byRef || $item->unpack || ($item->key && !$this->constantValue($item->key)) ||
                !$this->constantValue($item->value)) return false;
        }
        return true;
    }

    // $case->$method() and $enum::$method() without arguments: the translation calls them through
    // enumCaseMethod() and invokeEnumMethod(), which check that they are methods of an enum.
    private static function enumMethod(PhpParser\Node $n): bool
    {
        if ($n instanceof E\MethodCall) return $n->var instanceof E\Variable && $n->var->name!=='this' &&
            $n->name instanceof E\Variable && !$n->args;
        return $n instanceof E\StaticCall && $n->class instanceof E\Variable && $n->name instanceof E\Variable && !$n->args;
    }

    private function nativeCode(E\Closure|E\ArrowFunction|T\Function_ $fn, ?bool &$self): ?string
    {
        $self=false;
        $finder=new PhpParser\NodeFinder;
        $names=[];
        foreach ($finder->find([$fn],static fn()=>true) as $n) {
            // A helper named in a string is a callable that the native copy would not find.
            if ($n instanceof S\String_ && isset($this->helpers[ltrim($n->value,'\\')])) return null;
            // Other passes mark nodes with lowerings that only Rust applies, such as a projected
            // capture that moved a statement of the body into the loop. Keep any such node in Rust.
            if (array_diff_key($n->getAttributes(),self::NATIVE_ATTRIBUTES,$this->isKept ? ['projectScope'=>1,'resolvedName'=>1,'namespacedName'=>1] : [])) return null;
            if ($n instanceof E\Variable) {
                if (!is_string($n->name) || in_array($n->name,['GLOBALS','_SERVER','_ENV','_GET','_POST','_SESSION'],true)) return null;
                if ($n->name==='this') $self=true;
                if ($n->getAttribute('rustReceiver') || $n->getAttribute('fakeReceiver')) return null;
            } elseif ($n instanceof E\FuncCall) {
                if ($n->getAttribute('pageClosure') || $n->getAttribute('recursiveBody')) return null;
                if ($n->getAttribute('nativeCheck')) continue;
                if (!$n->name instanceof Name) continue;
                $called=(string)$n->name;
                if ($n->name->isUnqualified() && isset($this->helpers[$called])) {
                    if (($names[$called]=$this->nativeHelper($called))===null) return null;
                } elseif ($called==='sys_get_temp_dir') {
                    $names[$called]='TemporaryFiles::directory';
                } elseif (in_array($called,self::NATIVE_WRITERS,true)) {
                    if ($n->isFirstClassCallable()) return null;
                    $names[$called]='TemporaryFiles::nativeWrite';
                } elseif ($called==='tempnam') {
                    if (!called($n->args[0]->value ?? null,['sys_get_temp_dir'])) return null;
                } elseif ($this->isKept ? in_array(strtolower($called),self::NOT_KEPT,true) : !preg_match(self::NATIVE_FUNCTIONS,strtolower($called))) return null;
            } elseif ($n instanceof E\MethodCall || $n instanceof E\NullsafeMethodCall) {
                // $case->$method() runs through the guard of the regular translation.
                if (self::enumMethod($n)) continue;
                if (!$n->name instanceof Identifier) return null;
                if ($this->isKept) {
                    if (preg_match('/^(?:assert|expect|visit$|markTest|fail$)/i',(string)$n->name)) return null;
                    // The case can only call what its own class can.
                    if ($n instanceof E\MethodCall && self::isTestCase($n->var) && $n->getAttribute('projectScope')!==null &&
                        !$this->contextMethod((string)$n->name)) return null;
                    continue;
                }
                if ($n->var instanceof E\Variable && $n->var->name==='this') return null;
                if (preg_match('/^(?:assert|expect|should|mock|spy|partialMock|artisan|fake$|persistentFake|dispatch|call$|bindTo|newInstanceWithoutConstructor)/i',(string)$n->name)) return null;
            } elseif ($n instanceof E\StaticCall || $n instanceof E\New_ || $n instanceof E\ClassConstFetch ||
                $n instanceof E\StaticPropertyFetch || $n instanceof E\Instanceof_) {
                if (!$n->class instanceof Name) {
                    if ($n instanceof E\ClassConstFetch || $n instanceof E\Instanceof_) continue;
                    // $enum::from($value) keeps the guard of the regular translation.
                    if ($n instanceof E\StaticCall && $n->class instanceof E\Variable && $n->name instanceof Identifier &&
                        in_array((string)$n->name,['from','tryFrom','cases','values','default'],true)) continue;
                    if (self::enumMethod($n)) continue;
                    // PHP calls it, as it would without Rust: $model::query().
                    if ($this->isKept && $n instanceof E\StaticCall && $n->class instanceof E\Variable && $n->name instanceof Identifier &&
                        !preg_match('/^(?:assert|expect|fail$)/i',(string)$n->name)) continue;
                    return null;
                }
                if ($n->class->isSpecialClassName()) return null;
                if ($n instanceof E\ClassConstFetch || $n instanceof E\Instanceof_) continue;
                try { $class=$this->name($n->class); } catch (DomainException) { return null; }
                // File reads, never its writes, which only the guarded functions may do.
                if ($class==='\Illuminate\Support\Facades\File' && $n instanceof E\StaticCall && $n->name instanceof Identifier &&
                    in_array((string)$n->name,self::FILE_READERS,true)) continue;
                if ($this->isKept) {
                    if ($n instanceof E\StaticCall && (!$n->name instanceof Identifier || preg_match('/^(?:assert|expect|fail$)/i',(string)$n->name))) return null;
                    continue;
                }
                if (!preg_match(self::NATIVE_CLASSES,$class)) return null;
                // Http::fake() only registers responses. Its recorder answers for PHP and for Rust.
                if ($class==='\Illuminate\Support\Facades\Http' && $n instanceof E\StaticCall && $n->name instanceof Identifier && (string)$n->name==='fake') continue;
                if ($n instanceof E\StaticCall && (!$n->name instanceof Identifier ||
                    preg_match('/^(?:assert|expect|should|mock|spy|partialMock|fake$|swap|dispatch|setTestNow|bind$)/i',(string)$n->name))) return null;
            } elseif ($n instanceof E\ConstFetch) {
                $constant=(string)$n->name;
                if (isset($this->constants[$constant])) {
                    if (!$this->constantValue($this->constants[$constant])) return null;
                } elseif (!in_array(strtolower($constant),['true','false','null'],true) && !defined($constant)) return null;
            } elseif (($n instanceof E\Yield_ || $n instanceof E\YieldFrom) && !$fn instanceof T\Function_ || $n instanceof E\Exit_ || $n instanceof E\Eval_ ||
                $n instanceof E\Include_ || $n instanceof E\ShellExec || $n instanceof E\Print_ || $n instanceof T\Echo_ ||
                $n instanceof T\Global_ || $n instanceof T\ClassLike || $n instanceof S\MagicConst ||
                $n instanceof E\AssignRef || $n instanceof T\InlineHTML || $n instanceof T\Function_ && $n!==$fn ||
                $n instanceof PhpParser\Node\AttributeGroup) return null;
        }
        $resolve=fn(Name $class): string=>$this->name($class,true);
        $visitor=new class($resolve,$names,$this->constants,$this->applicationRoot,self::enumMethod(...),$this->isKept) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private Closure $resolve,private array $names,private array $constants,private ?string $root,private Closure $enumMethod,private bool $isKept) {}
            public function enterNode(PhpParser\Node $node) {
                if (($this->enumMethod)($node)) {
                    $guard = $node instanceof E\StaticCall ? [$node->class,'invokeEnumMethod'] : [$node->var,'enumCaseMethod'];
                    return new E\FuncCall(new Name\FullyQualified('PestRustUnit\\'.$guard[1]),
                        [new PhpParser\Node\Arg($guard[0]),new PhpParser\Node\Arg($node->name)]);
                }
                // __DIR__ was resolved when the source was read. Keep the output portable.
                if ($node instanceof S\String_ && $this->root!==null && str_starts_with($node->value.'/',$this->root.'/'))
                    return new E\BinaryOp\Concat(new E\FuncCall(new Name\FullyQualified('getcwd')),
                        new S\String_(substr($node->value,strlen($this->root))));
                if ($node instanceof E\FuncCall && $node->name instanceof Name) {
                    $target=$this->names[(string)$node->name] ?? null;
                    if ($target==='TemporaryFiles::nativeWrite')
                        array_unshift($node->args,new PhpParser\Node\Arg(new S\String_((string)$node->name)));
                    $node->name=$target && $node->name->isUnqualified() ? new Name\FullyQualified('PestRustUnit\\'.$target) : new Name\FullyQualified((string)$node->name);
                    return null;
                }
                if (!$this->isKept && $node instanceof E\StaticCall && $node->class instanceof E\Variable && !$node->getAttribute('enumGuard')) {
                    $node->setAttribute('enumGuard',true);
                    $class=$node->class;
                    return new E\Ternary(new E\BinaryOp\BooleanAnd(
                        new E\FuncCall(new Name\FullyQualified('is_string'),[new PhpParser\Node\Arg($class)]),
                        new E\FuncCall(new Name\FullyQualified('enum_exists'),[new PhpParser\Node\Arg($class)])),
                        $node,new E\Throw_(new E\New_(new Name\FullyQualified('PestRustUnit\\Stopped'),[new PhpParser\Node\Arg(new S\String_('Expected enum class'))])));
                }
                if ($node instanceof E\ConstFetch) {
                    if (isset($this->constants[(string)$node->name])) {
                        // The traversal goes on inside the value. The original one belongs to every reader.
                        $value=$this->constants[(string)$node->name];
                        return (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor))->traverse([$value])[0];
                    }
                    $node->name=new Name\FullyQualified((string)$node->name);
                    return null;
                }
                if ($node instanceof Name && !$node instanceof Name\FullyQualified && !$node->isSpecialClassName())
                    return new Name\FullyQualified(ltrim(($this->resolve)($node),'\\'));
                return null;
            }
        };
        try {
            $copy=(new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor))->traverse([$fn]);
            $copy=(new PhpParser\NodeTraverser($visitor))->traverse($copy)[0];
        } catch (DomainException) { return null; }
        foreach ($finder->find([$copy],static fn()=>true) as $n) $n->setAttribute('comments',[]);
        $printer=new UnitPrinter;
        return $copy instanceof T\Function_ ? $printer->prettyPrint([$copy]) : $printer->prettyPrintExpr($copy);
    }
}
