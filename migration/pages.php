<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// Page objects are explicit compiler inputs. Never require their PHP source.
function browserPageSources(): array
{
    $files = getenv('LARAVEL_TEST_PAGES');
    if ($files===false || $files==='') return [];
    $sources = [];
    $paths=[];
    foreach (explode(PATH_SEPARATOR,$files) as $path) {
        if (!is_dir($path)) { $paths[]=$path; continue; }
        $before=count($paths);
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($path,FilesystemIterator::SKIP_DOTS)) as $entry) {
            if ($entry->isLink() || !$entry->isFile() || $entry->getExtension()!=='php') continue;
            $source=file_get_contents($entry->getPathname());
            if ($source===false) throw new RuntimeException('Unreadable page source');
            if (str_ends_with($entry->getFilename(),'Page.php') || str_ends_with($entry->getFilename(),'BlobFiles.php') ||
                (str_contains($source,'trait ') && in_array(T_TRAIT,array_column(array_filter(token_get_all($source),'is_array'),0),true))) {
                $paths[]=$entry->getPathname();
            }
        }
        if (count($paths)===$before) throw new RuntimeException('No *Page.php sources');
    }
    foreach ($paths as $path) {
        if (!is_file($path) || !is_readable($path)) throw new RuntimeException('Missing page object source');
        $source = file_get_contents($path);
        if ($source===false) throw new RuntimeException('Cannot read page object source');
        $sources[hash('sha256',$source)] = $source;
    }
    ksort($sources);
    return $sources;
}

function browserHelperPaths(): array
{
    $files=getenv('LARAVEL_TEST_BROWSER_HELPERS');
    if ($files===false || $files==='') return [];
    $paths=[];
    foreach (explode(PATH_SEPARATOR,$files) as $path) {
        $file=realpath($path);
        if (!$file || !is_file($file) || !is_readable($file)) throw new RuntimeException('Missing browser helper source');
        $paths[]=$file;
    }
    // Pest.php loads the others: require_once __DIR__.'/Helpers/orders.php'; out of any function.
    for ($i=0; $i<count($paths); ++$i) {
        if (!preg_match_all('~^require(?:_once)?\s*\(?\s*__DIR__\s*\.\s*([\'"])(/[^\'"$]+\.php)\1~m',(string)file_get_contents($paths[$i]),$loads)) continue;
        foreach ($loads[2] as $load)
            if (($file=realpath(dirname($paths[$i]).$load)) && !str_contains($file,'/vendor/') && !in_array($file,$paths,true)) $paths[]=$file;
    }
    return $paths;
}

function browserSourceHashes(array $sources, ?array $helperHashes=null): array
{
    $hashes = array_keys($sources);
    if ($adapter = browserRoleSource()) {
        $hashes[] = hash_file('sha256',$adapter);
        if ($mode=getenv('LARAVEL_TEST_ROLE_MODELS')) {
            if (!in_array($mode,['1','before'],true)) throw new RuntimeException('Invalid role model configuration');
            $hashes[]=hash('sha256','browserRoleModel:'.$mode);
        }
    }
    $helperHashes ??= array_map(static fn($path)=>hash_file('sha256',$path),browserHelperPaths());
    foreach ($helperHashes as $hash) $hashes[]=hash('sha256','browserHelper:'.$hash);
    return $hashes;
}

function browserPageInputs(): array
{
    $sources = browserPageSources();
    $compiler=new PestCompiler(['--pest-visits',...browserHelperPaths()]);
    return [$sources ? new BrowserPages($sources) : null,browserSourceHashes($sources,$compiler->helperHashes()),$compiler];
}

require_once __DIR__.'/page-reads.php';
require_once __DIR__.'/page-blobs.php';
require_once __DIR__.'/browser-poll.php';
require_once __DIR__.'/page-scripts.php';
require_once __DIR__.'/page-select.php';
require_once __DIR__.'/page-amount.php';

final class BrowserPages
{
    use BrowserPageReads, BrowserBlobReads, BrowserPolling, BrowserScriptProbes, BrowserSelects, BrowserAmounts;
    private array $classes = [];
    private array $traits = [];
    private array $dispatch = [];

    public function __construct(array $sources)
    {
        global $parser;
        foreach ($sources as $source) {
            $nodes = $this->resolve($parser->parse($source) ?? []);
            foreach ($nodes as $node) {
                if ($node instanceof T\Declare_ && !$node->stmts) continue;
                foreach ($node instanceof T\Namespace_ ? $node->stmts : [$node] as $class) {
                    if ($class instanceof T\Use_ || $class instanceof T\GroupUse || $class instanceof T\Nop) continue;
                    must(($class instanceof T\Class_ || $class instanceof T\Trait_) && $class->name,$class,'expected page class');
                    $name = (string)$class->namespacedName;
                    must(!isset($this->classes[$name]) && !isset($this->traits[$name]),$class,'duplicate page class');
                    if ($class instanceof T\Trait_) $this->traits[$name]=$class;
                    else $this->classes[$name] = $class;
                }
            }
        }
    }

    // Flatten only unambiguous method/constant traits. PHP class methods
    // override traits. Aliases, adaptations and conflicts require review.
    private function compose(T\Class_|T\Trait_ $type, array $seen=[]): array
    {
        $name=(string)$type->namespacedName;
        must(!isset($seen[$name]),$type,'recursive page trait');
        $seen[$name]=true;
        $body=[];
        $methods=[];
        $constants=[];
        foreach ($type->stmts as $stmt) {
            if ($stmt instanceof T\TraitUse) continue;
            $body[]=$stmt;
            if ($stmt instanceof T\ClassMethod) $methods[strtolower((string)$stmt->name)]=true;
            if ($stmt instanceof T\ClassConst) foreach ($stmt->consts as $c) $constants[(string)$c->name]=true;
        }
        foreach ($type->getTraitUses() as $use) {
            must(!$use->adaptations,$use,'page trait adaptations');
            foreach ($use->traits as $item) {
                $trait=$this->traits[$this->name($item)] ?? null;
                must($trait,$item,'missing page trait '.$this->name($item));
                foreach ($this->compose($trait,$seen) as $member) {
                    if ($member instanceof T\ClassMethod) {
                        $method=strtolower((string)$member->name);
                        if (isset($methods[$method]) && $methods[$method]===true) continue;
                        must(!isset($methods[$method]),$member,'conflicting trait method');
                        $methods[$method]=false;
                    } elseif ($member instanceof T\ClassConst) {
                        foreach ($member->consts as $constant) {
                            $key=(string)$constant->name;
                            must(!isset($constants[$key]),$constant,'conflicting trait constant');
                            $constants[$key]=true;
                        }
                    } else must($member instanceof T\Nop,$member,'unsupported page trait state');
                    $body[]=$member;
                }
            }
        }
        return $body;
    }

    public function resolve(array $nodes): array
    {
        $resolver = new PhpParser\NodeVisitor\NameResolver(null,['replaceNodes'=>false]);
        return (new PhpParser\NodeTraverser($resolver))->traverse($nodes);
    }

    private function name(Name $name): string
    {
        return (string)$name->getAttribute('resolvedName',$name);
    }

    // A caller can use a public Page Object string without constructing
    // the page, including in the very first visit.
    public function constantArgument(E $arg): E
    {
        if (!$arg instanceof E\ClassConstFetch || !$arg->class instanceof Name ||
            !$arg->name instanceof Identifier || strtolower((string)$arg->name)==='class') return $arg;
        $class=$this->classes[$this->name($arg->class)] ?? null;
        if (!$class) return $arg;
        foreach ($class->getConstants() as $group) foreach ($group->consts as $constant) {
            if ((string)$constant->name!==(string)$arg->name) continue;
            must($group->isPublic(),$arg,'non-public page constant');
            if ($constant->value instanceof S\String_) return $constant->value;
        }
        return $arg;
    }

    public function recognizes(E\New_ $new): bool
    {
        return $new->class instanceof Name && isset($this->classes[$this->name($new->class)]);
    }

    public function construct(E\New_ $new, ?string $page, ?callable $bind=null): array
    {
        $inputs=argsOf($new,count($new->args));
        $input=array_shift($inputs);
        must($new->class instanceof Name && $page!==null && $input instanceof E\Variable &&
            $input->name===$page,$new,'expected current browser page');
        $name = $this->name($new->class);
        $lineage = [];
        $ctor = null;
        while (true) {
            $class = $this->classes[$name] ?? null;
            if ($class && $class->getTraitUses()) {
                $class=clone $class;
                $class->stmts=$this->compose($class);
            }
            must($class && !isset($lineage[$name]) &&
                !$class->getMethod('__destruct') && !$class->getMethod('__call') &&
                ($lineage || !$class->isAbstract()),$new,'unsupported page class '.$name);
            $lineage[$name] = $class;
            $ctor ??= $class->getMethod('__construct');
            if (!$class->extends) break;
            $name = $this->name($class->extends);
        }
        if ($inputs) {
            $owner=array_key_first($lineage);
            $child=$lineage[$owner];
            $forward=$ctor->stmts[0]->expr ?? null;
            $param=$ctor->params[0] ?? null;
            must($ctor && $ctor===$child->getMethod('__construct') && $ctor->isPublic() && !$ctor->byRef &&
                count($ctor->params)===count($inputs)+1 && count($ctor->stmts)===1 &&
                $ctor->stmts[0] instanceof T\Expression && $forward instanceof E\StaticCall &&
                $forward->class instanceof Name && (string)$forward->class==='parent' &&
                $forward->name instanceof Identifier && (string)$forward->name==='__construct' &&
                !$param->flags && !$param->byRef && !$param->variadic && $param->type instanceof Name &&
                $this->name($param->type)==='Pest\Browser\Api\PendingAwaitablePage',
                $new,'expected a forwarding page constructor');
            [$argument]=argsOf($forward,1);
            must($argument instanceof E\Variable && $argument->name===$param->var->name,
                $forward,'expected forwarded browser page');
            $properties=[];
            foreach ($inputs as $i=>$arg) {
                $property=$ctor->params[$i+1];
                must($property->flags===(PhpParser\Modifiers::PRIVATE | PhpParser\Modifiers::READONLY) &&
                    !$property->byRef && !$property->variadic && !$property->attrGroups && empty($property->hooks) &&
                    $property->type instanceof Identifier && (string)$property->type==='string' &&
                    $property->var->name!==$param->var->name && !isset($properties[$property->var->name]),
                    $property,'expected readonly string page property');
                $properties[$property->var->name]=$bind ? $bind($arg) : $arg;
            }
            $lineage[$owner]=clone $child;
            $lineage[$owner]->setAttribute('pageProperties',$properties);
            $ctor=null;
            foreach (array_slice($lineage,1) as $parent) {
                if ($ctor=$parent->getMethod('__construct')) break;
            }
            must($ctor && !isset($properties[$ctor->params[0]->var->name ?? '']),$new,'conflicting page property');
        }
        must($ctor && $ctor->isPublic() && $ctor->stmts===[] && count($ctor->params)===1,$new,'expected empty page constructor');
        $field = $ctor->params[0];
        must($field->flags && !$field->byRef && !$field->variadic && empty($field->hooks) &&
            (!$field->type || ($field->type instanceof Name &&
                $this->name($field->type)==='Pest\\Browser\\Api\\PendingAwaitablePage')),
            $ctor,'expected promoted browser page');
        return [$lineage,$field->var->name];
    }

    private function parameters(T\ClassMethod $method, array $args, E $call, T\Class_ $owner, int $depth=0): array
    {
        must(count($args)<=count($method->params),$call,'extra page argument');
        $params = [];
        foreach ($method->params as $i=>$param) {
            $value = $args[$i] ?? $param->default;
            if (!isset($args[$i]) && $value instanceof E\ClassConstFetch) {
                $value=$this->literal($value,$owner,[],$depth+1);
            }
            // A literal enum case is non-null even when the parameter also
            // accepts null. Keep the runtime type check for the case value.
            if ($param->type instanceof PhpParser\Node\NullableType && $param->type->type instanceof Name &&
                $value instanceof E\Variable && $call->hasAttribute('pageBindings') &&
                !$param->byRef && !$param->variadic && ($enum=$value->getAttribute('constantOwner')) &&
                str_starts_with($enum,'App\\Enums\\') && $enum===$this->name($param->type->type)) {
                $value->setAttribute('pageModel',new Name\FullyQualified($enum));
                $params[$param->var->name]=$value;
                continue;
            }
            if ($param->type instanceof Name && $value instanceof E\ClassConstFetch &&
                $value->hasAttribute('pageModel') && !$param->byRef && !$param->variadic &&
                $this->name($param->type)===(string)$value->getAttribute('pageModel')) {
                $params[$param->var->name]=$value;
                continue;
            }
            if ($param->type instanceof Name && $value instanceof E\Variable && $value->hasAttribute('pageString') &&
                str_starts_with($this->name($param->type),'App\\')) {
                $model=$value->getAttribute('pageModel');
                must(!$param->byRef && !$param->variadic && ($call->hasAttribute('pageBindings') ||
                    ($model && (string)$model===$this->name($param->type))),
                    $call,'unsupported nested model parameter');
                $value->setAttribute('pageModel',new Name\FullyQualified($this->name($param->type)));
                $params[$param->var->name]=$value;
                continue;
            }
            if ($value instanceof E\UnaryMinus && ($value->expr instanceof S\Float_ || $value->expr instanceof S\Int_)) {
                $value=clone $value->expr;
                $value->value=-$value->value;
            }
            if ($param->type instanceof Identifier && (string)$param->type==='float' &&
                $call->hasAttribute('pageBindings') && $value?->hasAttribute('pageString') &&
                !$param->byRef && !$param->variadic && (string)$method->name==='assertFooterAmount' &&
                $param->var->name==='expected' && $owner->getMethod('footerAmount')) {
                $value->setAttribute('amountBinding',true);
                $params[$param->var->name]=$value;
                continue;
            }
            if ($param->type instanceof PhpParser\Node\UnionType && count($param->type->types)===2 &&
                !$param->byRef && !$param->variadic && $call->hasAttribute('pageBindings') &&
                $value instanceof E\Variable && $value->hasAttribute('pageString')) {
                $types=array_map(static fn($t)=>$t instanceof Identifier ? (string)$t : '',$param->type->types);
                sort($types);
                must($types===['int','string'],$call,'expected string or integer route parameter');
                $value->setAttribute('numericBinding','route');
                $params[$param->var->name]=$value;
                continue;
            }
            if ($param->type instanceof Identifier && in_array((string)$param->type,['int','float'],true) &&
                !$param->byRef && !$param->variadic && $call->hasAttribute('pageBindings') &&
                $value instanceof E\Variable && $value->hasAttribute('pageString')) {
                $value->setAttribute('numericBinding',(string)$param->type);
                $params[$param->var->name]=$value;
                continue;
            }
            $kind = match (true) {
                $value?->hasAttribute('numericBinding')=>$value->getAttribute('numericBinding'),
                $value?->hasAttribute('countTarget')=>'int',
                $value?->getAttribute('pageModel')=>null,
                $value?->getAttribute('pageString') || $value?->getAttribute('pageConcat')=>'string',
                $value instanceof S\String_=>'string',
                $value instanceof S\Int_=>'int',
                $value instanceof S\Float_=>'float',
                $value instanceof E\ConstFetch && in_array(strtolower((string)$value->name),['true','false'],true)=>'bool',
                $value instanceof E\ConstFetch && strtolower((string)$value->name)==='null'=>'null',
                $value instanceof E\Array_=>'array',
                default=>null,
            };
            $type=$param->type instanceof PhpParser\Node\NullableType ? $param->type->type : $param->type;
            must(!$param->byRef && !$param->variadic && $kind &&
                (!$type || ($kind==='null' && $param->type instanceof PhpParser\Node\NullableType) ||
                    ($type instanceof Identifier && ((string)$type===$kind || ((string)$type==='float' && $kind==='int')))),
                $call,'expected literal page parameter');
            if ($param->type instanceof PhpParser\Node\NullableType && (string)$type==='string' &&
                $call->hasAttribute('pageBindings') && $value?->hasAttribute('pageString')) {
                // Only admit null when every read is guarded by a non-null
                // branch or an explicit coalesce with a throw.
                $finder=new PhpParser\NodeFinder();
                $refs=$finder->find($method->stmts,static fn($node)=>$node instanceof E\Variable &&
                    $node->name===$param->var->name);
                $required=$finder->find($method->stmts,static fn($node)=>$node instanceof E\BinaryOp\Coalesce &&
                    $node->left instanceof E\Variable && $node->left->name===$param->var->name &&
                    $node->right instanceof E\Throw_);
                foreach ($method->stmts as $stmt) {
                    if (!$stmt instanceof T\If_ || $stmt->else || $stmt->elseifs || !$stmt->stmts ||
                        !$stmt->cond instanceof E\BinaryOp\NotIdentical || !$stmt->cond->left instanceof E\Variable ||
                        $stmt->cond->left->name!==$param->var->name || !$stmt->cond->right instanceof E\ConstFetch ||
                        strtolower((string)$stmt->cond->right->name)!=='null') continue;
                    $inside=$finder->find($stmt,static fn($node)=>$node instanceof E\Variable &&
                        $node->name===$param->var->name);
                    if (count($refs)===count($inside)) $value->setAttribute('nullableBinding',true);
                }
                if ($required && count($refs)===count($required)) $value->setAttribute('nullableBinding',true);
            }
            $params[$param->var->name] = $value;
        }
        return $params;
    }

