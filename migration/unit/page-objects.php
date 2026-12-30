<?php
declare(strict_types=1);

use PhpParser\Node\{Arg, Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// Page objects: objects of a class of the project whose constructor takes the page, as `new InvoicePage($page)`. Rust
// has the page, so it has the object too: only its class, and what its constructor kept. A method of it is written
// where the test calls it, as one of the test case (project-methods.php), with `$this` as an object of its own.
trait UnitPageObjects
{
    private const PAGE = '@object_page'; // the page of the object, inside of its methods
    private const PAGE_CLASSES = ['Pest\\Browser\\Api\\PendingAwaitablePage','Pest\\Browser\\Api\\AwaitableWebpage','Pest\\Browser\\Api\\Webpage'];

    private array $pageObjects = []; // variable => the object that it holds
    private ?array $givenObject = null; // what the last function gave, when it is one
    private ?array $returnedObject = null; // the same, back in the caller
    private array $objectReturns = []; // [class, method, parameters] => the class of the object that a method gives

    // Whether it is an object of the test, or one that a method has as $this.
    private function objectClass(E $x, ?array $pages = null, ?array $objects = null, int $depth = 0): ?string
    {
        if ($depth>16 || !$this->drivesPage()) return null;
        $pages ??= $this->pageNames();
        $objects ??= array_map(static fn($object)=>$object['class'],$this->pageObjects);
        if ($x instanceof E\Variable) return is_string($x->name) ? $objects[$x->name] ?? $x->getAttribute('objectClass') : null;
        if ($x instanceof E\Assign) return $this->objectClass($x->expr,$pages,$objects,$depth+1);
        $isGiven = fn($arg)=>$arg instanceof Arg && !$arg->unpack && ($this->givesPage($arg->value,$pages,$depth+1) || $this->objectClass($arg->value,$pages,$objects,$depth+1)!==null);
        if ($x instanceof E\New_) {
            if (!$x->class instanceof Name || $x->class->isSpecialClassName() || !array_any($x->args,$isGiven)) return null;
            $class = ltrim($this->name($x->class,true),'\\');
            $node = $this->ownClass($class)[2] ?? null;
            return $node instanceof T\Class_ && !$node->isAbstract() ? $class : null;
        }
        if (!$followed=$this->followed($x,$pages,$objects,$depth)) return null;
        [$fn,$body,$known,$from] = $followed;
        $key = spl_object_id($fn).'|'.$from.'|'.json_encode($known);
        if (isset($this->objectReturns[$key])) return $this->objectReturns[$key][1];
        // One that asks for itself gives nothing more.
        $this->objectReturns[$key] = [$fn,null];
        // The function stays, for PHP gives its number to another one when it goes.
        return ($this->objectReturns[$key] = [$fn,$this->returnedClass($body,$known[0],$known[1],$depth+1)])[1];
    }

    // The function of the project, or of the test, that this calls: with its statements, and with the parameters that
    // have a page or an object in this call.
    private function followed(E $x, array $pages, array $objects, int $depth): ?array
    {
        [$fn,$args] = [null,$x instanceof E\CallLike && !$x->isFirstClassCallable() ? $x->args : []];
        if ($x instanceof E\MethodCall && ($entry=$this->entryOf($x,$pages,$objects,$depth))) {
            [$fn,$body] = [$entry['method'],$this->bodyOf($entry)];
            $own = isset($entry['object']) ? ['@this'=>$entry['from']] : [];
        } elseif ($entry=$this->staticEntry($x)) [$fn,$body,$own] = [$entry['method'],$this->bodyOf($entry),[]];
        elseif ($x instanceof E\FuncCall && $x->name instanceof Name && ($function=$this->helpers[(string)$x->name][0] ?? null) instanceof T\Function_) [$fn,$body,$own] = [$function,$function->stmts,[]];
        elseif ($x instanceof E\FuncCall && $x->name instanceof E\Variable && is_string($x->name->name) && ($closure=$this->inlineClosures[$x->name->name] ?? null))
            [$fn,$body,$own] = [$closure['fn'],$closure['fn']->stmts,array_map(static fn($object)=>$object['class'],$closure['objects'] ?? [])];
        if (!$fn) return null;
        $known = [$own ? [self::PAGE=>true] : [],$own];
        foreach ($args as $i=>$arg) {
            if (!$arg instanceof Arg || $arg->unpack) continue;
            $name = $arg->name ? (string)$arg->name : ($fn->params[$i] ?? null)?->var->name;
            if ($name===null) continue;
            if ($this->givesPage($arg->value,$pages,$depth+1)) $known[0][$name] = true;
            elseif ($class=$this->objectClass($arg->value,$pages,$objects,$depth+1)) $known[1][$name] = $class;
        }
        return [$fn,$body,$known,$entry['from'] ?? ''];
    }

    // Whether a call gives an array with a page or an object of it: `[$company,$panel] = signIn($page)`.
    private function givesList(E $x): bool
    {
        if (!$followed=$this->followed($x,$this->pageNames(),array_map(static fn($object)=>$object['class'],$this->pageObjects),0)) return false;
        [,$body,[$pages,$objects]] = $followed;
        $body = array_values(array_filter($body,static fn($stmt)=>!$stmt instanceof T\Nop));
        if (!$body || !($last=end($body)) instanceof T\Return_ || !$last->expr instanceof E\Array_) return false;
        foreach ($body as $stmt) {
            if (!$stmt instanceof T\Expression || !($set=$stmt->expr) instanceof E\Assign || !$set->var instanceof E\Variable || !is_string($set->var->name)) continue;
            if ($this->givesPage($set->expr,$pages,1)) $pages[$set->var->name] = true;
            elseif ($class=$this->objectClass($set->expr,$pages,$objects,1)) $objects[$set->var->name] = $class;
        }
        return array_any($last->expr->items,fn($item)=>$item && !$item->unpack && ($this->givesPage($item->value,$pages,1) || $this->objectClass($item->value,$pages,$objects,1)!==null));
    }

    private bool $wantsList = false; // the call that is written gives a list
    private ?array $returnedList = null; // key => what the last function gave

    private function listedValues(E\Array_ $array): array
    {
        $list = [];
        foreach ($array->items as $item) {
            must($item && !$item->byRef && !$item->unpack && (!$item->key || $item->key instanceof S\String_ || $item->key instanceof S\Int_),$array,'the keys of a list with a page');
            $x = $this->named($item->value);
            if ($this->givesPage($x,$this->pageNames())) {
                $page = $this->runPage($x);
                must(!array_any($list,static fn($one)=>$one[0]==='page' && $one[1]!==$page->name),$x,'two pages in a list');
                $given = ['page',$page->name,$page->getAttribute('pageKind') ?? $this->browser->pageKind];
            } elseif ($this->objectClass($x)!==null) $given = ['object',$this->runObject($x)];
            else {
                $local = '_listed_'.count($this->lines).'_'.$this->calls;
                $value = $this->value($x);
                $this->lines[] = "let $local = $value;";
                $given = ['value',$local];
            }
            if ($item->key) $list[$item->key->value] = $given;
            else $list[] = $given;
        }
        return $list;
    }

    // `[$company,$panel] = signIn($page)`, whose array has what only Rust can hold.
    private function assignList(E\Assign $x): void
    {
        [$this->wantsList,$this->returnedList] = [true,null];
        try { $this->drop($this->inlineCall($x->expr)); } finally { $this->wantsList = false; }
        $list = $this->returnedList;
        $this->returnedList = null;
        must($list!==null,$x,'a list with a page that PHP makes');
        $next = 0;
        foreach ($x->var->items as $item) {
            $at = $next++;
            if (!$item) continue;
            must(!$item->byRef && !$item->unpack && $item->value instanceof E\Variable && is_string($item->value->name) &&
                (!$item->key || $item->key instanceof S\String_ || $item->key instanceof S\Int_),$x,'what takes a list with a page');
            $given = $list[$item->key ? $item->key->value : $at] ?? null;
            must($given!==null,$x,'a key that the list does not have');
            $name = $item->value->name;
            if ($given[0]==='page') {
                must($this->returnedPage!==null,$x,'a page that PHP opens');
                $this->keepPage($name,new E\Variable($this->returnedPage[0],['pageKind'=>$given[2]]));
                continue;
            }
            unset($this->variables[$name],$this->pageAliases[$name],$this->inlineClosures[$name],$this->pageObjects[$name],$this->pageDrivers[$name]);
            if ($given[0]==='object') $this->pageObjects[$name] = $given[1];
            else $this->assignLocal($name,$given[1].'.clone()');
        }
    }

    // The class of the object that a function gives on all its paths.
    private function returnedClass(array $stmts, array $pages, array $objects, int $depth): ?string
    {
        $stmts = array_values(array_filter($stmts,static fn($stmt)=>!$stmt instanceof T\Nop));
        $last = $stmts ? end($stmts) : null;
        if (!$last instanceof T\Return_ && !self::isThrow($last)) return null;
        [$returns,$sets] = [[],[]];
        $visitor = new class($returns,$sets) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array &$returns, private array &$sets) {}
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof PhpParser\Node\FunctionLike || $node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                if ($node instanceof T\Return_) $this->returns[] = $node;
                if ($node instanceof E\Assign && $node->var instanceof E\Variable && is_string($node->var->name)) $this->sets[] = $node;
                return null;
            }
        };
        (new PhpParser\NodeTraverser($visitor))->traverse($stmts);
        if (!$returns) return null;
        foreach ($sets as $set) {
            if ($this->givesPage($set->expr,$pages,$depth)) $pages[$set->var->name] = true;
            elseif ($class=$this->objectClass($set->expr,$pages,$objects,$depth)) $objects[$set->var->name] = $class;
        }
        $class = null;
        foreach ($returns as $return) {
            $one = $return->expr ? $this->objectClass($return->expr,$pages,$objects,$depth) : null;
            if ($one===null || $class!==null && $one!==$class) return null;
            $class = $one;
        }
        return $class;
    }

    private static function isThrow($stmt): bool
    {
        return $stmt instanceof T\Expression && $stmt->expr instanceof E\Throw_;
    }

    // The method of an object of the test that this calls.
    private function objectEntry(E\MethodCall $x, ?array $pages, ?array $objects, int $depth): ?array
    {
        for ($base=$x->var; $base instanceof E\MethodCall; $base=$base->var);
        // Only these begin a chain that has an object.
        if (!$base instanceof E\Variable && !$base instanceof E\New_ && !$base instanceof E\StaticCall && !$base instanceof E\FuncCall && !$base instanceof E\Assign) return null;
        // However many steps the chain has, each one is of the same depth.
        $class = $this->objectClass($x->var,$pages,$objects,$depth);
        if ($class===null) return null;
        $name = strtolower((string)$x->name);
        $from = $x->getAttribute('projectParent') ?? $class;
        $scope = $x->getAttribute('projectScope');
        // PHP is asked in the class that has it for this call: the object can have another one of that name, which calls parent::.
        if ($scope!==null && ($own=$this->methodTable($scope)[$name] ?? null) && $own['class']===$scope && $own['method']->isPrivate()) [$entry,$from] = [$own,$scope];
        else $entry = $this->methodTable($from)[$name] ?? null;
        return $entry && ($entry['method'] ?? null) && $entry['method']->stmts!==null && !$entry['method']->isStatic() ? ['from'=>$class,'asked'=>$from,'object'=>true]+$entry : null;
    }

    // Run what gives an object, and give what Rust has of it.
    private function runObject(E $x): array
    {
        if ($x instanceof E\Variable) return $this->pageObjects[$x->name] ?? throw new DomainException('line '.$x->getStartLine().' an object of the page that has no name here');
        if ($x instanceof E\New_) return $this->buildObject($x);
        if ($x instanceof E\Assign) {
            $this->caseStatement(new T\Expression($x,$x->getAttributes()));
            return $this->runObject($x->var);
        }
        $this->returnedObject = null;
        $this->drop($this->inlineCall($x));
        $object = $this->returnedObject;
        $this->returnedObject = null;
        must($object!==null,$x,'an object of the page that PHP makes');
        return $object;
    }

    private function buildObject(E\New_ $x): array
    {
        $class = $this->objectClass($x);
        $at = count($this->lines);
        $entry = $this->methodTable($class)['__construct'] ?? null;
        must($entry && $entry['method'],$x,'the constructor of '.$class);
        $table = $this->methodTable($class);
        must(!array_any(['__call','__get','__set','__destruct'],static fn($name)=>array_key_exists($name,$table)),$x,'a page object with methods of its own for any name');
        $params = $entry['method']->params;
        $given = [];
        foreach ($x->args as $i=>$arg) {
            must($arg instanceof Arg && !$arg->unpack && !$arg->byRef,$x,'the arguments of a page object');
            $param = $arg->name ? array_find($params,static fn($param)=>$param->var->name===(string)$arg->name) : $params[$i] ?? null;
            must($param && !$param->variadic && !$param->byRef,$x,'the arguments of a page object');
            if ($this->givesPage($arg->value,$this->pageNames())) {
                $page = $this->runPage($arg->value);
                $kind = $page->getAttribute('pageKind') ?? $this->browser->pageKind;
                must(!$param->type || $this->acceptsPage($param->type,$kind),$param,'the type of a parameter that takes the page');
                $value = ['page',$kind];
            } elseif ($this->objectClass($arg->value)!==null) $value = ['object',$this->runObject($arg->value)];
            else $value = $this->kept($this->checkedType($param->type,$this->value($this->named($arg->value))));
            $given[$param->var->name] = $value;
        }
        $kept = [];
        $this->runConstructor(['from'=>$class,'object'=>true]+$entry,$given,$kept,$x);
        // A property that a method changes is one cell for all of them.
        foreach ($this->changedProperties($class) as $name) {
            if (!isset($kept[$name])) {
                try { $value = $this->value($this->propertyDefault($class,$name,$x)); } catch (DomainException) { continue; }
            }
            else {
                must($kept[$name][0]==='value',$x,'a page object that changes');
                $value = $kept[$name][1].'.clone()';
            }
            $local = '_cell_'.count($this->lines).'_'.$this->calls;
            $this->lines[] = "let $local = Shared::new($value);";
            $kept[$name] = ['shared',$local];
        }
        $pages = array_filter($kept,static fn($value)=>$value[0]==='page');
        return ['class'=>$class,'kept'=>$kept,'kind'=>$pages ? reset($pages)[1] : null,'visits'=>$this->browser->visits,'at'=>$at];
    }

    // A value of the object, which its methods read.
    private function kept(string $value): array
    {
        $local = '_kept_'.count($this->lines).'_'.$this->calls;
        $this->lines[] = "let $local = $value;";
        return ['value',$local];
    }

    // What a constructor keeps: its promoted parameters, and those that it gives to the one of its parent.
    private function runConstructor(array $entry, array $given, array &$kept, E $at): void
    {
        $method = $entry['method'];
        $this->remember($entry);
        foreach ($method->params as $param) {
            $name = $param->var->name;
            if (!isset($given[$name])) {
                must($param->default!==null && $this->literalValue($param->default),$at,'a parameter of a page object without its value');
                $given[$name] = $this->kept($this->value($this->cloned($param->default)));
            }
            must(empty($param->hooks),$param,'a property with hooks');
            if ($param->isPromoted()) $kept[$name] = $given[$name];
        }
        foreach ($method->stmts as $stmt) {
            if ($stmt instanceof T\Nop) continue;
            $x = $stmt instanceof T\Expression ? $stmt->expr : null;
            $read = function (E $value) use ($given): array {
                if ($value instanceof E\Variable && is_string($value->name) && isset($given[$value->name])) return $given[$value->name];
                must($this->literalValue($value),$value,'what the constructor of a page object does');
                return $this->kept($this->value($this->cloned($value)));
            };
            if ($x instanceof E\Assign && $x->var instanceof E\PropertyFetch && $x->var->var instanceof E\Variable && $x->var->var->name==='this' && $x->var->name instanceof Identifier) {
                $kept[(string)$x->var->name] = $read($x->expr);
                continue;
            }
            must($x instanceof E\StaticCall && $x->class instanceof Name && strtolower((string)$x->class)==='parent' && $x->name instanceof Identifier && strtolower((string)$x->name)==='__construct',
                $stmt,'what the constructor of a page object does');
            $parent = $this->methodTable($this->parentOf($entry['class']))['__construct'] ?? null;
            must($parent && $parent['method'],$x,'the constructor of its parent');
            $values = [];
            foreach ($x->args as $i=>$arg) {
                must($arg instanceof Arg && !$arg->unpack,$x,'the arguments of a page object');
                $values[$arg->name ? (string)$arg->name : $parent['method']->params[$i]->var->name] = $read($arg->value);
            }
            $this->runConstructor(['from'=>$entry['from'],'asked'=>$this->parentOf($entry['class']),'object'=>true]+$parent,$values,$kept,$x);
        }
    }

    // The properties that the methods of a class change, whichever of its classes has them.
    private function changedProperties(string $class): array
    {
        $names = [];
        $finder = new PhpParser\NodeFinder;
        foreach ($this->methodTable($class) as $name=>$entry) {
            if ($name==='__construct' || !($entry['method'] ?? null)) continue;
            foreach (self::writtenProperties($entry['method']->stmts ?? [],static fn($n)=>$n instanceof E\PropertyFetch && $n->var instanceof E\Variable && $n->var->name==='this') as $property)
                if ($property->name instanceof Identifier) $names[(string)$property->name] = true;
        }
        return array_keys($names);
    }

    // What these statements assign, of the nodes that $isOwn accepts.
    private static function writtenProperties(array $stmts, Closure $isOwn): array
    {
        $finder = new PhpParser\NodeFinder;
        $found = [];
        foreach ($finder->find($stmts,static fn($n)=>$n instanceof E\Assign || $n instanceof E\AssignOp || $n instanceof E\AssignRef || $n instanceof E\PreInc || $n instanceof E\PreDec ||
            $n instanceof E\PostInc || $n instanceof E\PostDec || $n instanceof T\Unset_) as $write) foreach ($write instanceof T\Unset_ ? $write->vars : [$write->var] as $target) {
            for (; $target instanceof E\ArrayDimFetch; $target=$target->var);
            foreach ($target instanceof E\Array_ || $target instanceof E\List_ ? $finder->find([$target],$isOwn) : ($isOwn($target) ? [$target] : []) as $one) $found[] = $one;
        }
        return $found;
    }

    private function objectCall(array $entry, E\MethodCall $x): string
    {
        $object = $this->runObject($x->var);
        must($object['visits']===$this->browser->visits,$x,'an object with a page that the test left');
        try {
            $method = $this->lowered($entry);
        } catch (KeptInPhp $error) {
            throw new DomainException($error->getMessage());
        }
        $variables = $shared = [];
        $objects = ['@this'=>$object];
        foreach ($object['kept'] as $name=>$value) {
            if ($value[0]==='value') $variables["object_$name"] = $value[1];
            elseif ($value[0]==='shared') $variables["object_$name"] = $shared["object_$name"] = $value[1];
            elseif ($value[0]==='object') $objects["object_$name"] = $value[1];
        }
        $method->stmts = $this->keptProperties($method->stmts,$object);
        $this->remember($entry);
        $this->context = true;
        $name = $entry['class'].'::'.$method->name.'@'.$entry['from'];
        $closure = ['fn'=>$method,'variables'=>$variables,'shared'=>$shared,'closures'=>[],'objects'=>$objects,'pages'=>array_any($object['kept'],static fn($value)=>$value[0]==='page') ? [self::PAGE=>true] : [],
            'kind'=>$object['kind'],'visits'=>$object['visits'],'scope'=>[[],true,$this->fixtureConstants,$entry['strict']]];
        $this->helpers[$name] = [$method,[],$entry['strict'],'page'=>true,'closure'=>$closure];
        return $this->helper(new E\FuncCall(new Name($name),$x->args,$x->getAttributes()),$name);
    }

    // $this->page and the other properties of the object, which are variables of the method here.
    private function keptProperties(array $stmts, array $object): array
    {
        $isOwn = static fn($n)=>$n instanceof E\PropertyFetch && $n->var instanceof E\Variable && $n->var->name==='@this';
        foreach (self::writtenProperties($stmts,$isOwn) as $target)
            must($target->name instanceof Identifier && ($object['kept'][(string)$target->name][0] ?? null)==='shared',$target,'a page object that changes');
        $visitor = new class($isOwn,$object,$this->propertyDefault(...)) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private Closure $isOwn, private array $object, private Closure $default) {}
            public function leaveNode(PhpParser\Node $node) {
                if (!($this->isOwn)($node)) return null;
                must($node->name instanceof Identifier,$node,'a property named as the test runs');
                $name = (string)$node->name;
                return match ($this->object['kept'][$name][0] ?? null) {
                    'page' => new E\Variable('@object_page',['pageKind'=>$this->object['kept'][$name][1]]+$node->getAttributes()),
                    'value','shared','object' => new E\Variable("object_$name",$node->getAttributes()),
                    default => ($this->default)($this->object['class'],$name,$node),
                };
            }
        };
        return (new PhpParser\NodeTraverser($visitor))->traverse($stmts);
    }

    private function propertyDefault(string $class, string $name, E $at): E
    {
        for ($pending=[$class]; ($one=array_shift($pending))!==null;) {
            if (!$node=$this->ownClass($one)[2] ?? null) continue;
            foreach ($node->getProperties() as $group) foreach ($group->props as $prop) {
                if ((string)$prop->name!==$name) continue;
                must(!$group->isStatic() && $prop->default && $this->literalValue($prop->default),$at,'a property of a page object without a value');
                return $this->cloned($prop->default);
            }
            foreach ($node->getTraitUses() as $use) foreach ($use->traits as $trait) $pending[] = (string)$trait;
            if ($node instanceof T\Class_ && $node->extends) $pending[] = (string)$node->extends;
        }
        throw new DomainException('line '.$at->getStartLine().' unknown property '.$name.' of '.$class);
    }

    // The properties that hold the page: the promoted parameters with its type.
    private array $pageFields = [];
    private function isPageField(string $class, string $name): bool
    {
        if (!isset($this->pageFields[$class])) {
            $this->pageFields[$class] = [];
            for ($owner=$class; $owner!==null; $owner=$node->extends ? (string)$node->extends : null) {
                $node = $this->ownClass($owner)[2] ?? null;
                if (!$node instanceof T\Class_) break;
                foreach ($node->getMethod('__construct')?->params ?? [] as $param) {
                    $type = $param->type instanceof PhpParser\Node\NullableType ? $param->type->type : $param->type;
                    $types = $type instanceof PhpParser\Node\UnionType ? $type->types : [$type];
                    if ($param->isPromoted() && array_any($types,static fn($one)=>$one instanceof Name && in_array(ltrim((string)$one->getAttribute('resolvedName',$one),'\\'),self::PAGE_CLASSES,true)))
                        $this->pageFields[$class][$param->var->name] = true;
                }
            }
        }
        return isset($this->pageFields[$class][$name]);
    }

    // `$this->playwrightPage()`, a method that only gives the page of Playwright, is that page.
    private function playwrightMethod(string $class, string $name): bool
    {
        $entry = $this->methodTable($class)[strtolower($name)] ?? null;
        $stmts = array_values(array_filter($entry['method']->stmts ?? [],static fn($stmt)=>!$stmt instanceof T\Nop));
        if (count($stmts)===2 && $stmts[0] instanceof T\Expression && $stmts[0]->expr instanceof E\Assign && $stmts[1] instanceof T\Return_ &&
            $stmts[1]->expr instanceof E\Variable && $stmts[0]->expr->var instanceof E\Variable && $stmts[1]->expr->name===$stmts[0]->expr->var->name) $x = $stmts[0]->expr->expr;
        else $x = count($stmts)===1 && $stmts[0] instanceof T\Return_ ? $stmts[0]->expr : null;
        return $x instanceof E\MethodCall && $x->name instanceof Identifier && strtolower((string)$x->name)==='page' && !$x->args && !$entry['method']->params &&
            $x->var instanceof E\PropertyFetch && $x->var->var instanceof E\Variable && $x->var->var->name==='this' && $x->var->name instanceof Identifier && $this->isPageField($class,(string)$x->var->name);
    }
}
