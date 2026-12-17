<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// Application fixtures often loop in pure PHP: a map() callback, a row builder or
// a helper called thousands of times. Crossing the bridge for every step costs far
// more than the step. Keep such a body in PHP when it makes no check, touches no
// testing API and only captures values. Test bodies and their checks stay in Rust.
trait UnitNative
{
    private const NATIVE_FUNCTIONS = '/^(?:array_\w+|str_\w+|mb_(?:str\w*|substr\w*|convert_case|chr|ord)|is_\w+|ctype_\w+|json_(?:encode|decode|last_error|last_error_msg|validate)|preg_\w+|'.
        'str(?:len|pos|rpos|ipos|str|rev|tolower|toupper|tr|cmp|casecmp|natcmp|ncmp|rchr|totime|val)|substr\w*|[a-z]?sort|u[ak]?sort|[ak]r?sort|rsort|natsort|natcasesort|[lr]?trim|chop|'.
        'implode|explode|join|sprintf|vsprintf|number_format|ucfirst|lcfirst|ucwords|nl2br|wordwrap|chunk_split|chr|ord|addslashes|htmlspecialchars|html_entity_decode|htmlentities|strip_tags|'.
        'count|sizeof|in_array|range|compact|current|key|next|prev|reset|end|iterator_\w+|shuffle|min|max|abs|round|floor|ceil|intdiv|fmod|pow|sqrt|log|exp|pi|'.
        'mt_srand|mt_rand|mt_getrandmax|srand|rand|random_int|random_bytes|uniqid|intval|floatval|boolval|settype|gettype|get_debug_type|get_class|get_parent_class|'.
        'method_exists|property_exists|class_exists|interface_exists|enum_exists|is_a|is_subclass_of|spl_object_id|spl_object_hash|call_user_func|call_user_func_array|'.
        'base64_encode|base64_decode|bin2hex|hex2bin|md5|sha1|hash|hash_hmac|crc32|serialize|unserialize|http_build_query|parse_str|parse_url|rawurlencode|rawurldecode|urlencode|urldecode|'.
        'pack|unpack|gz(?:compress|uncompress|encode|decode|deflate|inflate)|date|mktime|gmdate|checkdate|basename|dirname|pathinfo|version_compare|similar_text|levenshtein|'.
        'app|resolve|config|route|url|request|tenancy|collect|now|today|data_get|data_set|data_fill|data_forget|head|last|tenant|fake|optional|value|tap|with|transform|blank|filled|e|__|trans|trans_choice|'.
        'class_basename|class_uses_recursive|image\w+|getimagesize\w*|mime_content_type|simplexml_load_string|libxml_\w+|iconv|utf8_\w+|filesize|filemtime|file|file_exists|file_get_contents|glob|realpath|'.
        'hash_file|md5_file|sha1_file|fclose|fread|fgets|fgetcsv|fputcsv|feof|rewind|ftell|fseek|stream_get_contents|microtime|hrtime|time|usleep|memory_get_usage|'.
        'base_path|app_path|database_path|resource_path|lang_path|config_path|throw_if|throw_unless|once|literal|fluent)$/D';
    private const NATIVE_CLASSES = '/^\\\\(?:App\\\\|Database\\\\|Carbon\\\\|Ramsey\\\\Uuid\\\\|PhpOffice\\\\|Spatie\\\\Permission\\\\|Laravel\\\\Pennant\\\\Feature$|Symfony\\\\Component\\\\ExpressionLanguage\\\\|LaravelJsonApi\\\\|GuzzleHttp\\\\|Psr\\\\|Symfony\\\\Component\\\\HttpFoundation\\\\|'.
        'Illuminate\\\\(?:Database|Contracts|Validation)\\\\|Illuminate\\\\Http\\\\(?:UploadedFile|Request|Client\\\\(?:Request|Response|\\w+Exception))$|'.
        'Illuminate\\\\Support\\\\(?:Str|Arr|Collection|LazyCollection|Carbon|Number|Fluent|Stringable|HtmlString|MessageBag)$|'.
        'Illuminate\\\\Support\\\\Facades\\\\(?:DB|Storage|Validator|Hash|Crypt|Lang|Date|Schema)$|'.
        '(?:DateTime\w*|DateInterval|DatePeriod|Array(?:Object|Iterator)|stdClass|Closure|Generator|WeakMap|SplObjectStorage|Stringable|JsonSerializable|Traversable|Iterator\w*|Countable|'.
        'Reflection\w+|\w*Exception|\w*Error|Throwable|UnitEnum|BackedEnum|DOM\w+|SimpleXMLElement|Imagick\w*|ZipArchive|finfo|NumberFormatter|IntlDateFormatter|Normalizer)$)/D';
    // Writers only run through a guard that keeps them in the temporary or storage roots.
    private const NATIVE_WRITERS = ['file_put_contents','unlink','mkdir','rmdir','touch','rename','copy','fopen'];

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
            for ($at=count($this->lines)-1;$at>=0 && $this->lines[$at]==='';--$at);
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
            preg_match('/\b(?:app|resolve|request|session|cache|auth|event|config|route|redirect|view)\(/i',$code)) return true;
        preg_match_all('/PestRustUnit\\\\(native_\w+)/',$code,$match);
        foreach ($match[1] as $name) if ($this->nativeFresh[$name] ?? true) return true;
        return false;
    }

    private function nativeClosure(E\Closure|E\ArrowFunction $fn): ?string
    {
        if ($this->browser || $fn->byRef || $fn->attrGroups) return null;
        $captured=[];
        if ($fn instanceof E\Closure) {
            foreach ($fn->uses as $use) {
                if ($use->byRef || !isset($this->variables[$use->var->name])) return null;
                $captured[$use->var->name]=true;
            }
        } else {
            foreach ((new PhpParser\NodeFinder)->findInstanceOf([$fn->expr],E\Variable::class) as $variable) {
                if (!is_string($variable->name)) return null;
                if ($variable->name!=='this' && isset($this->variables[$variable->name])) $captured[$variable->name]=true;
            }
            foreach ($fn->params as $param) unset($captured[$param->var->name]);
        }
        if (isset($captured['args']) || isset($captured['this'])) return null;
        $code=$this->nativeCode($fn,$self);
        if ($code===null) return null;
        $setup='';
        $values=[];
        foreach (array_keys($captured) as $name) {
            $setup.='$'.$name.' = $args['.count($values).']; ';
            $values[]=$this->localValue($name);
        }
        if ($self) {
            $this->context=true;
            $code='\\Closure::bind('.$code.', context(), context()::class)';
        }
        return $this->invoke($captured ? '(static function(array $args) { '.$setup.'return '.$code.'; })($args)' : '('.$code.')',$values);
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

    private function nativeLoop(T\For_|T\Foreach_|T\While_|T\Block $loop): bool
    {
        if ($this->browser) return false;
        $finder=new PhpParser\NodeFinder;
        // One that returns cannot leave a closure.
        // A loop with one or two calls already has its own single-call forms.
        if ((!$loop instanceof T\Block && count($finder->find([$loop],static fn($n)=>$n instanceof E\FuncCall || $n instanceof E\MethodCall ||
                $n instanceof E\StaticCall || $n instanceof E\New_))<3) ||
            $finder->findFirst([$loop],static fn($n)=>$n instanceof T\Return_ || $n instanceof T\Static_ ||
                ($n instanceof E\Closure && array_filter($n->uses,static fn($use)=>$use->byRef)))) return false;
        $inner=[];
        foreach ($finder->find([$loop],static fn($n)=>$n instanceof E\Closure || $n instanceof E\ArrowFunction) as $fn)
            foreach ($finder->find($fn instanceof E\Closure ? $fn->stmts : [$fn->expr],static fn()=>true) as $n) $inner[spl_object_id($n)]=true;
        $root=static function($target) {
            while ($target instanceof E\ArrayDimFetch) $target=$target->var;
            return $target instanceof E\Variable && is_string($target->name) ? $target->name : null;
        };
        $read=$written=[];
        foreach ($finder->find([$loop],static fn()=>true) as $n) {
            // An arrow function reads the locals around it, so its reads count. Its writes stay inside.
            if ($n instanceof E\Variable) {
                if (!is_string($n->name)) return false;
                $read[$n->name]=true;
            }
            if (isset($inner[spl_object_id($n)])) continue;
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
                foreach ($n->getArgs() as $argument) $targets[]=$argument->value;
            foreach ($targets as $target) {
                if ($target instanceof E\List_ || $target instanceof E\Array_) {
                    foreach ($finder->findInstanceOf([$target],E\Variable::class) as $item) $written[$item->name]=true;
                } elseif (($name=$root($target))!==null) $written[$name]=true;
            }
        }
        unset($read['this'],$written['this']);
        if (isset($read['args'])) return false;
        foreach (array_keys($written) as $name) {
            if (isset($this->references[$name]) || str_starts_with($this->variables[$name] ?? '','_promoted_')) return false;
        }
        $inputs=array_values(array_filter(array_keys($read),fn($name)=>isset($this->variables[$name])));
        $outputs=array_keys($written);
        $args=new E\Variable('args');
        $stmts=[];
        foreach ($inputs as $i=>$name)
            $stmts[]=new T\Expression(new E\Assign(new E\Variable($name),new E\ArrayDimFetch($args,new S\Int_($i))));
        $stmts[]=$loop;
        $stmts[]=new T\Return_(new E\Array_(array_map(static fn($name)=>new PhpParser\Node\ArrayItem(
            new E\BinaryOp\Coalesce(new E\Variable($name),new E\ConstFetch(new Name('null')))),$outputs)));
        $fn=new E\Closure(['params'=>[new PhpParser\Node\Param($args,null,new Identifier('array'))],'stmts'=>$stmts]);
        $code=$this->nativeCode($fn,$self);
        if ($code===null) return false;
        if ($self) {
            $this->context=true;
            $code='\\Closure::bind('.$code.', context(), context()::class)';
        }
        $result=$this->invoke('('.$code.')($args)',array_map($this->localValue(...),$inputs));
        foreach ($outputs as $i=>$name) {
            $local='_native_'.count($this->lines);
            $this->lines[]="let $local = $result.get(&Int($i))?;";
            $this->variables[$name]=$local;
            unset($this->callbackOutputs['$'.$name],$this->fixtureReceivers['$'.$name],$this->fixtureReceivers['call:$'.$name]);
        }
        return true;
    }

    // The name of the PHP copy of a pure helper, or null when Rust has to run it.
    private function nativeHelper(string $name): ?string
    {
        if ($this->browser) return null;
        [$fn,$imports,$strict]=$this->helpers[$name]+[null,null,null];
        if (!$fn instanceof T\Function_ || $fn->byRef || $fn->attrGroups) return null;
        $key=spl_object_id($fn).'|'.(int)$strict;
        if (array_key_exists($key,$this->nativeHelpers)) return $this->nativeHelpers[$key][1];
        if ($this->nativeDepth>12) return null;
        $target='native_'.preg_replace('/\W/','_',$name).'_'.$fn->getStartFilePos();
        // Reserve the name first: a helper may call itself.
        $this->nativeHelpers[$key]=[$fn,$target];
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
            $this->nativeHelpers[$key]=[$fn,null];
            return null;
        }
        $existing=$this->nativeFunctions[(int)$strict][$target] ?? null;
        if ($existing!==null && $existing!==$code) {
            $target.='_'.substr(hash('sha256',$code),0,12);
            $code=preg_replace('/^function \w+/','function '.$target,$code);
            $this->nativeHelpers[$key]=[$fn,$target];
        }
        $this->nativeFunctions[(int)$strict][$target]=$code;
        // Keep the lifecycle rule of invoke() for what the copy does inside.
        $this->nativeFresh[$target]=$this->needsFreshApplication($code);
        return $target;
    }

    private function nativeCode(E\Closure|E\ArrowFunction|T\Function_ $fn, ?bool &$self): ?string
    {
        $self=false;
        $finder=new PhpParser\NodeFinder;
        $names=[];
        foreach ($finder->find([$fn],static fn()=>true) as $n) {
            if ($n instanceof E\Variable) {
                if (!is_string($n->name) || in_array($n->name,['GLOBALS','_SERVER','_ENV','_GET','_POST','_SESSION'],true)) return null;
                if ($n->name==='this') $self=true;
                if ($n->getAttribute('rustReceiver') || $n->getAttribute('fakeReceiver')) return null;
            } elseif ($n instanceof E\FuncCall) {
                if ($n->getAttribute('pageClosure') || $n->getAttribute('recursiveBody')) return null;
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
                } elseif (!preg_match(self::NATIVE_FUNCTIONS,strtolower($called))) return null;
            } elseif ($n instanceof E\MethodCall || $n instanceof E\NullsafeMethodCall) {
                if (!$n->name instanceof Identifier) return null;
                if ($n->var instanceof E\Variable && $n->var->name==='this') return null;
                if (preg_match('/^(?:assert|expect|should|mock|spy|partialMock|artisan|fake$|persistentFake|dispatch|call$|bindTo|newInstanceWithoutConstructor)/i',(string)$n->name)) return null;
            } elseif ($n instanceof E\StaticCall || $n instanceof E\New_ || $n instanceof E\ClassConstFetch ||
                $n instanceof E\StaticPropertyFetch || $n instanceof E\Instanceof_) {
                if (!$n->class instanceof Name) {
                    if ($n instanceof E\ClassConstFetch || $n instanceof E\Instanceof_) continue;
                    return null;
                }
                if ($n->class->isSpecialClassName()) return null;
                if ($n instanceof E\ClassConstFetch || $n instanceof E\Instanceof_) continue;
                try { $class=$this->name($n->class); } catch (DomainException) { return null; }
                if (!preg_match(self::NATIVE_CLASSES,$class)) return null;
                if ($n instanceof E\StaticCall && (!$n->name instanceof Identifier ||
                    preg_match('/^(?:assert|expect|should|mock|spy|partialMock|fake$|swap|dispatch|setTestNow|bind$)/i',(string)$n->name))) return null;
            } elseif ($n instanceof E\ConstFetch) {
                $constant=(string)$n->name;
                if (isset($this->constants[$constant])) {
                    if (!$this->literalValue($this->constants[$constant])) return null;
                } elseif (!in_array(strtolower($constant),['true','false','null'],true) && !defined($constant)) return null;
            } elseif ($n instanceof E\Yield_ || $n instanceof E\YieldFrom || $n instanceof E\Exit_ || $n instanceof E\Eval_ ||
                $n instanceof E\Include_ || $n instanceof E\ShellExec || $n instanceof E\Print_ || $n instanceof T\Echo_ ||
                $n instanceof T\Global_ || $n instanceof T\ClassLike || $n instanceof S\MagicConst ||
                $n instanceof E\AssignRef || $n instanceof T\InlineHTML || $n instanceof T\Function_ && $n!==$fn ||
                $n instanceof PhpParser\Node\AttributeGroup) return null;
        }
        $resolve=fn(Name $class): string=>$this->name($class,true);
        $visitor=new class($resolve,$names,$this->constants,$this->applicationRoot) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private Closure $resolve,private array $names,private array $constants,private ?string $root) {}
            public function enterNode(PhpParser\Node $node) {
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
                if ($node instanceof E\ConstFetch) {
                    if (isset($this->constants[(string)$node->name])) return $this->constants[(string)$node->name];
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
        $printer=new PhpParser\PrettyPrinter\Standard;
        return $copy instanceof T\Function_ ? $printer->prettyPrint([$copy]) : $printer->prettyPrintExpr($copy);
    }
}