    // Resolve self:: in the defining class, even when a subclass overrides
    // a helper. Only pure, single-return builders are evaluated.
    private function literal(E $expr, T\Class_ $class, array $params, int $depth=0): E
    {
        must($depth<24,$expr,'recursive page expression');
        if ($expr->hasAttribute('pageOption')) return $expr;
        if ($expr instanceof E\PropertyFetch && $expr->var instanceof E\Variable && $expr->var->name==='this' &&
            $expr->name instanceof Identifier && ($property=$class->getAttribute('pageProperties',[])[(string)$expr->name] ?? null)) {
            return $property;
        }
        if ($expr instanceof E\Variable && is_string($expr->name) && isset($params[$expr->name])) return $params[$expr->name];
        if ($expr instanceof S\String_ || $expr instanceof S\Int_ || $expr instanceof S\Float_) return $expr;
        if (($expr instanceof E\PropertyFetch || $expr instanceof E\MethodCall) &&
            $expr->name instanceof Identifier && $expr->var instanceof E\Variable && is_string($expr->var->name) &&
            isset($params[$expr->var->name]) && $params[$expr->var->name]->getAttribute('pageModel')) {
            must($expr instanceof E\PropertyFetch || (!$expr->args &&
                in_array((string)$expr->name,['getRouteKey','getKey'],true)),$expr,'unsupported page model method');
            $read=clone $expr;
            $read->var=$params[$expr->var->name];
            $read->setAttribute('pageModelRead',true);
            return $read;
        }
        if ($expr instanceof E\ClassConstFetch && $expr->class instanceof Name && $expr->name instanceof Identifier &&
            str_starts_with($this->name($expr->class),'App\\Enums\\') && strtolower((string)$expr->name)!=='class') {
            $type=new Name\FullyQualified($this->name($expr->class));
            return new E\ClassConstFetch($type,$expr->name,['pageModel'=>$type]);
        }
        if ($expr instanceof E\Match_ && $expr->cond instanceof E\Variable && is_string($expr->cond->name) &&
            isset($params[$expr->cond->name]) && ($model=$params[$expr->cond->name]->getAttribute('pageModel'))) {
            // Resolve enum constants in the declaring page's namespace. The
            // shared expression compiler compares actual cases at runtime.
            $arms=[];
            foreach ($expr->arms as $arm) {
                $conditions=null;
                foreach ($arm->conds ?? [] as $cond) {
                    must($cond instanceof E\ClassConstFetch && $cond->class instanceof Name &&
                        $this->name($cond->class)===(string)$model && $cond->name instanceof Identifier &&
                        strtolower((string)$cond->name)!=='class',$cond,'expected page enum case');
                    $conditions[]=new E\ClassConstFetch($model,$cond->name);
                }
                $body=$arm->body;
                if ($body instanceof E\Throw_) {
                    $error=$body->expr;
                    must($error instanceof E\New_ && $error->class instanceof Name &&
                        $this->name($error->class)==='InvalidArgumentException',$body,'unsupported page label exception');
                    [$message]=argsOf($error,1);
                    $detail=$this->literal($message,$class,$params,$depth+1);
                    $body=new E\Throw_(new E\New_(new Name\FullyQualified('InvalidArgumentException'),
                        [new PhpParser\Node\Arg($detail)]));
                } else must($body instanceof S\String_,$body,'expected literal page label');
                $arms[]=new PhpParser\Node\MatchArm($conditions,$body);
            }
            return new E\Match_($params[$expr->cond->name],$arms,['pageConcat'=>true]);
        }
        if (($expr instanceof E\BinaryOp\Plus || $expr instanceof E\BinaryOp\Minus) &&
            $expr->left instanceof E\Variable && is_string($expr->left->name) &&
            isset($params[$expr->left->name]) && ($count=$params[$expr->left->name]->getAttribute('countTarget')) &&
            $expr->right instanceof S\Int_ && $expr->right->value>=0) {
            $op=$expr instanceof E\BinaryOp\Minus ? ' - ' : ' + ';
            return new E\Variable('@expected',['countTarget'=>'('.$count.$op.$expr->right->value.'i64)']);
        }
        if ($expr instanceof E\BinaryOp\Plus || $expr instanceof E\BinaryOp\Minus) {
            $left=$this->literal($expr->left,$class,$params,$depth+1);
            $right=$this->literal($expr->right,$class,$params,$depth+1);
            must($left instanceof S\Int_ && $right instanceof S\Int_,
                $expr,'expected integer page offset');
            $offset=$expr instanceof E\BinaryOp\Minus ? $left->value-$right->value : $left->value+$right->value;
            must(is_int($offset),$expr,'integer page offset overflow');
            return new S\Int_($offset);
        }
        if ($expr instanceof E\BinaryOp\Coalesce) {
            $left=$this->literal($expr->left,$class,$params,$depth+1);
            if ($expr->right instanceof E\Throw_ && ($left->hasAttribute('nullableBinding') ||
                ($left instanceof E\ConstFetch && strtolower((string)$left->name)==='null'))) {
                $error=$expr->right->expr;
                must($error instanceof E\New_ && $error->class instanceof Name &&
                    $this->name($error->class)==='InvalidArgumentException',$expr,'expected missing argument exception');
                [$message]=argsOf($error,1);
                must($message instanceof S\String_,$message,'expected literal missing argument message');
                return new E\Variable('@required',['pageConcat'=>true,'requiredString'=>[$left,$message->value]]);
            }
            if ($left instanceof E\ConstFetch && strtolower((string)$left->name)==='null') {
                return $this->literal($expr->right,$class,$params,$depth+1);
            }
            must($left instanceof S\String_ || $left->hasAttribute('pageString') ||
                $left->hasAttribute('pageConcat'),$expr,'unknown nullable page argument');
            return $left;
        }
        if ($expr instanceof E\ClassConstFetch && $expr->class instanceof Name && $expr->name instanceof Identifier &&
            isset($this->classes[$this->name($expr->class)])) {
            $other=$this->classes[$this->name($expr->class)];
            foreach ($other->getConstants() as $group) foreach ($group->consts as $constant) {
                if ((string)$constant->name!==(string)$expr->name) continue;
                must($group->isPublic(),$expr,'non-public page constant');
                return $this->literal($constant->value,$other,[],$depth+1);
            }
        }
        if ($expr instanceof E\Cast\Int_) {
            $number=$this->literal($expr->expr,$class,$params,$depth+1);
            if ($number instanceof S\Float_ || $number instanceof S\Int_) return new S\Int_((int)$number->value);
            must(in_array($number->getAttribute('numericBinding'),['int','float'],true),$expr,'expected bound number');
            return new E\Cast\Int_($number,['numericBinding'=>'int']);
        }
        if (called($expr,['sprintf'])) {
            $args=argsOf($expr,count($expr->args));
            $format=array_shift($args);
            must($format instanceof S\String_ && $args && count($args)<=8 &&
                substr_count($format->value,'%')===count($args) &&
                substr_count($format->value,'%d')===count($args),$expr,'expected integer selector format');
            $parts=explode('%d',$format->value);
            $result=new S\String_(array_shift($parts));
            foreach ($args as $i=>$arg) {
                $number=$this->literal($arg,$class,$params,$depth+1);
                must($number instanceof S\Int_ || $number->getAttribute('numericBinding')==='int',
                    $arg,'expected integer selector argument');
                $result=new E\BinaryOp\Concat(new E\BinaryOp\Concat($result,$arg),new S\String_($parts[$i]));
            }
            return $this->literal($result,$class,$params,$depth+1);
        }
        if (called($expr,['preg_quote'])) {
            [$text,$delimiter]=argsOf($expr,2);
            $text=$this->literal($text,$class,$params,$depth+1);
            $delimiter=$this->literal($delimiter,$class,$params,$depth+1);
            must($text instanceof S\String_ && $delimiter instanceof S\String_ &&
                strlen($delimiter->value)===1,$expr,'expected literal selector regex and delimiter');
            return new S\String_(preg_quote($text->value,$delimiter->value));
        }
        // Keep local file reads in the shared application adapter. Migration
        // never opens a path supplied by a test or runs its selector code.
        if (called($expr,['basename','strtolower','pathinfo','base64_encode']) ||
            ($expr instanceof E\Cast\String_ && called($expr->expr,['file_get_contents']))) {
            $cast=$expr instanceof E\Cast\String_;
            $source=$cast ? $expr->expr : $expr;
            $extension=called($source,['pathinfo']);
            $args=argsOf($source,$extension ? 2 : 1);
            if ($extension) must($args[1] instanceof E\ConstFetch && (string)$args[1]->name==='PATHINFO_EXTENSION',
                $expr,'expected extension flag');
            $node=clone $source;
            $node->args[0]=new PhpParser\Node\Arg($this->literal($args[0],$class,$params,$depth+1));
            if ($cast) $node=new E\Cast\String_($node);
            $node->setAttribute('pageConcat',true);
            return $node;
        }
        if ($expr instanceof E\Cast\String_) {
            $value=$this->literal($expr->expr,$class,$params,$depth+1);
            if ($value instanceof S\String_ || $value instanceof S\Int_) return new S\String_((string)$value->value);
            if ($value instanceof E\ConstFetch && in_array(strtolower((string)$value->name),['true','false','null'],true)) {
                return new S\String_(strtolower((string)$value->name)==='true' ? '1' : '');
            }
            must(!$value->getAttribute('pageModel') && ($value->getAttribute('pageModelRead') ||
                $value->getAttribute('pageString') || $value->getAttribute('pageConcat')),$expr,'unsupported page string cast');
            return new E\Cast\String_($value,['pageConcat'=>true,'pageModelRead'=>$value->getAttribute('pageModelRead')]);
        }
        if ($expr instanceof E\Match_) {
            $node=clone $expr;
            $node->cond=$this->literal($expr->cond,$class,$params,$depth+1);
            foreach ($node->arms as $arm) {
                must($arm->body instanceof S\String_,$arm,'expected string page match arm');
                foreach ($arm->conds ?? [] as $cond) must($cond instanceof S\String_,$cond,'expected string page match key');
            }
            $node->setAttribute('pageConcat',true);
            return $node;
        }
        if ($expr instanceof E\Ternary && $expr->if) {
            $cond=$expr->cond;
            if ($cond instanceof E\BinaryOp\SmallerOrEqual && $cond->right instanceof S\Int_) {
                $left=$this->literal($cond->left,$class,$params,$depth+1);
                must($left instanceof S\Int_,$cond,'expected literal selector count');
                return $this->literal($left->value<=$cond->right->value ? $expr->if : $expr->else,$class,$params,$depth+1);
            }
            if ($cond instanceof E\BinaryOp\NotIdentical || $cond instanceof E\BinaryOp\Identical) {
                $left=$this->literal($cond->left,$class,$params,$depth+1);
                if (($type=$left->getAttribute('pageModel')) && $cond->right instanceof E\ClassConstFetch) {
                    $right=$this->literal($cond->right,$class,$params,$depth+1);
                    must((string)$right->getAttribute('pageModel')===(string)$type &&
                        $expr->if instanceof S\String_ && $expr->else instanceof S\String_,$expr,'expected enum label alternatives');
                    $test=clone $cond;
                    $test->left=$left;
                    $test->right=$right;
                    return new E\Ternary($test,$expr->if,$expr->else,['pageConcat'=>true]);
                }
                if ($left instanceof S\Int_ && $cond->right instanceof S\Int_) {
                    $equal=$left->value===$cond->right->value;
                    $yes=$cond instanceof E\BinaryOp\Identical ? $equal : !$equal;
                    return $this->literal($yes ? $expr->if : $expr->else,$class,$params,$depth+1);
                }
                must($cond->right instanceof E\ConstFetch && strtolower((string)$cond->right->name)==='null',$cond,'expected null comparison');
                $isNull=$left instanceof E\ConstFetch && strtolower((string)$left->name)==='null';
                $yes=$cond instanceof E\BinaryOp\Identical ? $isNull : !$isNull;
            } else {
                $flag=$this->literal($cond,$class,$params,$depth+1);
                must($flag instanceof E\ConstFetch && in_array(strtolower((string)$flag->name),['true','false'],true),$cond,'expected page flag');
                $yes=strtolower((string)$flag->name)==='true';
            }
            return $this->literal($yes ? $expr->if : $expr->else,$class,$params,$depth+1);
        }
        if (called($expr,['json_encode'])) {
            $args=argsOf($expr,count($expr->args));
            $flags=$args[1] ?? null;
            $unicode=$flags instanceof E\BinaryOp\BitwiseOr && $flags->left instanceof E\ConstFetch &&
                (string)$flags->left->name==='JSON_UNESCAPED_UNICODE' && $flags->right instanceof E\ConstFetch &&
                (string)$flags->right->name==='JSON_THROW_ON_ERROR';
            must(count($args)===1 || (count($args)===2 && ($unicode || ($flags instanceof E\ConstFetch &&
                (string)$flags->name==='JSON_THROW_ON_ERROR'))),$expr,'unsupported encoding options');
            $arg=$this->literal($args[0],$class,$params,$depth+1);
            if (!$arg->getAttribute('pageModel') && ($arg->getAttribute('pageString') || $arg->getAttribute('pageConcat'))) {
                $encoded=new E\Variable('@json',['pageJson'=>$arg,'pageConcat'=>true]);
                return $encoded;
            }
            must($arg instanceof S\String_ && preg_match('//u',$arg->value),$expr,'expected UTF-8 selector');
            return new S\String_(json_encode($arg->value,JSON_THROW_ON_ERROR | ($unicode ? JSON_UNESCAPED_UNICODE : 0)));
        }
        if ($expr instanceof E\ConstFetch && in_array(strtolower((string)$expr->name),['true','false','null'],true)) return $expr;
        if ($expr instanceof E\Array_) {
            $array=clone $expr;
            $array->items=[];
            foreach ($expr->items as $item) {
                must($item && !$item->byRef && !$item->unpack,$expr,'invalid page list');
                $copy=clone $item;
                if ($item->key) $copy->key=$this->literal($item->key,$class,$params,$depth+1);
                $copy->value=$this->literal($item->value,$class,$params,$depth+1);
                $array->items[]=$copy;
            }
            return $array;
        }
        if ($expr instanceof E\BinaryOp\Concat || $expr instanceof S\InterpolatedString) {
            $parts = $expr instanceof E\BinaryOp\Concat ? [$expr->left,$expr->right] : $expr->parts;
            $text = '';
            $dynamic=false;
            $result=new S\String_('');
            foreach ($parts as $part) {
                $value = $part instanceof PhpParser\Node\InterpolatedStringPart ? $part
                    : $this->literal($part,$class,$params,$depth+1);
                if (in_array($value->getAttribute('numericBinding'),['int','route'],true)) {
                    $value=new E\Cast\String_($value,['pageConcat'=>true]);
                }
                if ($count=$value->getAttribute('countTarget')) {
                    $value=new E\Variable('@index',['pageCountText'=>$count,'pageConcat'=>true]);
                }
                if (!$value->getAttribute('pageModel') && ($value->getAttribute('pageString') || $value->getAttribute('pageConcat') || $value->getAttribute('pageModelRead'))) {
                    $dynamic=true;
                    $result=new E\BinaryOp\Concat($result,$value);
                    continue;
                }
                must($value instanceof S\String_ || $value instanceof S\Int_ || $value instanceof PhpParser\Node\InterpolatedStringPart,$expr,'invalid page selector part');
                $result=new E\BinaryOp\Concat($result,new S\String_((string)$value->value));
                $text .= $value->value;
                must(strlen($text)<=65536,$expr,'page selector too long');
            }
            if ($dynamic) {
                $result->setAttribute('pageConcat',true);
                return $result;
            }
            return new S\String_($text);
        }
        if ($expr instanceof E\MethodCall && $expr->var instanceof E\Variable && $expr->var->name==='this' &&
            $expr->name instanceof Identifier) {
            // $this calls dispatch to the concrete class. Private helpers
            // and self:: constants still belong to their declaring class.
            $name=(string)$expr->name;
            $scope=$class->getMethod($name)?->isPrivate() ? [$class] : $this->dispatch;
            foreach ($scope as $owner) {
                if (!($method=$owner->getMethod($name))) continue;
                must(!$method->isStatic() && !$method->byRef && (!$method->isPrivate() || $class===$owner) &&
                    $method->returnType instanceof Identifier && (string)$method->returnType==='string' &&
                    count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\Return_ &&
                    $method->stmts[0]->expr,$expr,'expected pure instance selector builder');
                $arguments=$this->callParameters($method,$this->boundCall($expr,$class,$params),$owner);
                $result=$this->literal($method->stmts[0]->expr,$owner,$arguments,$depth+1);
                must($result instanceof S\String_ || $result->hasAttribute('pageString') ||
                    $result->hasAttribute('pageConcat'),$expr,'expected string instance selector');
                return $result;
            }
        }
        // A public selector may be shared by sibling Page Objects.
        $external=$expr instanceof E\StaticCall && $expr->class instanceof Name &&
            !in_array((string)$expr->class,['self','static','parent'],true)
            ? ($this->classes[$this->name($expr->class)] ?? null) : null;
        if (($expr instanceof E\ClassConstFetch || $expr instanceof E\StaticCall) &&
            $expr->class instanceof Name && $expr->name instanceof Identifier &&
            ($external || (string)$expr->class==='self' || ($expr instanceof E\ClassConstFetch &&
                (string)$expr->class==='static' && $this->dispatch))) {
            $owner = (string)$expr->class==='static' ? $this->dispatch[array_key_first($this->dispatch)] : ($external ?? $class);
            while ($owner) {
                if ($expr instanceof E\ClassConstFetch) {
                    foreach ($owner->getConstants() as $group) foreach ($group->consts as $constant) {
                        if ((string)$constant->name!==(string)$expr->name) continue;
                        must($owner===$class || !$group->isPrivate(),$expr,'private page constant');
                        return $this->literal($constant->value,$owner,[],$depth+1);
                    }
                } elseif ($method = $owner->getMethod((string)$expr->name)) {
                    must($method->isStatic() && !$method->byRef && ($external ? $method->isPublic() : ($owner===$class || !$method->isPrivate())) &&
                        $method->returnType instanceof Identifier && (string)$method->returnType==='string' &&
                        in_array(count($method->stmts ?? []),[1,2],true) &&
                        end($method->stmts) instanceof T\Return_ && end($method->stmts)->expr,$expr,'expected pure selector builder');
                    $args = [];
                    foreach (argsOf($expr,count($expr->args)) as $arg) {
                        $args[] = $this->literal($arg,$class,$params,$depth+1);
                    }
                    $bound = $this->parameters($method,$args,$expr,$owner,$depth);
                    if (count($method->stmts)===2) {
                        $stmt=$method->stmts[0];
                        $assign=$stmt->expr ?? null;
                        must($stmt instanceof T\Expression && $assign instanceof E\Assign &&
                            $assign->var instanceof E\Variable && is_string($assign->var->name) &&
                            $assign->var->name!=='this' && !isset($bound[$assign->var->name]) &&
                            $assign->expr instanceof E\Ternary,$stmt,'expected local selector label');
                        $label=$this->literal($assign->expr,$owner,$bound,$depth+1);
                        must($label instanceof S\String_,$stmt,'expected literal selector label');
                        $bound[$assign->var->name]=$label;
                    }
                    $result = $this->literal(end($method->stmts)->expr,$owner,$bound,$depth+1);
                    must($result instanceof S\String_ || $result->getAttribute('pageString') || $result->getAttribute('pageConcat'),$expr,'expected string selector');
                    return $result;
                }
                $owner = $owner->extends ? ($this->classes[$this->name($owner->extends)] ?? null) : null;
            }
        }
        throw new DomainException('line '.$expr->getStartLine().' unsupported page argument');
    }

    private function method(array $classes, E\MethodCall $call, int $arity): T\ClassMethod
    {
        must($call->var instanceof E\Variable && $call->var->name==='this' &&
            $call->name instanceof Identifier,$call,'expected local visibility helper');
        foreach ($classes as $class) {
            $fn = $class->getMethod((string)$call->name);
            if (!$fn) continue;
            must(!$fn->isStatic() && !$fn->isPrivate() && !$fn->byRef && count($fn->params)===$arity &&
                !$fn->isAbstract(),$call,'unsupported visibility helper');
            return $fn;
        }
        throw new DomainException('unknown visibility helper');
    }

    private function onField($expr, string $field, string $method): bool
    {
        return $expr instanceof E\MethodCall && $expr->name instanceof Identifier &&
            (string)$expr->name===$method && $expr->var instanceof E\PropertyFetch &&
            $expr->var->name instanceof Identifier && (string)$expr->var->name===$field &&
            $expr->var->var instanceof E\Variable && $expr->var->var->name==='this';
    }

    private function clock($expr): bool
    {
        if (!called($expr,['microtime'])) return false;
        [$flag] = argsOf($expr,1);
        return $flag instanceof E\ConstFetch && strtolower((string)$flag->name)==='true';
    }

    private function handle(array $classes, string $field, E\MethodCall $call): void
    {
        argsOf($call,0);
        $body = $this->method($classes,$call,0)->stmts;
        $result = array_pop($body);
        must($result instanceof T\Return_,$call,'unsupported page handle');
        $read = $result->expr;
        if ($body) {
            $set = $body[0]->expr ?? null;
            must(count($body)===1 && $body[0] instanceof T\Expression && $set instanceof E\Assign &&
                $set->var instanceof E\Variable && is_string($set->var->name) && $set->var->name!=='this' &&
                $read instanceof E\Variable && $read->name===$set->var->name,$call,'unsupported page handle');
            $read = $set->expr;
        }
        must($this->onField($read,$field,'page') && !$read->args,$call,'unsupported page handle');
    }

    private function driverNavigation(E\MethodCall $call, array $classes, string $field, T\Class_ $class, array $params): E
    {
        if ($this->onField($call->var,$field,'page')) argsOf($call->var,0);
        else $this->handle($classes,$field,$call->var);
        [$url,$options]=browserGotoArguments($call);
        if ($url instanceof S\String_ && $url->value==='about:blank') return clone $call;
        $relative=browserFrontendPath($url);
        must($relative!==null,$call,'unsupported frontend origin');
        $step = clone $call;
        if ($options!==null) $step->setAttribute('gotoOptions',$options);
        $path=$this->literal($relative,$class,$params);
        $step->setAttribute('frontendPath',$path->getAttribute('pageConcat') || $path->getAttribute('pageString')
            ? $path : pathOf($path,false));
        return $step;
    }

    // Only collapse a probe whose entire body reads visibility on the first
    // locator. A helper name alone cannot establish what the loop does.
    private function firstVisible(array $classes, string $field, E\MethodCall $probe): void
    {
        $fn = $this->method($classes,$probe,1);
        $param = $fn->params[0];
        must(!$param->byRef && !$param->variadic && $param->type instanceof Identifier &&
            (string)$param->type==='string' && count($fn->stmts)===2,$probe,'invalid visibility probe');
        [$setup,$result] = $fn->stmts;
        must($setup instanceof T\Expression && $setup->expr instanceof E\Assign &&
            $setup->expr->var instanceof E\Variable && is_string($setup->expr->var->name) &&
            $setup->expr->var->name!==$param->var->name && $setup->expr->expr instanceof E\MethodCall &&
            !$setup->expr->expr->args && $result instanceof T\Return_,$probe,'unsupported visibility setup');
        $this->handle($classes,$field,$setup->expr->expr);
        $local = $setup->expr->var->name;
        $this->locatorRead($result->expr,$local,$param->var->name,'isVisible',$probe);
    }

    private function locatorRead($read, string $local, string $selector, string $operation, E $probe): void
    {
        if ($read instanceof E\Cast\Bool_) $read = $read->expr;
        if ($read instanceof E\MethodCall && $read->name instanceof Identifier && (string)$read->name==='unstrict') {
            must($read->var instanceof E\Variable && $read->var->name===$local,$probe,'unexpected visibility scope');
            [$arrow] = argsOf($read,1);
            must($arrow instanceof E\ArrowFunction && !$arrow->params && !$arrow->byRef,$probe,'unsupported visibility callback');
            $read = $arrow->expr;
        }
        foreach ([$operation,'first','locator'] as $name) {
            must($read instanceof E\MethodCall && $read->name instanceof Identifier &&
                (string)$read->name===$name,$probe,'unsupported locator operation');
            if ($name==='locator') {
                [$key] = argsOf($read,1);
                must($key instanceof E\Variable && $key->name===$selector,$probe,'different locator argument');
            } else argsOf($read,0);
            $read = $read->var;
        }
        must($read instanceof E\Variable && $read->name===$local,$probe,'different locator receiver');
    }

    // A poll can reuse an argument already evaluated at method entry, but
    // must not rerun an arbitrary PHP expression on every browser probe.
    private function pollString(E $value, int $depth=0): string
    {
        must($depth<48,$value,'deep poll string');
        if ($value instanceof S\String_) return quoteRs($value->value);
        if ($value instanceof E\Cast\String_) return $this->pollString($value->expr,$depth+1);
        if ($value instanceof E\BinaryOp\Concat) {
            $left=$this->pollString($value->left,$depth+1);
            $right=$this->pollString($value->right,$depth+1);
            return '['.$left.', '.$right.'].concat().as_str()';
        }
        if ($count=$value->getAttribute('pageCountText')) return '('.$count.').to_string().as_str()';
        $id=$value->getAttribute('pageString');
        must($value instanceof E\Variable && is_string($id) && preg_match('/^_(?:page_(?:string|label|property|property_local)|read_argument)_[0-9]+$/D',$id) &&
            !$value->getAttribute('pageModel'),$value,'expected bound poll string');
        return 'String::from_utf8('.$id.'.clone().concat_bytes()?)?.as_str()';
    }

    // Emit native Rust boolean expressions to retain PHP short-circuit order.
    private function enumComparison(E\BinaryOp\Identical $expr, T\Class_ $class, array $params): E
    {
        $left=$this->literal($expr->left,$class,$params);
        $right=$this->literal($expr->right,$class,$params);
        $type=$right->getAttribute('pageModel');
        must($type && (string)$left->getAttribute('pageModel')===(string)$type,
            $expr,'expected matching enum operands');
        return new E\BinaryOp\Identical($left,$right);
    }

    private function bindLabel(E $arg, E\MethodCall $call, array &$output, bool $inString=false): E
    {
        // pageRead evaluates the complete selector once before polling.
        // Leave enum matches and conditional labels in that expression.
        if ($call->hasAttribute('inlineReadWait')) return $arg;
        if ($arg instanceof E\BinaryOp\Concat) {
            $result=clone $arg;
            $result->left=$this->bindLabel($arg->left,$call,$output,true);
            $result->right=$this->bindLabel($arg->right,$call,$output,true);
            return $result;
        }
        $enumValue=$arg instanceof E\PropertyFetch &&
            $arg->name instanceof Identifier && (string)$arg->name==='value' &&
            str_starts_with((string)$arg->var->getAttribute('pageModel'),'App\\Enums\\');
        if ($inString && $arg instanceof E\MethodCall &&
            $arg->hasAttribute('pageModelRead')) {
            // PHP concatenates route keys as text, including integer keys.
            $arg=new E\Cast\String_($arg);
        } elseif (!$enumValue && !$arg instanceof E\Match_ && !$arg instanceof E\Ternary) return $arg;
        $id='_page_label_'.$this->snapshotIndex++;
        $value=new E\Variable($id,['pageString'=>$id]);
        $bind=clone $call;
        $bind->setAttribute('bindStrings',[$id=>[$arg,$value]]);
        $output[]=$bind;
        return $value;
    }

    // Both the predicate and a matching timeout diagnostic may read the
    // same text. Generate independent reads, with the latter on failure only.
    private function containsSubject(E $read, array $classes, string $field, T\Class_ $class, array $params): string
    {
        if ($read instanceof E\Cast\String_) $read=$read->expr;
        must($read instanceof E\MethodCall && $read->name instanceof Identifier,$read,'expected page read');
        if ((string)$read->name==='url' && !$read->args && $read->var instanceof E\MethodCall) {
            $this->handle($classes,$field,$read->var);
            return 'page.url()';
        }
        must($read->var instanceof E\Variable && $read->var->name==='this',$read,'expected page helper');
        $fn=$class->getMethod((string)$read->name);
        if (($fn->stmts[0]->expr ?? null) instanceof E\Cast\String_ &&
            called($fn->stmts[0]->expr->expr,['parse_url'])) {
            return $this->parsedPath($read,$classes,$field,$class);
        }
        $query=$this->read([$classes,$field],$this->boundCall($read,$class,$params),$class);
        if ((string)$query->name==='script') {
            must(!$query->getAttribute('digitCount'),$read,'expected text observation');
            must(!$query->hasAttribute('requiredScript') && !$query->hasAttribute('splitScript') &&
                in_array($query->getAttribute('pageCast'),[null,'string'],true),$query,'expected text script');
            $source=$this->pollString(argsOf($query,1)[0]);
            $output='browser_script(&page, '.$source.'.to_owned()).await?';
            if ($query->hasAttribute('trimText')) $output='browser_trim('.$output.')?';
            return 'String::from_utf8(('.$output.').concat_bytes()?)?';
        }
        $steps=$query->getAttribute('locatorChain',[]);
        must((string)$query->name==='innerText' && !$query->hasAttribute('readWait') && !$query->args && count($steps)===2 &&
            (string)$steps[0]->name==='locator' && (string)$steps[1]->name==='first' && !$steps[1]->args,
            $query,'expected first text locator');
        $selector=$this->pollString(argsOf($steps[0],1)[0]);
        return '{ let query='.$selector.'.to_owned(); let tab=page.playwright().clone(); '.
            'laravel_browser::run(async move { tab.locator(&query).first().inner_text().await }).await? }';
    }

    // A polling predicate can supply a fallback that keeps it waiting.
    // Conditions guarding actions require a confirmed answer.
    private function condition(E $test, array $classes, string $field, T\Class_ $class, array $params, int $depth=0, ?array &$steps=null, ?string $pending=null): string
    {
        must($depth<24,$test,'deep browser condition');
        if ($test instanceof E\Variable && is_string($test->name) && isset($params[$test->name]) &&
            ($id=$params[$test->name]->getAttribute('booleanSnapshot'))) {
            return $id.'.truthy()';
        }
        if ($test instanceof E\BinaryOp\BooleanAnd || $test instanceof E\BinaryOp\BooleanOr) {
            $op = $test instanceof E\BinaryOp\BooleanAnd ? ' && ' : ' || ';
            $standalone=$pending===null && $test instanceof E\BinaryOp\BooleanOr;
            if ($standalone) $pending=self::UNCONFIRMED;
            $expression = $this->condition($test->left,$classes,$field,$class,$params,$depth+1,pending:$pending).
                $op.$this->condition($test->right,$classes,$field,$class,$params,$depth+1,pending:$pending);
            if ($standalone) return $this->confirmAlternatives($expression);
            return $depth ? '('.$expression.')' : $expression;
        }
        if ($test instanceof E\BooleanNot) {
            $opposite=match ($pending) { null=>null, 'false'=>'true', 'true'=>'false', default=>'!('.$pending.')' };
            return '!'.$this->condition($test->expr,$classes,$field,$class,$params,$depth+1,$steps,$opposite);
        }
        if ($test instanceof E\BinaryOp\Identical && called($test->left,['parse_url'])) {
            $path=$this->scriptPath($test->left,$classes,$field,$class);
            return $path.' == '.$this->pollString($this->literal($test->right,$class,$params));
        }
        if ($test instanceof E\BinaryOp\NotIdentical && $test->left instanceof E\Variable &&
            is_string($test->left->name) && ($params[$test->left->name] ?? null) instanceof E &&
            ($id=$params[$test->left->name]->getAttribute('pathSnapshot'))) {
            return $id.'.as_str() != '.$this->pollString($this->literal($test->right,$class,$params));
        }
        if ($test instanceof E\BinaryOp\NotIdentical && $test->left instanceof E\MethodCall &&
            $test->right instanceof E\Variable && is_string($test->right->name) &&
            isset($params[$test->right->name]) && ($id=$params[$test->right->name]->getAttribute('expectedVisibility'))) {
            $this->firstVisible($classes,$field,$test->left);
            $query=$this->pollString($this->literal(argsOf($test->left,1)[0],$class,$params));
            if ($pending!==null) {
                return '(match '.$this->visibilitySample($query).' { Some(found) => found != '.$id.', None => '.$pending.' })';
            }
            return '(browser.first_visible(&page, '.$query.').await != '.$id.')';
        }
        if (($test instanceof E\BinaryOp\Identical || $test instanceof E\BinaryOp\Greater ||
            $test instanceof E\BinaryOp\GreaterOrEqual) &&
            $test->left instanceof E\MethodCall) {
            $count=$this->countProbe($test->left,$classes,$field,$class,$params,$pending!==null);
            $expected=$this->literal($test->right,$class,$params);
            if ($expected->getAttribute('numericBinding')==='int' && $expected->hasAttribute('pageString')) {
                $id=$expected->getAttribute('pageString');
                $expected=new E\Variable('@typed',['countTarget'=>'(match &'.$id.' { Int(n) => *n, _ => return Err("expected count".into()) })']);
            }
            must($expected instanceof S\Int_ || $expected->hasAttribute('countTarget'),$test,'expected integer count');
            $operator=match (true) {
                $test instanceof E\BinaryOp\Greater=>' > ',
                $test instanceof E\BinaryOp\GreaterOrEqual=>' >= ',
                default=>' == ',
            };
            $comparison=$operator.($expected->getAttribute('countTarget') ?? $expected->value);
            if ($pending===null) return '('.$count.')'.$comparison;
            $match='match '.$count.' { Some(n) => n'.$comparison.', None => '.$pending.' }';
            return $depth ? '('.$match.')' : $match;
        }
        if (called($test,['str_contains'])) {
            [$read,$part]=argsOf($test,2);
            $part=$this->pollString($this->literal($part,$class,$params));
            return $this->containsSubject($read,$classes,$field,$class,$params).'.contains('.$part.')';
        }
        must($test instanceof E\MethodCall,$test,'unsupported browser condition');
        if (!$test->args) {
            $fn=$test->name instanceof Identifier ? $class->getMethod((string)$test->name) : null;
            if (($fn->stmts[1] ?? null) instanceof T\Foreach_) {
                return $this->anyVisible($fn,$test,$classes,$class,$field,$depth,$pending);
            }
            return $this->pathPredicate($test,$class,$field);
        }
        // A text visibility helper can delegate to the first-locator
        // probe with a selector built in the helper's own class.
        if (count($test->args)===2) {
            $fn=$this->method($classes,$test,2);
            must(count($fn->stmts)===1 && $fn->stmts[0] instanceof T\Return_ &&
                called($fn->stmts[0]->expr,['str_contains']) && $fn->returnType instanceof Identifier &&
                (string)$fn->returnType==='bool',$test,'expected a text containment helper');
            foreach ($classes as $owner) {
                if ($owner->getMethod((string)$test->name)===$fn) break;
            }
            $bound=$this->callParameters($fn,$this->boundCall($test,$class,$params),$owner);
            return $this->condition($fn->stmts[0]->expr,$classes,$field,$owner,$bound,$depth+1,pending:$pending);
        }
        $fn=$this->method($classes,$test,1);
        if (count($fn->stmts)===1 && $fn->stmts[0] instanceof T\Return_ &&
            $fn->stmts[0]->expr instanceof E\MethodCall && (string)$fn->returnType==='bool') {
            foreach ($classes as $owner) {
                if ($owner->getMethod((string)$test->name)===$fn) break;
            }
            $bound=$this->callParameters($fn,$this->boundCall($test,$class,$params),$owner);
            return $this->condition($fn->stmts[0]->expr,$classes,$field,$owner,$bound,$depth+1,pending:$pending);
        }
        $this->firstVisible($classes,$field,$test);
        [$arg] = argsOf($test,1);
        $query=$this->literal($arg,$class,$params);
        if ($steps!==null) $query=$this->bindLabel($query,$test,$steps);
        must(!$query instanceof S\String_ || $query->value!=='',$test,'empty locator');
        return $this->visibilityTest($this->pollString($query),$pending);
    }

    // A soft deadline stops polling and proceeds to the fallback action.
    private function softWait(T\Expression $init, T\While_ $loop, array $classes, string $field,
        T\Class_ $class, array $params): E\MethodCall
    {
        $limit=$loop->cond;
        $tests=[];
        while ($limit instanceof E\BinaryOp\BooleanAnd) {
            must(count($tests)<24,$loop,'deep pause condition');
            array_unshift($tests,$this->condition($limit->right,$classes,$field,$class,$params));
            $limit=$limit->left;
        }
        must($tests && in_array(count($loop->stmts),[1,2],true),$loop,'expected conditional pause');
        $pause=end($loop->stmts);
        [$timeout,$interval]=$this->pauseTiming($init,$limit,$pause,$field,$class,$params);
        $step=clone $pause->expr;
        if (count($loop->stmts)===2) {
            $click=$loop->stmts[0];
            must($click instanceof T\Expression && $this->onField($click->expr,$field,'click'),
                $loop,'expected a click before retrying');
            $step->setAttribute('retryClick',$this->boundCall($click->expr,$class,$params));
        }
        $step->setAttribute('softWait',['('.implode(') && (',$tests).')',$timeout,$interval]);
        return $step;
    }

    private function pauseTiming(T\Expression $init, E $limit, T $step, string $field,
        T\Class_ $class, array $params): array
    {
        $set=$init->expr;
        $wait=$step->expr ?? null;
        must($set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\BinaryOp\Plus && $this->clock($set->expr->left) &&
            $limit instanceof E\BinaryOp\Smaller && $this->clock($limit->left) &&
            $limit->right instanceof E\Variable && $limit->right->name===$set->var->name &&
            $step instanceof T\Expression && $this->onField($wait,$field,'wait'),$init,'unsupported bounded pause');
        $timeout=$this->literal($set->expr->right,$class,$params);
        [$interval]=argsOf($wait,1);
        foreach ([$timeout,$interval] as $duration) {
            must(($duration instanceof S\Int_ || $duration instanceof S\Float_) &&
                $duration->value>=0.001 && $duration->value<=3600,$init,'unsupported pause duration');
        }
        return [(int)round($timeout->value*1000),(int)round($interval->value*1000)];
    }

    // A nested snapshot owns its own deadline. Do not reduce it to one
    // evaluation of its underlying script in a text condition.
    private function nestedSnapshot(E $test, array $classes, string $field, T\Class_ $class, array $params): ?array
    {
        if (!called($test,['str_contains'])) return null;
        [$call,$expected]=argsOf($test,2);
        if (!$call instanceof E\MethodCall || !$call->name instanceof Identifier ||
            !$call->var instanceof E\Variable || $call->var->name!=='this') return null;
        $method=$class->getMethod((string)$call->name);
        $body=$method->stmts ?? [];
        if (count($body)<3 || !$body[count($body)-2] instanceof T\Do_) return null;
        $bound=$this->boundCall($call,$class,$params);
        $bound->setAttribute('nestedSnapshot',true);
        $read=$this->read([$classes,$field],$bound,$class);
        $snapshot=$read->getAttribute('snapshotProbe');
        must($snapshot && $snapshot[3]===null,$call,'expected nested text snapshot');
        return [$read,$this->literal($expected,$class,$params),true];
    }

    private function containsFailure(E $condition, array $args, array $classes, string $field,
        T\Class_ $class, array $params): ?array
    {
        if (!called($condition,['str_contains']) || count($args)<2) return null;
        [$read]=argsOf($condition,2);
        $format=array_shift($args);
        $last=array_pop($args);
        if (fingerprint($last)!==fingerprint($read) || !preg_match('/%s([^%]*)$/D',$format->value,$tail)) {
            return null;
        }
        foreach ($args as $arg) {
            if (!$arg instanceof E\Variable && !$arg instanceof S\String_) return null;
        }
        $prefix=new S\String_(substr($format->value,0,-strlen($tail[0])));
        $detail=$this->waitFormat($prefix,$args,$class,$params);
        $actual=$this->containsSubject($read,$classes,$field,$class,$params);
        return ['','format!("{}{}{}", '.$this->pollString($detail).', '.$actual.', '.quoteRs($tail[1]).')'];
    }

    private function guardedWait(array $body, array $classes, string $field, T\Class_ $class, array $params): E\MethodCall
    {
        $initial=null;
        if (count($body)===4 && ($body[0]->expr->expr ?? null) instanceof E\BinaryOp\Plus) {
            $stmt=array_splice($body,1,1)[0];
            $initial=$stmt->expr ?? null;
            must($stmt instanceof T\Expression && $initial instanceof E\Assign &&
                $initial->var instanceof E\Variable && is_string($initial->var->name) &&
                !isset($params[$initial->var->name]) &&
                (($initial->expr instanceof S\String_ && $initial->expr->value==='') ||
                    ($initial->expr instanceof E\ConstFetch && strtolower((string)$initial->expr->name)==='null' &&
                        $body[1] instanceof T\Do_ && ($body[1]->stmts[0]->expr ?? null) instanceof E\Assign &&
                        $this->onField($body[1]->stmts[0]->expr->expr,$field,'script')) ||
                    ($initial->expr instanceof S\Int_ && $initial->expr->value===0 && $body[1] instanceof T\Do_)),
                $stmt,'unexpected initial observation');
        }
        $enabled = count($body)===4;
        $locals = $params;
        if ($enabled) {
            $setup = array_shift($body);
            $handle = $setup->expr ?? null;
            must($setup instanceof T\Expression && $handle instanceof E\Assign &&
                $handle->var instanceof E\Variable && is_string($handle->var->name) &&
                !isset($locals[$handle->var->name]) && $handle->expr instanceof E\MethodCall,
                $setup,'invalid wait handle');
            $this->handle($classes,$field,$handle->expr);
            $locals[$handle->var->name] = true;
        }
        [$init,$loop,$final] = $body;
        $set = $init->expr ?? null;
        $limit = $loop->cond;
        must($init instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($locals[$set->var->name]) &&
            $set->expr instanceof E\BinaryOp\Plus && $this->clock($set->expr->left) &&
            $limit instanceof E\BinaryOp\Smaller && $this->clock($limit->left) &&
            $limit->right instanceof E\Variable && $limit->right->name===$set->var->name,
            $loop,'invalid wait deadline');
        $locals[$set->var->name] = true;
        $steps = $loop->stmts;
        // Consecutive early returns share a deadline. Combining their
        // predicates preserves the original short-circuit evaluation order.
        while (!$enabled && count($steps)>2 && $steps[0] instanceof T\If_ && $steps[1] instanceof T\If_) {
            $first=array_shift($steps);
            must(!$first->else && !$first->elseifs && count($first->stmts)===1 &&
                $first->stmts[0] instanceof T\Return_ && $first->stmts[0]->expr instanceof E\Variable &&
                $first->stmts[0]->expr->name==='this',$first,'unsupported wait branch');
            $steps[0]=clone $steps[0];
            $steps[0]->cond=new E\BinaryOp\BooleanOr($first->cond,$steps[0]->cond);
        }
        $observe=!$enabled && count($steps)===3;
        must(!$initial || $observe,$loop,'missing observation');
        if ($enabled || $observe) $assign = array_shift($steps);
        must(count($steps)===2,$loop,'unexpected wait actions');
        [$guard,$wait] = $steps;
        must($guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->stmts[0] instanceof T\Return_ && $guard->stmts[0]->expr instanceof E\Variable &&
            $guard->stmts[0]->expr->name==='this' && $wait instanceof T\Expression &&
            $this->onField($wait->expr,$field,'wait'),$loop,'unsupported wait actions');
        if ($enabled) {
            $check = $assign->expr ?? null;
            must($assign instanceof T\Expression && $check instanceof E\Assign && $check->var instanceof E\Variable &&
                is_string($check->var->name) && !isset($locals[$check->var->name]) &&
                $guard->cond instanceof E\Variable && $guard->cond->name===$check->var->name,
                $loop,'invalid enabled guard');
            $strings = array_filter($params,static fn($arg)=>$arg instanceof S\String_ ||
                $arg->hasAttribute('pageConcat') || $arg->hasAttribute('pageString'));
            must(count($strings)===1,$loop,'expected one enabled selector');
            $key = array_key_first($strings);
            $this->locatorRead($check->expr,$handle->var->name,$key,'isEnabled',$check);
            $query=$params[$key];
            must(!$query instanceof S\String_ || $query->value!=='',$loop,'empty enabled selector');
            $predicate='browser.sample_enabled(&page, '.$this->pollString($query).').await.expect("checking enabled state").unwrap_or(false)';
        } elseif ($observe) {
            $check=$assign->expr ?? null;
            must($assign instanceof T\Expression && $check instanceof E\Assign &&
                $check->var instanceof E\Variable && is_string($check->var->name) && !isset($locals[$check->var->name]) &&
                (!$initial || $initial->var->name===$check->var->name),$loop,'expected page text observation');
            if ($this->onField($check->expr,$field,'script')) {
                $read=$this->boundCall($check->expr,$class,$params);
                $rawScript=argsOf($read,1)[0];
            } elseif (called($check->expr,['trim'])) {
                [$cast]=argsOf($check->expr,1);
                must($cast instanceof E\Cast\String_ && $this->onField($cast->expr,$field,'text'),
                    $check,'expected trimmed page text');
                $query=$this->boundCall($cast->expr,$class,$params);
                [$selector]=argsOf($query,1);
                $query->name=new Identifier('locator');
                $read=new E\MethodCall($query,'textContent',[],['locatorChain'=>[$query],
                    'pageCast'=>'string','trimText'=>true]);
            } elseif ($check->expr instanceof E\Cast\String_ && $this->onField($check->expr->expr,$field,'script')) {
                $read=$this->boundCall($check->expr->expr,$class,$params);
                $read->setAttribute('pageCast','string');
            } else {
                must($check->expr instanceof E\MethodCall && $check->expr->var instanceof E\Variable &&
                    $check->expr->var->name==='this' && $check->expr->name instanceof Identifier,
                    $loop,'expected page text observation');
                $read=$this->read([$classes,$field],$this->boundCall($check->expr,$class,$params),$class);
            }
            if ($guard->cond instanceof E\BinaryOp\BooleanAnd) {
                [$expected,$contains]=$this->inputComparison($guard->cond,$check->var,$classes,$class,$params);
            } else {
                $contains=called($guard->cond,['str_contains']);
                must($contains || $guard->cond instanceof E\BinaryOp\Identical,$guard,'expected observed text comparison');
                [$actual,$expected]=$contains ? argsOf($guard->cond,2) : [$guard->cond->left,$guard->cond->right];
                must($actual instanceof E\Variable && $actual->name===$check->var->name,$guard,'different observed value');
                $expected=$this->literal($expected,$class,$params);
            }
            if (isset($rawScript)) {
                must(!$contains && $expected instanceof S\String_ && $loop instanceof T\Do_ &&
                    (!$initial || $initial->expr instanceof E\ConstFetch),$guard,'expected strict script observation');
                $predicate='browser_script(&page, '.$this->pollString($rawScript).'.to_owned()).await? == text('.
                    quoteRs($expected->value).')';
            } elseif ($initial && $initial->expr instanceof S\Int_) {
                must(!$contains && $expected instanceof S\Int_ && $check->expr instanceof E\MethodCall &&
                    (string)$read->name==='count',$guard,'expected integer count observation');
                $observedCount=$this->countProbe($check->expr,$classes,$field,$class,$params,true);
                $predicate='_observed_count == Some('.$expected->value.')';
            } else {
                must(in_array((string)$read->name,['innerText','inputValue','textContent','script'],true),
                    $read,'expected text observation');
                $predicate=[$read,$expected,$contains];
            }
            $params[$check->var->name]=true;
        } elseif ($guard->cond instanceof E\BinaryOp\Identical && $this->onField($guard->cond->left,$field,'script')) {
            $script=$this->boundCall($guard->cond->left,$class,$params);
            [$source]=argsOf($script,1);
            $expected=$this->literal($guard->cond->right,$class,$params);
            $predicate='browser_script(&page, '.$this->pollString($source).'.to_owned()).await? == text('.
                $this->pollString($expected).')';
        } elseif (($guard->cond instanceof E\BinaryOp\Identical ||
            ($guard->cond instanceof E\BinaryOp\NotIdentical && $guard->cond->right instanceof S\String_)) &&
            $guard->cond->left instanceof E\MethodCall && $guard->cond->left->var instanceof E\Variable &&
            $guard->cond->left->var->name==='this' && $guard->cond->left->name instanceof Identifier &&
            !($expected=$this->literal($guard->cond->right,$class,$params)) instanceof S\Int_ &&
            !$expected->hasAttribute('countTarget') && $expected->getAttribute('numericBinding')!=='int') {
            $read=$this->read([$classes,$field],$this->boundCall($guard->cond->left,$class,$params),$class);
            must(in_array((string)$read->name,['innerText','inputValue','textContent','script'],true),
                $read,'expected inline text observation');
            $predicate=[$read,$expected,false,$guard->cond instanceof E\BinaryOp\NotIdentical];
        } else {
            $predicate=$this->nestedSnapshot($guard->cond,$classes,$field,$class,$params) ??
                $this->condition($guard->cond,$classes,$field,$class,$params,pending:'false');
        }
        $error = $final instanceof T\Expression && $final->expr instanceof E\Throw_ ? $final->expr->expr : null;
        must($error instanceof E\New_ && $error->class instanceof Name &&
            $this->name($error->class)==='RuntimeException',$final,'expected wait timeout');
        [$message] = argsOf($error,1);
        $diagnosis=null;
        $budget = $set->expr->right;
        if (isset($observedCount)) {
            $parts=[];
            while ($message instanceof E\BinaryOp\Concat) {
                $part=$message->right;
                $message=$message->left;
                if ($part instanceof E\Variable && $part->name===$initial->var->name) {
                    $parts[]='_observed_count.map_or_else(|| "unconfirmed".to_owned(), |n| n.to_string())';
                } else {
                    $value=$this->literal($part,$class,$params);
                    must($value instanceof S\String_ || $value instanceof S\Int_,$part,'expected count diagnostic');
                    $parts[]=quoteRs((string)$value->value).'.to_owned()';
                }
            }
            must($message instanceof S\String_ && $parts,$final,'expected count timeout');
            $diagnosis=[$message->value,'['.implode(', ',array_reverse($parts)).'].concat()'];
        } elseif (!$enabled && called($message,['sprintf'])) {
            $args=argsOf($message,count($message->args));
            must(($args[0] ?? null) instanceof S\String_,$message,'expected timeout format');
            if (!$observe) {
                $diagnosis=$this->containsFailure($guard->cond,$args,$classes,$field,$class,$params);
            }
            foreach ($args as $part) {
                if (isset($rawScript) && called($part,['var_export'])) {
                    [$variable,$asString]=argsOf($part,2);
                    must($variable instanceof E\Variable && $variable->name===$check->var->name &&
                        $asString instanceof E\ConstFetch && strtolower((string)$asString->name)==='true',
                        $part,'expected diagnostic for last script value');
                    continue;
                }
                if (is_array($predicate) && called($part,['ucfirst'])) {
                    [$part]=argsOf($part,1);
                }
                if (is_array($predicate) && $predicate[0]->hasAttribute('snapshotProbe') &&
                    called($part,['str_replace'])) {
                    [$from,$to,$detail]=argsOf($part,3);
                    must(!isset($failureRead) && $from instanceof S\String_ && $from->value!=='' &&
                        $to instanceof S\String_ && $detail instanceof E\MethodCall &&
                        $detail->var instanceof E\Variable && $detail->var->name==='this' &&
                        $detail->name instanceof Identifier,$part,'expected snapshot diagnostic');
                    $bound=$this->boundCall($detail,$class,$params);
                    $bound->setAttribute('nestedSnapshot',true);
                    $detailRead=$this->read([$classes,$field],$bound,$class);
                    $snapshot=$detailRead->getAttribute('snapshotProbe');
                    must($snapshot && $snapshot[3]===null,$part,'expected text diagnostic');
                    $failureRead=[$detailRead,$from->value,$to->value];
                    continue;
                }
                if (called($part,['mb_substr'])) {
                    [$excerpt,$offset,$length]=argsOf($part,3);
                    must(called($excerpt,['trim']) && $offset instanceof S\Int_ && $offset->value===0,
                        $part,'expected screen excerpt');
                    [$cast]=argsOf($excerpt,1);
                    $size=$this->literal($length,$class,$params);
                    must($cast instanceof E\Cast\String_ && $this->onField($cast->expr,$field,'script') &&
                        lit(argsOf($cast->expr,1)[0])==='document.body.innerText' && $size instanceof S\Int_ &&
                        $size->value>0 && $size->value<=4096,$part,'unsupported screen excerpt');
                    continue;
                }
                if ($part instanceof E\Cast\String_) $part=$part->expr;
                if ($part instanceof E\MethodCall && $part->name instanceof Identifier) {
                    if (is_array($predicate) && ($observe || isset($guard->cond->left)) && fingerprint($part)===fingerprint($observe ? $check->expr : $guard->cond->left)) continue;
                    if ((string)$part->name==='url' && !$part->args && $part->var instanceof E\MethodCall) {
                        $this->handle($classes,$field,$part->var);
                    } else {
                        must($part->var instanceof E\Variable && $part->var->name==='this',$part,'unsupported timeout read');
                        try {
                            $check=$this->read([$classes,$field],$this->boundCall($part,$class,$params),$class);
                            $url=$this->onField($check,$field,'script') && $check->getAttribute('pageCast')==='string' &&
                                (lit(argsOf($check,1)[0])==='location.href' ||
                                (new PhpParser\NodeFinder)->findFirst($guard->cond,static fn($node)=>
                                    $node instanceof E\MethodCall && fingerprint($node)===fingerprint($part)));
                            must($url || $check->hasAttribute('firstNumber') || $check->getAttribute('digitCount') || (in_array((string)$check->name,['innerText','count'],true) &&
                                !$check->hasAttribute('readWait')),$part,'unsupported timeout read');
                        } catch (DomainException) {
                            // A pure string helper (for example a route) is
                            // also safe inside the timeout diagnostic.
                            $route=$this->literal($part,$class,$params);
                            must($route instanceof S\String_ || $route->hasAttribute('pageConcat') ||
                                $route->hasAttribute('pageString'),$part,'unsupported diagnostic helper');
                        }
                    }
                } else $this->diagnostic($part,$params,$class,$classes,$field);
            }
        } elseif ($enabled && called($message,['sprintf'])) {
            [$format,$selector,$seconds] = argsOf($message,3);
            must($format instanceof S\String_ && $selector instanceof E\Variable && $selector->name===$key &&
                $seconds instanceof E\Variable && $budget instanceof E\Variable && $seconds->name===$budget->name,
                $final,'unexpected enabled timeout arguments');
            $detail=$this->waitFailure($final,$class,$params);
            $diagnosis=['',$this->pollString($detail).'.to_owned()'];
        } elseif ($message instanceof S\InterpolatedString && !$enabled &&
            $guard->cond instanceof E\BinaryOp\Identical && $guard->cond->left instanceof E\MethodCall) {
            // Re-read the counter only if the outer deadline expires.
            $parts=[];
            foreach ($message->parts as $part) {
                if ($part instanceof PhpParser\Node\InterpolatedStringPart) {
                    $parts[]=quoteRs($part->value).'.to_owned()';
                } elseif ($part instanceof E\MethodCall && fingerprint($part)===fingerprint($guard->cond->left)) {
                    $parts[]='('.$this->countProbe($part,$classes,$field,$class,$params).').to_string()';
                } else {
                    must($part instanceof E\Variable,$part,'unsupported timeout interpolation');
                    $value=$this->literal($part,$class,$params);
                    must($value instanceof S\Int_ || $value instanceof S\String_,$part,'expected literal diagnostic value');
                    $parts[]=quoteRs((string)$value->value).'.to_owned()';
                }
            }
            $diagnosis=['','['.implode(', ',$parts).'].concat()'];
        } elseif (!$enabled && $message instanceof E\BinaryOp\Concat && $message->right instanceof E\MethodCall &&
            $message->left instanceof E\BinaryOp\Concat && $message->left->right instanceof S\String_ &&
            $message->left->left instanceof E\BinaryOp\Concat && $message->left->left->left instanceof S\String_ &&
            $message->left->left->right instanceof E\MethodCall) {
            $path=$this->parsedPath($message->left->left->right,$classes,$field,$class);
            $screen=$this->screenDiagnosis($message->right,$classes,$field,$class);
            $diagnosis=[$message->left->left->left->value,'format!("{}{}{}", '.$path.', '.
                quoteRs($message->left->right->value).', '.$screen.')'];
        } elseif ($message instanceof E\BinaryOp\Concat && $message->left instanceof S\String_ &&
            $message->right instanceof E\MethodCall && !$enabled) {
            $diagnosis=[$message->left->value,$this->screenDiagnosis($message->right,$classes,$field,$class)];
        } else {
            $failureScript=$this->failureScript($final,[$classes,$field],$class,$params);
            if ($failureScript===null) $this->diagnostic($message,$params,$class,$classes,$field);
        }
        [$interval] = argsOf($wait->expr,1);
        $timeout = $this->literal($budget,$class,$params);
        foreach ([$timeout,$interval] as $duration) {
            must(($duration instanceof S\Int_ || $duration instanceof S\Float_) &&
                $duration->value>=0.001 && $duration->value<=3600,$loop,'unsupported wait duration');
        }
        $action = clone $wait->expr;
        if (isset($observedCount)) $action->setAttribute('observedCount',$observedCount);
        if (isset($failureScript)) $action->setAttribute('failureScript',$failureScript);
        if (isset($failureRead)) $action->setAttribute('failureRead',$failureRead);
        if ($diagnosis) $action->setAttribute('screenDiagnosis',$diagnosis);
        $action->setAttribute('guardedWait',[$predicate,(int)round($timeout->value*1000),
            (int)round($interval->value*1000),$loop instanceof T\Do_]);
        return $action;
    }

    // A diagnostic read belongs inside the failure branch. Resolve its
    // helper statically and retain only a single literal page script.
    private function failureScript(T\Expression $branch, array $object, T\Class_ $class, array $params): ?string
    {
        $error=$branch->expr->expr;
        if (!$error instanceof E\New_ || !$error->class instanceof Name ||
            $this->name($error->class)!=='RuntimeException') return null;
        [$message]=argsOf($error,1);
        if (!$message instanceof E\BinaryOp\Concat) return null;
        $stack=[$message];
        $script=null;
        while ($stack) {
            $part=array_pop($stack);
            if ($part instanceof E\BinaryOp\Concat) {
                array_push($stack,$part->right,$part->left);
            } elseif ($part instanceof E\MethodCall && $part->var instanceof E\Variable &&
                $part->var->name==='this' && $part->name instanceof Identifier && !$part->args) {
                $read=$this->read($object,$part,$class);
                must($script===null && $this->onField($read,$object[1],'script') &&
                    $read->getAttribute('pageCast')==='string' && !$read->hasAttribute('requiredScript'),
                    $part,'expected diagnostic script');
                $script=lit(argsOf($read,1)[0]);
            } else $this->diagnostic($part,$params,$class,$object[0],$object[1]);
        }
        return $script;
    }

    private function diagnostic(E $value, array $params, ?T\Class_ $class=null, array $classes=[], string $field=''): void
    {
        if (called($value,['count'])) {
            [$list]=argsOf($value,1);
            must($list instanceof E\Variable && is_string($list->name) &&
                ($params[$list->name] ?? null)==='cellList',$value,'unexpected count in diagnostic');
            return;
        }
        if ($value instanceof E\BinaryOp\Concat) {
            $this->diagnostic($value->left,$params,$class,$classes,$field);
            $this->diagnostic($value->right,$params,$class,$classes,$field);
            return;
        }
        if ($class && $value instanceof E\ClassConstFetch) {
            $value=$this->literal($value,$class,$params);
        }
        if ($classes && $value instanceof E\Cast\String_ && $value->expr instanceof E\MethodCall &&
            $value->expr->name instanceof Identifier && (string)$value->expr->name==='url' &&
            !$value->expr->args && $value->expr->var instanceof E\MethodCall) {
            $this->handle($classes,$field,$value->expr->var);
            return;
        }
        must($value instanceof S\String_ || ($value instanceof E\Variable &&
            is_string($value->name) && isset($params[$value->name])),$value,'unsupported timeout message');
    }

    private function polling(array $body, array $classes, string $field, array $params): array
    {
        [$init,$loop,$final] = $body;
        $gone = $loop instanceof T\Do_;
        $set = $init->expr ?? null;
        if ($gone) {
            $guard = $loop->stmts[0] ?? null;
            must(count($loop->stmts)===2 && $guard instanceof T\If_ && !$guard->else && !$guard->elseifs &&
                count($guard->stmts)===1,$loop,'unsupported disappearance guard');
            $return = $guard->stmts[0];
            $wait = $loop->stmts[1];
            $test = $guard->cond;
            $limit = $loop->cond;
        } else {
            must(count($loop->stmts)===1 && $loop->cond instanceof E\BinaryOp\BooleanAnd,
                $loop,'unsupported wait condition');
            $return = $body[3];
            $wait = $loop->stmts[0];
            $test = $loop->cond->right;
            $limit = $loop->cond->left;
        }
        must($init instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\BinaryOp\Plus && $this->clock($set->expr->left) &&
            $limit instanceof E\BinaryOp\Smaller && $this->clock($limit->left) &&
            $limit->right instanceof E\Variable && $limit->right->name===$set->var->name,
            $loop,'unsupported wait deadline');
        $timeout = $set->expr->right;
        if ($timeout instanceof E\Variable && is_string($timeout->name)) $timeout = $params[$timeout->name] ?? null;
        must($test instanceof E\BooleanNot && $test->expr instanceof E\MethodCall,$loop,'unsupported wait condition');
        $probe = $test->expr;
        $this->firstVisible($classes,$field,$probe);
        [$target] = argsOf($probe,1);
        must($wait instanceof T\Expression && $this->onField($wait->expr,$field,'wait') &&
            $return instanceof T\Return_ && $return->expr instanceof E\Variable &&
            $return->expr->name==='this' && $target instanceof E\Variable && is_string($target->name) &&
            isset($params[$target->name]) && $final instanceof T\Expression,$loop,'unsupported wait body');
        [$interval] = argsOf($wait->expr,1);
        if ($gone) {
            $error = $final->expr instanceof E\Throw_ ? $final->expr->expr : null;
            must($error instanceof E\New_ && $error->class instanceof Name &&
                $this->name($error->class)==='RuntimeException',$final,'expected timeout exception');
            [$message] = argsOf($error,1);
            if (!$message instanceof S\String_) {
                must(called($message,['sprintf']),$final,'unsupported timeout message');
                [$format,$key,$budget] = argsOf($message,3);
                must($format instanceof S\String_ && $key instanceof E\Variable && $key->name===$target->name &&
                    $budget instanceof E\Variable && $set->expr->right instanceof E\Variable &&
                    $budget->name===$set->expr->right->name,$final,'unsupported timeout arguments');
            }
            $final = new T\Expression(new E\MethodCall($wait->expr->var,'assertMissing',[new PhpParser\Node\Arg($target)]));
        } else {
            must($this->onField($final->expr,$field,'assertVisible'),$loop,'unsupported wait body');
            [$key] = argsOf($final->expr,1);
            must($key instanceof E\Variable && $key->name===$target->name,$loop,'different wait selector');
        }
        foreach ([$timeout,$interval] as $duration) {
            must(($duration instanceof S\Int_ || $duration instanceof S\Float_) &&
                $duration->value>=0.001 && $duration->value<=3600,$loop,'unsupported wait duration');
        }
        $final = clone $final;
        $final->expr = clone $final->expr;
        $final->expr->setAttribute('visibilityPoll',[(int)round($timeout->value*1000),(int)round($interval->value*1000)]);
        return [$final,$return];
    }

    private function actionBlock(array $statements, array $object, T\Class_ $class, array $params, int $depth): array
    {
        $actions=[];
        foreach ($statements as $stmt) {
            $invoke=$stmt->expr ?? null;
            must($stmt instanceof T\Expression && $invoke instanceof E\MethodCall &&
                $invoke->name instanceof Identifier,$stmt,'expected simple page action');
            $action=$this->boundCall($invoke,$class,$params);
            if ($invoke->var instanceof E\Variable && $invoke->var->name==='this') {
                array_push($actions,...$this->expand($object,[$action],false,$depth+1,$class));
            } else {
                must(in_array((string)$invoke->name,['click','assertVisible','assertMissing','fill'],true) &&
                    $this->onField($invoke,$object[1],(string)$invoke->name),$stmt,'unsupported conditional receiver');
                $actions[]=$action;
            }
        }
        return $actions;
    }

    public function expand(array $object, array $chain, bool $assigned, int $depth=0, ?T\Class_ $caller=null, ?array &$destination=null): array
    {
        [$classes,$field] = $object;
        if (!$this->dispatch) {
            // Page ASTs are shared by all cases in the batch.
            $scope=clone $this;
            // A mutable path belongs to this fluent chain only. Unresolved
            // reads in later chains stay in review instead of reusing it.
            $classes=array_map(static fn($type)=>clone $type,$classes);
            $object[0]=$classes;
            $scope->dispatch=$classes;
            return $scope->expand($object,$chain,$assigned,$depth,$caller,$destination);
        }
        $output = [];
        foreach ($chain as $index=>$call) {
            must($depth<12 && $call instanceof E\MethodCall && $call->name instanceof Identifier,
                $call,'unsupported or recursive page method');
            $method = null;
            $scope = $caller?->getMethod((string)$call->name)?->isPrivate() ? [$caller] : $classes;
            if ($call->getAttribute('parentDispatch')) {
                $position=array_search($caller,array_values($classes),true);
                must($position!==false,$call,'unknown parent scope');
                $scope=array_slice($classes,$position+1);
            }
            foreach ($scope as $class) {
                $method = $class->getMethod((string)$call->name);
                if ($method) break;
            }
            must($method && !$method->isStatic() && !$method->byRef && !$method->isAbstract() &&
                ($method->isPublic() || ($depth && $caller && ($method->isProtected() || $class===$caller))) &&
                !str_starts_with((string)$method->name,'__'),$call,'unsupported page method '.$call->name);
            $params = $this->callParameters($method,$call,$class);
            if ($bindings=$call->getAttribute('pageBindings')) {
                $bind=clone $call;
                $bind->setAttribute('bindStrings',$bindings);
                $output[]=$bind;
            }
            // Match expressions in nested arguments are evaluated once
            // before the callee opens its menu or starts a polling loop.
            foreach ($params as $key=>$arg) {
                $params[$key]=$this->bindLabel($arg,$call,$output);
            }
            if (!$depth && $assigned && $index===array_key_last($chain) && $this->dialogRead($object,$call)) {
                [$start,$guard,$finish]=$method->stmts;
                $open=$start->expr;
                must($open->var instanceof E\Variable && $open->var->name==='this' &&
                    !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
                    $guard->cond instanceof E\BooleanNot && $guard->cond->expr instanceof E\MethodCall,
                    $guard,'expected dialog visibility guard');
                $this->scriptTimeout($guard->stmts[0],$params);
                array_push($output,...$this->expand($object,[$this->boundCall($open,$class,$params)],false,1,$class));
                $guardStep=clone $call;
                $guardStep->setAttribute('throwIf',[$this->condition($guard->cond,$classes,$field,$class,$params),
                    $guard->getStartLine()]);
                $output[]=$guardStep;
                [$text]=argsOf($finish->expr,1);
                must($text instanceof E\MethodCall && $text->var instanceof E\Variable &&
                    $text->var->name==='this',$finish,'expected dialog text read');
                $read=$this->read($object,$this->boundCall($text,$class,$params),$class);
                must((string)$read->name==='innerText' && !$read->hasAttribute('splitScript'),
                    $finish,'expected dialog inner text');
                $read->setAttribute('trimText',true);
                $end=clone $call;
                $end->setAttribute('dialogResult',$read);
                $output[]=$end;
                continue;
            }
            if ((string)$method->name==='assertKpi' && $class->getMethod('kpiAmount')) {
                $output[]=$this->kpiPoll($class,$method,$field,$params,$call);
                continue;
            }
            if ((string)$method->name==='assertFooterAmount' && $class->getMethod('footerAmount')) {
                $output[]=$this->amountPoll($class,$method,$field,$params,$call);
                continue;
            }
            $body = array_values(array_filter($method->stmts,static fn($s)=>!$s instanceof T\Nop));
            $body=$this->optionBranch($body,$params);
            if (count($body)===3 && $body[1] instanceof T\Do_ && $method->returnType instanceof Identifier &&
                (string)$method->returnType==='bool' && $body[2] instanceof T\Return_ && $body[2]->expr instanceof E\ConstFetch) {
                must(!$assigned && $index===array_key_last($chain),$call,'expected standalone optional probe');
                $read=$this->optionalVisibility($body,$classes,$field,$class,$params);
                $read->setAttribute('discardVisibility',$read->getAttribute('optionalVisibility'));
                $output[]=$read;
                continue;
            }
            if (count($body)===4 && $body[0] instanceof T\If_ && $body[2] instanceof T\While_ && $body[3] instanceof T\If_) {
                must(!$assigned && $index===array_key_last($chain) && (string)$method->returnType==='void',
                    $call,'expected standalone dismissal');
                $output[]=$this->dismissLoop($body,$classes,$field,$class,$params);
                continue;
            }
            if (count($body)===5 && $body[3] instanceof T\Foreach_ && called($body[3]->expr,['range'])) {
                array_push($output,...$this->fillLocatorRange($body,$object,$class,$params,$depth));
                continue;
            }
            if (count($body)===4 && $body[2] instanceof T\For_) {
                $steps=$body[1] instanceof T\If_
                    ? $this->indexedRows($body,$object,$class,$params,$depth)
                    : $this->openRetry($body,$object,$class,$params,$depth);
                array_push($output,...$steps);
                continue;
            }
            if (count($body)===3 && $body[1] instanceof T\For_) {
                $retry=($body[1]->stmts[0] ?? null) instanceof T\If_
                    ? $this->openRetry($body,$object,$class,$params,$depth)
                    : $this->selectRetry($body,$object,$class,$params,$depth);
                array_push($output,...$retry);
                continue;
            }
            if (count($body)===3 && $body[0] instanceof T\If_ && ($body[1]->expr ?? null) instanceof E\Assign &&
                $body[1]->expr->expr instanceof E\Cast\String_) {
                $output[]=$this->scriptGuard($body,$classes,$field,$class,$params);
                continue;
            }
            if (count($body)>=2 && end($body) instanceof T\Do_ &&
                (end($body)->stmts[0]->expr->expr ?? null) instanceof E\Cast\Int_) {
                must(!$assigned && $index===array_key_last($chain) && (string)$method->returnType==='void',
                    $call,'expected standalone void counter loop');
                $probe=clone $call;
                $probe->setAttribute('zeroLoop',$this->scriptLoop($body,$field,$class,$params,true));
                $output[]=$probe;
                continue;
            }
            if (count($body)===5 && $body[2] instanceof T\Do_ && count($body[2]->stmts)===3 &&
                ($body[2]->stmts[0]->cond ?? null) instanceof E\Cast\Bool_) {
                $output[]=$this->servicedProbe($body,$field,$class,$params,false);
                continue;
            }
            // A queue-backed transition advances the fixture only after a
            // missed URL check. Expand its real return after the wait.
            if (count($body)===4 && $body[1] instanceof T\Do_ && count($body[1]->stmts)===3 &&
                $body[1]->stmts[0] instanceof T\If_ && called($body[1]->stmts[0]->cond,['str_contains']) &&
                $body[2] instanceof T\Expression && $this->onField($body[2]->expr,$field,'screenshot')) {
                $loop=clone $body[1];
                [$guard,$task,$wait]=$loop->stmts;
                $success=$guard->stmts[0] ?? null;
                must(count($guard->stmts)===1 && $success instanceof T\Return_ &&
                    $success->expr instanceof E\MethodCall,$guard,'expected page after fixture poll');
                $guard=clone $guard;
                $guard->stmts=[new T\Return_(new E\Variable('this'))];
                $loop->stmts=[$guard,$wait];
                $probe=$this->guardedWait([$body[0],$loop,$body[3]],$classes,$field,$class,$params);
                $probe->setAttribute('onMiss',$this->fixtureStep($task));
                $probe->setAttribute('timeoutCapture',$this->boundCall($body[2]->expr,$class,$params));
                $output[]=$probe;
                $body=[$success];
            }
            $capture=null;
            if (count($body)>=4 && $body[count($body)-3] instanceof T\Do_ &&
                ($body[count($body)-3]->stmts[0]->expr->expr ?? null) instanceof E\Cast\Bool_ &&
                $body[count($body)-2] instanceof T\Expression && $this->onField($body[count($body)-2]->expr,$field,'screenshot')) {
                $capture=$this->boundCall(array_splice($body,-2,1)[0]->expr,$class,$params);
            }
            if (count($body)>=3 && ($body[count($body)-2] instanceof T\While_ || $body[count($body)-2] instanceof T\Do_) &&
                ($body[count($body)-2]->stmts[0]->expr->expr ?? null) instanceof E\Cast\Bool_ &&
                $this->onField($body[count($body)-2]->stmts[0]->expr->expr->expr,$field,'script')) {
                // Run setup actions once, before starting the deadline.
                while (count($body)>3) {
                    $stmt=array_shift($body);
                    must($stmt instanceof T\Expression,$stmt,'unexpected probe setup');
                    $expr=$stmt->expr;
                    if ($expr instanceof E\Assign && $expr->var instanceof E\Variable &&
                        is_string($expr->var->name) && $expr->var->name!=='this' && !isset($params[$expr->var->name])) {
                        $local=$this->literal($expr->expr,$class,$params);
                        must(!$local->hasAttribute('pageModelRead'),$expr,'unsupported lazy probe binding');
                        $params[$expr->var->name]=$local;
                    } elseif ($expr instanceof E\MethodCall && $expr->var instanceof E\Variable && $expr->var->name==='this') {
                        $first=$this->boundCall($expr,$class,$params);
                        array_push($output,...$this->expand($object,[$first],false,$depth+1,$class));
                    } else {
                        must($this->onField($expr,$field,'click'),$stmt,'unexpected probe setup');
                        $output[]=$this->boundCall($expr,$class,$params);
                    }
                }
                $probe=clone $call;
                must(end($body) instanceof T\Expression,$call,'expected fluent script timeout');
                $probe->setAttribute('scriptLoop',$this->scriptLoop($body,$field,$class,$params));
                if ($capture) $probe->setAttribute('timeoutCapture',$capture);
                $output[]=$probe;
                continue;
            }
            if (in_array(count($body),[4,5],true) && $body[count($body)-3] instanceof T\While_ &&
                $body[count($body)-2] instanceof T\Expression &&
                $this->onField($body[count($body)-2]->expr,$field,'screenshot') &&
                count($body[count($body)-3]->stmts)===2) {
                if (count($body)===5) {
                    $first=array_shift($body);
                    must($first instanceof T\Expression && $first->expr instanceof E\MethodCall &&
                        $first->expr->var instanceof E\Variable && $first->expr->var->name==='this',
                        $first,'expected action before capture wait');
                    $setup=$this->boundCall($first->expr,$class,$params);
                    array_push($output,...$this->expand($object,[$setup],false,$depth+1,$class));
                }
                $step=$this->guardedWait([$body[0],$body[1],$body[3]],$classes,$field,$class,$params);
                $step->setAttribute('timeoutCapture',$this->boundCall($body[2]->expr,$class,$params));
                $output[]=$step;
                continue;
            }
            if (count($body)===6 && $body[4] instanceof T\While_ && $body[0] instanceof T\Expression &&
                ($set=$body[0]->expr) instanceof E\Assign && $set->var instanceof E\Variable &&
                is_string($set->var->name) && $set->var->name!=='this' && !isset($params[$set->var->name]) &&
                $body[1] instanceof T\Expression && $body[1]->expr instanceof E\MethodCall &&
                $body[1]->expr->var instanceof E\Variable && $body[1]->expr->var->name==='this') {
                $params[$set->var->name]=$this->literal($set->expr,$class,$params);
                $first=$this->boundCall($body[1]->expr,$class,$params);
                array_push($output,...$this->expand($object,[$first],false,$depth+1,$class));
                $body=array_slice($body,2);
            }
            if (count($body)===4 && $body[2] instanceof T\While_ && $body[3] instanceof T\Expression &&
                $body[3]->expr instanceof E\Throw_ && ($body[0]->expr->expr ?? null) instanceof E\BinaryOp\Plus) {
                $output[]=$this->guardedWait($body,$classes,$field,$class,$params);
                continue;
            }
            if (count($body)===4 && $body[2] instanceof T\While_ && count($body[2]->stmts)===3 &&
                $body[2]->stmts[1] instanceof T\Foreach_) {
                $output[]=$this->tableWait($body,$classes,$field,$class,$params);
                continue;
            }
            if (count($body)===4 && $body[1] instanceof T\While_ && count($body[1]->stmts)===4) {
                $output[]=$this->rejectionWait($body,$object,$class,$params);
                continue;
            }
            if (count($body)===4 && $body[1] instanceof T\While_ && count($body[1]->stmts)===3) {
                $output[]=$this->competingWait($body,$classes,$field,$class,$params);
                continue;
            }
            if (count($body)===5 && $body[3] instanceof T\Do_ && $body[0] instanceof T\Expression &&
                ($set=$body[0]->expr) instanceof E\Assign && called($set->expr,['json_encode'])) {
                must($set->var instanceof E\Variable && is_string($set->var->name) && $set->var->name!=='this' &&
                    !isset($params[$set->var->name]),$set,'invalid selector local');
                $params[$set->var->name]=$this->literal($set->expr,$class,$params);
                array_shift($body);
                $output[]=$this->guardedWait($body,$classes,$field,$class,$params);
                continue;
            }
            if (count($body)===5 && $body[3] instanceof T\Do_ &&
                ($body[2]->expr ?? null) instanceof E\Assign && called($body[2]->expr->expr,['json_encode'])) {
                array_push($output,...$this->actionBlock([$body[0]],$object,$class,$params,$depth));
                $this->encodedArgument($body[2],$class,$params);
                $output[]=$this->guardedWait([$body[1],$body[3],$body[4]],$classes,$field,$class,$params);
                continue;
            }
            if (count($body)===5 && $body[3] instanceof T\Do_) {
                $output[]=$this->inputWait($body,$classes,$field,$class,$params);
                continue;
            }
            if (count($body)===4 && $body[2] instanceof T\Do_ && $body[0] instanceof T\Expression &&
                $this->onField($body[0]->expr,$field,'click')) {
                $output[]=$this->boundCall(array_shift($body)->expr,$class,$params);
            }
            if (count($body)===3 && $body[0] instanceof T\Expression && $body[1] instanceof T\While_ &&
                $body[1]->cond instanceof E\BinaryOp\BooleanAnd && $body[2] instanceof T\Return_) {
                $output[]=$this->softWait($body[0],$body[1],$classes,$field,$class,$params);
                $body=[$body[2]];
            }
            if (count($body)===3 && $body[1] instanceof T\While_ && $body[2] instanceof T\Return_) {
                $output[]=$this->changeWait($body,$object,$class,$params);
                continue;
            }
            if ((count($body)===3 && $body[1] instanceof T\Do_ && count($body[1]->stmts)===2 && $body[1]->stmts[0] instanceof T\If_ &&
                (called($body[1]->stmts[0]->cond,["str_contains"]) || $body[1]->stmts[0]->cond instanceof E\BinaryOp\Identical ||
                $body[1]->stmts[0]->cond instanceof E\BinaryOp\NotIdentical ||
                ($body[1]->stmts[0]->cond instanceof E\BooleanNot &&
                    $body[1]->stmts[0]->cond->expr instanceof E\MethodCall &&
                    count($body[1]->stmts[0]->cond->expr->args)===2) ||
                $body[1]->stmts[0]->cond instanceof E\BinaryOp\GreaterOrEqual ||
                $body[1]->stmts[0]->cond instanceof E\BinaryOp\Greater)) ||
                (count($body)===3 && $body[1] instanceof T\While_) ||
                (count($body)===4 && $body[2] instanceof T\Do_)) {
                if (count($body)===4 && $body[0] instanceof T\Expression && $body[0]->expr instanceof E\MethodCall &&
                    $body[0]->expr->var instanceof E\Variable && $body[0]->expr->var->name==='this') {
                    $first=$this->boundCall(array_shift($body)->expr,$class,$params);
                    array_push($output,...$this->expand($object,[$first],false,$depth+1,$class));
                }
                $output[] = $this->guardedWait($body,$classes,$field,$class,$params);
                continue;
            }
            if (count($body)===3 && $body[1] instanceof T\Do_ && count($body[1]->stmts)===3 &&
                ($body[1]->stmts[0]->expr->expr ?? null) instanceof E\Cast\String_) {
                array_push($output,...$this->urlWait($body,$object,$class,$params,$depth));
                continue;
            }
            if ((count($body)===4 && $body[1] instanceof T\While_ && $body[2] instanceof T\Expression &&
                $this->onField($body[2]->expr,$field,'assertVisible')) || (count($body)===3 && $body[1] instanceof T\Do_)) {
                $body = $this->polling($body,$classes,$field,$params);
            }
            $fluent = false;
            $early = null;
            $consumed = null;
            foreach ($body as $i=>$stmt) {
                if ($stmt instanceof T\Foreach_) {
                    $list=$this->literal($stmt->expr,$class,$params);
                    $item=$stmt->valueVar;
                    must($list instanceof E\Array_ && !$stmt->byRef && !$stmt->keyVar &&
                        $item instanceof E\Variable && is_string($item->name) && $item->name!=='this' &&
                        !isset($params[$item->name]),$stmt,'expected a page list and fresh iteration variable');
                    foreach ($list->items as $entry) {
                        must($entry && !$entry->key && !$entry->byRef && !$entry->unpack &&
                            ($entry->value instanceof S\String_ || ($entry->value->hasAttribute('pageString') &&
                                !$entry->value->hasAttribute('pageModel'))),$stmt,'expected a page string list');
                        $params[$item->name]=$entry->value;
                        $actions=$stmt->stmts;
                        $scope=$params;
                        if (($local=$actions[0]->expr ?? null) instanceof E\Assign) {
                            must($actions[0] instanceof T\Expression && $local->var instanceof E\Variable &&
                                is_string($local->var->name) && $local->var->name!=='this' &&
                                !isset($scope[$local->var->name]),$stmt,'expected fresh selector local');
                            $selector=$this->literal($local->expr,$class,$scope);
                            must($selector instanceof S\String_,$local,'expected fixed row selector');
                            $scope[$local->var->name]=$selector;
                            array_shift($actions);
                        }
                        array_push($output,...$this->actionBlock($actions,$object,$class,$scope,$depth));
                    }
                    continue;
                }
                if ($stmt instanceof T\If_ && $stmt->else && !$stmt->elseifs &&
                    $stmt->cond instanceof E\BinaryOp\Identical && $stmt->cond->left instanceof E\Variable &&
                    $stmt->cond->right instanceof E\ConstFetch && strtolower((string)$stmt->cond->right->name)==='null') {
                    $arg=$this->literal($stmt->cond->left,$class,$params);
                    $null=$arg instanceof E\ConstFetch && strtolower((string)$arg->name)==='null';
                    must($null || $arg instanceof S\String_,$stmt,'expected fixed optional page selector');
                    $actions=$null ? $stmt->stmts : $stmt->else->stmts;
                    array_push($output,...$this->actionBlock($actions,$object,$class,$params,$depth));
                    continue;
                }
                if ($stmt instanceof T\If_ && !$stmt->else && !$stmt->elseifs &&
                    (count($stmt->stmts)>1 || (count($stmt->stmts)===1 && $stmt->stmts[0] instanceof T\Expression &&
                        $stmt->stmts[0]->expr instanceof E\MethodCall && $stmt->cond instanceof E\BinaryOp\NotIdentical &&
                        $stmt->cond->right instanceof E\ConstFetch && strtolower((string)$stmt->cond->right->name)==='null'))) {
                    $condition=$stmt->cond;
                    if ($condition instanceof E\BinaryOp\NotIdentical && $condition->right instanceof E\ConstFetch &&
                        strtolower((string)$condition->right->name)==='null' && $condition->left instanceof E\Variable) {
                        $arg=$this->literal($condition->left,$class,$params);
                        if ($arg instanceof E\ConstFetch && strtolower((string)$arg->name)==='null') continue;
                        if ($arg instanceof S\String_) {
                            array_push($output,...$this->actionBlock($stmt->stmts,$object,$class,$params,$depth));
                            continue;
                        }
                        must($arg->getAttribute('pageString') && !$arg->getAttribute('pageModel'),$condition,'expected optional string');
                        must($arg->getAttribute('nullableBinding'),$condition,'unguarded nullable parameter');
                        $test='!matches!(&'.$arg->getAttribute('pageString').', Null)';
                    } elseif ($condition instanceof E\MethodCall && $condition->var instanceof E\Variable &&
                        $condition->var->name==='this' && $condition->name instanceof Identifier && count($condition->args)===2) {
                        $probe=$this->read($object,$this->boundCall($condition,$class,$params),$class);
                        must($probe->hasAttribute('optionalVisibility') && !$probe->hasAttribute('beforeProbe'),
                            $condition,'expected optional visibility guard');
                        $test=$probe;
                    } else {
                        $test=$this->condition($condition,$classes,$field,$class,$params,steps:$output);
                    }
                    $start=clone $call;
                    $start->setAttribute('guardStart',$test);
                    $output[]=$start;
                    array_push($output,...$this->actionBlock($stmt->stmts,$object,$class,$params,$depth));
                    $end=clone $call;
                    $end->setAttribute('guardEnd',true);
                    $output[]=$end;
                    continue;
                }
                if ($i===$consumed) continue;
                if ($stmt instanceof T\Expression && ($body[$i+1] ?? null) instanceof T\While_) {
                    if ($i===count($body)-3 && $body[$i+2] instanceof T\Expression &&
                        $body[$i+2]->expr instanceof E\Throw_) {
                        $loop=$body[$i+1];
                        $branch=$loop->stmts[0]->stmts[0] ?? null;
                        $then=null;
                        if ($branch instanceof T\Return_ && $branch->expr instanceof E\MethodCall) {
                            must($branch->expr->var instanceof E\Variable && $branch->expr->var->name==='this',
                                $branch,'expected a local action after the wait');
                            $then=$this->boundCall($branch->expr,$class,$params);
                            $loop=clone $loop;
                            $loop->stmts[0]=clone $loop->stmts[0];
                            $loop->stmts[0]->stmts=[new T\Return_(new E\Variable('this'))];
                        }
                        $output[]=$this->guardedWait([$stmt,$loop,$body[$i+2]],$classes,$field,$class,$params);
                        if ($then) array_push($output,...$this->expand($object,[$then],false,$depth+1,$class));
                        $fluent=true;
                        break;
                    }
                    $output[]=$this->softWait($stmt,$body[$i+1],$classes,$field,$class,$params);
                    $consumed=$i+1;
                    continue;
                }
                if ($stmt instanceof T\If_ && !$stmt->else && !$stmt->elseifs && count($stmt->stmts)===1) {
                    $branch=$stmt->stmts[0];
                    $condition=$stmt->cond;
                    $marker=clone $call;
                    if ($branch instanceof T\Expression && $branch->expr instanceof E\Throw_ &&
                        $condition instanceof E\BooleanNot && $condition->expr instanceof E\MethodCall &&
                        $condition->expr->var instanceof E\Variable && $condition->expr->var->name==='this') {
                        $this->scriptTimeout($branch,$params);
                        $read=$this->read($object,$this->boundCall($condition->expr,$class,$params),$class);
                        $poll=$read->getAttribute('optionalVisibility');
                        if ($poll) {
                            $marker->setAttribute('requireVisible',$poll);
                            $output[]=$marker;
                            continue;
                        }
                    }
                    if ($condition instanceof E\BinaryOp\Identical && $condition->right instanceof E\ClassConstFetch &&
                        ($branch instanceof T\Expression || $branch instanceof T\Return_) && $branch->expr instanceof E\MethodCall) {
                        $test='_enum_guard_'.$this->snapshotIndex++;
                        $check=clone $call;
                        $check->setAttribute('enumComparison',[$test,$this->enumComparison($condition,$class,$params)]);
                        $output[]=$check;
                    } else {
                        $test=$this->condition($condition,$classes,$field,$class,$params,steps:$output);
                    }
                    if ($branch instanceof T\Expression && $branch->expr instanceof E\Throw_) {
                        $script=$this->failureScript($branch,$object,$class,$params);
                        if ($script===null) $this->scriptTimeout($branch,$params);
                        $marker->setAttribute('throwIf',[$test,$stmt->getStartLine(),$script]);
                        $output[]=$marker;
                        continue;
                    }
                    if ($branch instanceof T\Return_) {
                        if (!$early && $branch->expr instanceof E\MethodCall &&
                            $branch->expr->var instanceof E\Variable && $branch->expr->var->name==='this') {
                            $early=$branch;
                            $marker->setAttribute('guardStart',$test);
                            $output[]=$marker;
                            $invoke=$this->boundCall($branch->expr,$class,$params);
                            array_push($output,...$this->expand($object,[$invoke],true,$depth+1,$class));
                            $other=clone $call;
                            $other->setAttribute('guardElse',true);
                            $output[]=$other;
                            continue;
                        }
                        must($i===0 && ($branch->expr===null || ($branch->expr instanceof E\Variable &&
                            $branch->expr->name==='this')),$stmt,'unsupported conditional return');
                        $early=$branch;
                        $marker->setAttribute('guardStart','!('.$test.')');
                        $output[]=$marker;
                        continue;
                    }
                    $marker->setAttribute('guardStart',$test);
                    $output[]=$marker;
                    array_push($output,...$this->actionBlock([$branch],$object,$class,$params,$depth));
                    $end=clone $call;
                    $end->setAttribute('guardEnd',true);
                    $output[]=$end;
                    continue;
                }
                $return = $stmt instanceof T\Return_;
                must($stmt instanceof T\Expression || ($return && $i===array_key_last($body)),$stmt,'complex page body');
                $x = $stmt->expr;
                if (!$return && !$depth && !$index && !$early && $x instanceof E\Assign &&
                    $x->var instanceof E\PropertyFetch && $x->var->var instanceof E\Variable &&
                    $x->var->var->name==='this' && $x->var->name instanceof Identifier) {
                    $key=(string)$x->var->name;
                    $property=$class->getProperty($key);
                    $values=$class->getAttribute('pageProperties',[]);
                    must($property && $property->isPrivate() && !$property->isReadonly() &&
                        !$property->isStatic() && empty($property->hooks) && !isset($values[$key]) &&
                        $property->type instanceof Identifier && (string)$property->type==='string',
                        $x,'expected private string property');
                    $rhs=$this->literal($x->expr,$class,$params);
                    must($rhs instanceof S\String_ || $rhs->hasAttribute('pageString') ||
                        $rhs->hasAttribute('pageConcat'),$x,'expected string property value');
                    $id='_page_property_local_'.$this->snapshotIndex++;
                    $values[$key]=new E\Variable($id,['pageString'=>$id]);
                    $marker=clone $call;
                    $marker->setAttribute('bindStrings',[$id=>[$rhs,$values[$key]]]);
                    $output[]=$marker;
                    $class->setAttribute('pageProperties',$values);
                    continue;
                }
                if (!$return && $this->onField($x,$field,'navigate')) {
                    [$url,$options]=browserGotoArguments($x);
                    $base=$url instanceof E\BinaryOp\Concat ? $url->left : null;
                    if ($base instanceof E\StaticCall && $base->class instanceof Name &&
                        $this->name($base->class)==='Tests\\Support\\BrowserEnv' &&
                        $base->name instanceof Identifier && (string)$base->name==='platformFrontendUrl' && !$base->args) {
                        $step=clone $x;
                        if ($options!==null) $step->setAttribute('gotoOptions',$options);
                        $step->setAttribute('platformPath',true);
                        $step->setAttribute('frontendPath',$this->literal($url->right,$class,$params));
                        $output[]=$step;
                        continue;
                    }
                }
                if (!$return && $x instanceof E\Assign && $x->var instanceof E\Variable &&
                    is_string($x->var->name) && $x->var->name!=='this') {
                    if (called($x->expr,['parse_url'])) {
                        must(!isset($params[$x->var->name]),$x,'expected a fresh path variable');
                        $path=$this->scriptPath($x->expr,$classes,$field,$class);
                        $id='_path_'.$this->snapshotIndex++;
                        $marker=clone $call;
                        $marker->setAttribute('pathSnapshot',[$id,$path]);
                        $params[$x->var->name]=new E\Variable($id,['pathSnapshot'=>$id]);
                        $output[]=$marker;
                        continue;
                    }
                    if ($binding=$this->mediaBinding($x,$params)) {
                        must(!isset($params[$x->var->name]),$x,'reassigned page media');
                        [$type,$rhs]=$binding;
                        $id='_page_media_'.$this->snapshotIndex++;
                        $params[$x->var->name]=new E\Variable($id,['pageString'=>$id,'mediaType'=>$type]);
                        $marker=clone $call;
                        $marker->setAttribute('mediaBinding',[$id,$rhs]);
                        $output[]=$marker;
                        continue;
                    }
                    // A final local Playwright handle can follow other page
                    // actions. Preserve their order and the enclosing scope.
                    $last=end($body);
                    if ($x->expr instanceof E\MethodCall && $last instanceof T\Return_ &&
                        $last->expr instanceof E\Variable && $last->expr->name==='this' &&
                        ($next=$body[$i+1] ?? null) instanceof T\Expression) {
                        if ($i+3===count($body) && $next->expr instanceof E\MethodCall &&
                            $next->expr->var instanceof E\Variable && $next->expr->var->name===$x->var->name) {
                            $driver=$this->driverSetup($stmt,$classes,$field,$params);
                            $output[]=$this->locatorStep($next->expr,$driver,$class,$params);
                            $fluent=true;
                            break;
                        }
                        if ($i+4===count($body) && $next->expr instanceof E\Assign &&
                            $next->expr->expr instanceof E\Cast\Bool_ && $body[$i+2] instanceof T\If_) {
                            $driver=$this->driverSetup($stmt,$classes,$field,$params);
                            $flag=$next->expr->var;
                            $guard=$body[$i+2];
                            must($flag instanceof E\Variable && is_string($flag->name) &&
                                !isset($params[$flag->name]) && !in_array($flag->name,['this',$driver],true) &&
                                !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
                                $guard->cond instanceof E\Variable && $guard->cond->name===$flag->name,
                                $guard,'expected enabled state guard');
                            $this->scriptTimeout($guard->stmts[0],$params,$class);
                            $probe=$this->locatorStep($next->expr->expr->expr,$driver,$class,$params);
                            must((string)$probe->name==='isEnabled' && !$probe->args,$probe,'expected enabled state read');
                            $marker=clone $call;
                            $marker->setAttribute('rejectEnabled',[$probe,$guard->getStartLine()]);
                            $output[]=$marker;
                            $fluent=true;
                            break;
                        }
                    }
                    $guard=$body[$i+1] ?? null;
                    if ($i+2===array_key_last($body) && called($x->expr,['trim']) &&
                        $guard instanceof T\If_ && $guard->cond instanceof E\BinaryOp\NotIdentical) {
                        [$probe]=argsOf($x->expr,1);
                        $name=$x->var->name;
                        must(!isset($params[$name]) && !$guard->else && !$guard->elseifs &&
                            count($guard->stmts)===1 && $guard->cond->left instanceof E\Variable &&
                            $guard->cond->left->name===$name && $probe instanceof E\MethodCall &&
                            $probe->var instanceof E\Variable && $probe->var->name==='this' &&
                            $probe->name instanceof Identifier,$guard,'expected strict text guard');
                        $this->scriptTimeout($guard->stmts[0],$params+[$name=>true],$class);
                        $read=$this->read($object,$this->boundCall($probe,$class,$params),$class);
                        must((string)$read->name==='innerText' && !$read->hasAttribute('splitScript'),
                            $probe,'expected text probe');
                        $read->setAttribute('trimText',true);
                        $expected=$this->literal($guard->cond->right,$class,$params);
                        must($expected instanceof S\String_ || $expected->hasAttribute('pageString') ||
                            $expected->hasAttribute('pageConcat'),$guard,'expected text guard value');
                        $marker=clone $call;
                        $marker->setAttribute('strictText',[$read,$expected,$guard->getStartLine()]);
                        $output[]=$marker;
                        $consumed=$i+1;
                        continue;
                    }
                    if ($x->expr instanceof E\MethodCall && $x->expr->var instanceof E\Variable &&
                        $x->expr->var->name==='this' && $x->expr->name instanceof Identifier &&
                        (string)($class->getMethod((string)$x->expr->name)?->returnType ?? '')==='int') {
                        $target='_initial_count_'.$depth.'_'.count($output);
                        $marker=clone $x->expr;
                        $marker->setAttribute('countSnapshot',[$target,$this->countProbe($x->expr,$classes,$field,$class,$params)]);
                        $output[]=$marker;
                        $params[$x->var->name]=new E\Variable('@count',['countTarget'=>$target]);
                        continue;
                    }
                    if ($x->expr instanceof E\BinaryOp\Identical && $x->expr->right instanceof E\ClassConstFetch) {
                        $comparison=$this->enumComparison($x->expr,$class,$params);
                        $id='_enum_comparison_'.$this->snapshotIndex++;
                        $marker=clone $call;
                        $marker->setAttribute('enumComparison',[$id,$comparison]);
                        $output[]=$marker;
                        $params[$x->var->name]=new E\Variable($id,['expectedVisibility'=>$id]);
                        continue;
                    }
                    if ($x->expr instanceof E\Cast\Array_ && $this->onField($x->expr->expr,$field,'script') &&
                        $guard instanceof T\If_ && $guard->cond instanceof E\BinaryOp\BooleanOr) {
                        $empty=$guard->cond->left;
                        $diff=$guard->cond->right;
                        $name=$x->var->name;
                        must(!isset($params[$name]) && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
                            $empty instanceof E\BinaryOp\Identical && $empty->left instanceof E\Variable &&
                            $empty->left->name===$name && $empty->right instanceof E\Array_ && !$empty->right->items &&
                            $diff instanceof E\BinaryOp\NotIdentical && called($diff->left,['array_diff']) &&
                            $diff->right instanceof E\Array_ && !$diff->right->items,$guard,'expected nonempty script subset');
                        [$seen,$allowed]=argsOf($diff->left,2);
                        must($seen instanceof E\Variable && $seen->name===$name && $allowed instanceof E\Array_ &&
                            $allowed->items,$guard,'expected allowed script values');
                        $values=[];
                        foreach ($allowed->items as $item) {
                            must($item && !$item->key && !$item->byRef && !$item->unpack &&
                                $item->value instanceof S\Int_,$guard,'expected integer choices');
                            $values[]=$item->value->value;
                        }
                        $message=$this->timeoutMessage($guard->stmts[0]);
                        must($message instanceof E\BinaryOp\Concat && $message->left instanceof S\String_ &&
                            called($message->right,['json_encode']),$guard,'expected array diagnostic');
                        [$display]=argsOf($message->right,1);
                        must($display instanceof E\Variable && $display->name===$name,$guard,'expected observed array');
                        $read=$this->boundCall($x->expr->expr,$class,$params);
                        argsOf($read,1);
                        $marker=clone $call;
                        $marker->setAttribute('scriptSubset',[$read,$values,$guard->getStartLine()]);
                        $output[]=$marker;
                        $consumed=$i+1;
                        continue;
                    }
                    if ($this->onField($x->expr,$field,'script') && ($guard=$body[$i+1] ?? null) instanceof T\If_ &&
                        $guard->cond instanceof E\BinaryOp\NotIdentical && $guard->cond->right instanceof S\Int_) {
                        $name=$x->var->name;
                        must(!isset($params[$name]) && !$guard->else && !$guard->elseifs &&
                            count($guard->stmts)===1 && $guard->cond->left instanceof E\Variable &&
                            $guard->cond->left->name===$name,$guard,'expected strict integer script guard');
                        $error=$this->timeoutMessage($guard->stmts[0]);
                        must(called($error,['sprintf']),$error,'expected script diagnostic');
                        [$format,$display]=argsOf($error,2);
                        must($format instanceof S\String_ && called($display,['var_export']),
                            $error,'expected exported observation');
                        [$seen,$flag]=argsOf($display,2);
                        must($seen instanceof E\Variable && $seen->name===$name && $flag instanceof E\ConstFetch &&
                            strtolower((string)$flag->name)==='true',$guard,'expected same exported observation');
                        $read=$this->boundCall($x->expr,$class,$params);
                        argsOf($read,1);
                        $marker=clone $call;
                        $marker->setAttribute('strictText',[$read,$guard->cond->right,$guard->getStartLine()]);
                        $output[]=$marker;
                        $consumed=$i+1;
                        continue;
                    }
                    if ($x->expr instanceof E\Cast\Bool_ && $this->onField($x->expr->expr,$field,'script')) {
                        $read=$this->boundCall($x->expr->expr,$class,$params);
                        argsOf($read,1);
                        $read->setAttribute('pageCast','bool');
                        $id='_script_bool_'.$this->snapshotIndex++;
                        $marker=clone $call;
                        $marker->setAttribute('captureScript',[$id,$read]);
                        $output[]=$marker;
                        $params[$x->var->name]=new E\Variable($id,['booleanSnapshot'=>$id]);
                        continue;
                    }
                    if ($x->expr instanceof E\Ternary && $x->expr->if && $x->expr->cond instanceof E\MethodCall) {
                        $condition=$this->condition($x->expr->cond,$classes,$field,$class,$params,steps:$output);
                        $yes=$this->literal($x->expr->if,$class,$params);
                        $no=$this->literal($x->expr->else,$class,$params);
                        must($yes instanceof S\String_ && $no instanceof S\String_,$x,'expected fixed alternative selectors');
                        $id='_page_label_'.$this->snapshotIndex++;
                        $marker=clone $call;
                        $marker->setAttribute('chooseSelector',[$id,$condition,$yes->value,$no->value]);
                        $output[]=$marker;
                        $params[$x->var->name]=new E\Variable($id,['pageString'=>$id]);
                        continue;
                    }
                    if ($read=$this->snapshotRead($object,$class,$params,$x->expr)) {
                        $id='_script_snapshot_'.$this->snapshotIndex++;
                        $marker=clone $x->expr;
                        $marker->setAttribute('captureScript',[$id,$read]);
                        $output[]=$marker;
                        $params[$x->var->name]=new E\Variable($id,['pageString'=>$id,'scriptSnapshot'=>true]);
                        continue;
                    }
                    $local=$this->literal($x->expr,$class,$params);
                    if ($local->getAttribute('pageModelRead')) $local=$this->bindLabel($local,$call,$output);
                    must(!$local->getAttribute('pageModelRead'),$x,'model read requires immediate evaluation');
                    $params[$x->var->name]=$local;
                    continue;
                }
                if ($return && $x instanceof E\Variable && $x->name==='this') {
                    $fluent = true;
                    continue;
                }
                if (!$return && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
                    (string)$x->name==='goto' && $x->var instanceof E\MethodCall) {
                    $output[] = $this->driverNavigation($x,$classes,$field,$class,$params);
                    continue;
                }
                if (!$return && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
                    (string)$x->name==='reload' && $x->var instanceof E\MethodCall) {
                    $this->handle($classes,$field,$x->var);
                    argsOf($x,0);
                    $output[]=clone $x;
                    continue;
                }
                if (!$return && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
                    in_array((string)$x->name,['toBeTrue','toBeFalse','toBeNull','toStartWith','toBe'],true)) {
                    $check=$this->pageExpectation($x,$object,$class,$params);
                    $check->setAttribute('pageExpectation',true);
                    $output[]=$check;
                    continue;
                }
                if ($return && $x instanceof E\StaticCall && $x->class instanceof Name &&
                    (string)$x->class==='parent' && $x->name instanceof Identifier &&
                    (string)$x->name===(string)$method->name) {
                    $forward=new E\MethodCall(new E\Variable('this'),$x->name,$x->args,$x->getAttributes());
                    $forward->setAttribute('parentDispatch',true);
                    $x=$forward;
                }
                $steps = [];
                while ($x instanceof E\MethodCall && $x->name instanceof Identifier) {
                    $step = $this->boundCall($x,$class,$params);
                    array_unshift($steps,$step);
                    $x = $x->var;
                }
                // A form may return a different Page Object around the same
                // browser tab. Dispatch subsequent calls against its class.
                // Keep the original variable bound to the original object.
                if ($return && $x instanceof E\New_ && $this->recognizes($x)) {
                    [$tab]=argsOf($x,1);
                    must(!$depth && !$early && $method->returnType instanceof Name &&
                        $this->name($method->returnType)===$this->name($x->class) &&
                        $tab instanceof E\PropertyFetch && $tab->var instanceof E\Variable &&
                        $tab->var->name==='this' && $tab->name instanceof Identifier && (string)$tab->name===$field,
                        $stmt,'expected same-tab page transition');
                    $new=clone $x;
                    $new->args=[new PhpParser\Node\Arg(new E\Variable('@current'))];
                    $destination=$this->construct($new,'@current');
                    $object=$destination;
                    $object[0]=array_map(static fn($type)=>clone $type,$object[0]);
                    [$classes,$field]=$object;
                    $this->dispatch=$classes;
                    if ($steps) array_push($output,...$this->expand($object,$steps,true,$depth+1));
                    $fluent=true;
                    continue;
                }
                must($steps,$stmt,'unsupported page statement');
                if ($x instanceof E\Variable && $x->name==='this') {
                    array_push($output,...$this->expand($object,$steps,$return,$depth+1,$class));
                    $fluent = $return;
                } else {
                    must(!$return && $x instanceof E\PropertyFetch && $x->var instanceof E\Variable &&
                        $x->var->name==='this' && $x->name instanceof Identifier &&
                        (string)$x->name===$field,$stmt,'unsupported page receiver');
                    array_push($output,...$steps);
                }
            }
            if ($early) {
                must((bool)$early->expr===$fluent,$early,'inconsistent conditional return');
                $end=clone $call;
                $end->setAttribute('guardEnd',true);
                $output[]=$end;
            }
            must($fluent || (!$assigned && $index===array_key_last($chain)),$call,'page method does not return this');
        }
        return $output;
    }
}
