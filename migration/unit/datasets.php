<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier, ArrayItem};

// Expand finite dataset expressions as syntax. Nothing from a test or its
// application is loaded during discovery, including collection callbacks.
trait UnitDatasetExpressions
{
    private array $datasetLocals = [];
    private array $datasetFiles = []; // the parsed Datasets.php and Datasets/*.php of each folder

    // dataset('name', ...) of the Datasets.php and Datasets/ of the test's folder, or of the closest folder
    // above it, as Pest finds it. A row keeps the imports of its file.
    private function folderDataset(string $name): ?E
    {
        if ($this->sourcePath===null || ($at=strrpos($path=realpath($this->sourcePath) ?: $this->sourcePath,'/tests/'))===false) return null;
        for ($folder=dirname($path); strlen($folder)>=$at+6; $folder=dirname($folder)) {
            [$read,$asked] = $this->datasetFiles[$folder] ??= $this->readDatasets($folder);
            // A file that is written here later can have the name that a folder above gives now.
            $this->lookups += $asked;
            foreach ($read as [$file,$hash,$datasets]) {
                if (!isset($datasets[$name])) continue;
                $this->sourceHashes['dataset:'.substr($file,$at+1)] = $hash;
                return $datasets[$name];
            }
        }
        return null;
    }

    private function readDatasets(string $folder): array
    {
        global $parser;
        $files = is_file("$folder/Datasets.php") ? ["$folder/Datasets.php"] : [];
        if (is_dir("$folder/Datasets")) foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$folder/Datasets",FilesystemIterator::SKIP_DOTS)) as $file)
            if ($file->isFile() && !$file->isLink() && $file->getExtension()==='php') $files[] = $file->getPathname();
        sort($files);
        $found = $hashes = [];
        foreach ($files as $file) {
            $source = $this->readSource($file,$file);
            $hashes[$file] = hash('sha256',$source);
            try {
                $tree = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\NameResolver))->traverse($parser->parse($source) ?? []);
            } catch (PhpParser\Error) { continue; }
            $datasets = [];
            foreach ($tree as $stmt)
                if ($stmt instanceof T\Expression && $stmt->expr instanceof E\FuncCall && $stmt->expr->name instanceof Name &&
                    (string)$stmt->expr->name==='dataset' && count($stmt->expr->args)===2 &&
                    ($stmt->expr->args[0]->value ?? null) instanceof S\String_ && isset($stmt->expr->args[1]->value))
                    $datasets[$stmt->expr->args[0]->value->value] = $stmt->expr->args[1]->value;
            $found[] = [$file,$hashes[$file],$datasets];
        }
        $own = $hashes["$folder/Datasets.php"] ?? null;
        unset($hashes["$folder/Datasets.php"]);
        return [$found,["$folder/Datasets.php"=>$own,"$folder/Datasets/"=>is_dir("$folder/Datasets") ? self::folderDigest("$folder/Datasets",$hashes) : null]];
    }

    // function () { $draft = ['title' => 'x']; return ['a post' => [$draft]]; }: the rows with each
    // variable in its place. Only constant values, which give the same wherever they are read.
    private function inlineProvider($table)
    {
        if (!$table instanceof E\Closure || $table->params || $table->uses || $table->byRef || $table->attrGroups || count($table->stmts)<2 ||
            ($table->returnType && !($table->returnType instanceof Identifier && (string)$table->returnType==='array'))) return $table;
        $body = $table->stmts;
        $last = array_pop($body);
        if (!$last instanceof T\Return_ || !$last->expr instanceof E\Array_) return $table;
        $values = [];
        $constant = static fn(E $x): bool => !(new PhpParser\NodeFinder)->findFirst([$x],static fn($n)=>$n instanceof E &&
            !($n instanceof E\Array_ || $n instanceof PhpParser\Node\Scalar || $n instanceof E\ConstFetch || $n instanceof E\ClassConstFetch ||
                $n instanceof E\BinaryOp\Concat || $n instanceof E\UnaryMinus));
        $inline = static function (E $x) use (&$values): E {
            return (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,new class($values) extends PhpParser\NodeVisitorAbstract {
                public function __construct(private array $values) {}
                public function leaveNode(PhpParser\Node $node) {
                    return $node instanceof E\Variable && is_string($node->name) ? $this->values[$node->name] ?? null : null;
                }
            }))->traverse([$x])[0];
        };
        foreach ($body as $stmt) {
            if ($stmt instanceof T\Nop) continue;
            $set = $stmt instanceof T\Expression ? $stmt->expr : null;
            if (!$set instanceof E\Assign || !$set->var instanceof E\Variable || !is_string($set->var->name) || isset($values[$set->var->name])) return $table;
            $value = $inline($set->expr);
            if (!$constant($value)) return $table;
            $values[$set->var->name] = $value;
        }
        return $inline($last->expr);
    }

    private function arrayFixtureHelper(string $name,array $path=[]): bool
    {
        $entry = $this->helpers[$name] ?? null;
        if (!$entry || $entry[1]!==null || isset($path[$name]) || count($path)>=6) return false;
        $fn = $entry[0];
        if (!$fn instanceof T\Function_ || $fn->byRef || $fn->attrGroups ||
            !$fn->returnType instanceof Identifier || (string)$fn->returnType!=='array') return false;
        $path[$name] = true;
        foreach ($fn->params as $param) if ($param->byRef || $param->variadic || $param->attrGroups) return false;
        $body = $fn->stmts;
        $last = array_pop($body);
        if (!$last instanceof T\Return_ || !$last->expr instanceof E\Array_) return false;
        foreach ($body as $stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign ||
                !$stmt->expr->var instanceof E\Variable || !$this->literalValue($stmt->expr->expr)) return false;
        }
        foreach ((new PhpParser\NodeFinder)->findInstanceOf($last->expr,E::class) as $expr) {
            if ($expr instanceof E\Array_ || $expr instanceof S\String_ || $expr instanceof S\Int_ ||
                $expr instanceof S\Float_ || $expr instanceof E\ConstFetch || $expr instanceof E\Ternary ||
                $expr instanceof E\BinaryOp\Identical || $expr instanceof E\BinaryOp\BooleanAnd ||
                $expr instanceof E\BooleanNot || $expr instanceof E\Variable && is_string($expr->name)) continue;
            if ($expr instanceof E\BinaryOp\Mul || $expr instanceof E\BinaryOp\Div ||
                ($expr instanceof E\PropertyFetch && $expr->var instanceof E\Variable &&
                    $expr->name instanceof Identifier && (string)$expr->name==='value') ||
                ($expr instanceof E\Cast\String_ && $this->datasetBuilder($expr->expr)) ||
                ($expr instanceof E\StaticCall && $this->datasetBuilder($expr))) continue;
            if ($expr instanceof E\FuncCall && $expr->name instanceof Name && $expr->name->isUnqualified() &&
                (called($expr,['in_array','round']) || $this->arrayFixtureHelper((string)$expr->name,$path))) continue;
            return false;
        }
        return true;
    }

    private function projectRow(E $fn, array $values): E
    {
        must($fn instanceof E\ArrowFunction && !$fn->byRef && !$fn->attrGroups &&
            count($fn->params)>=count($values),$fn,'dataset projection');
        $bindings = [];
        foreach ($fn->params as $i=>$param) {
            must(!$param->byRef && !$param->variadic && !$param->attrGroups &&
                $param->var instanceof E\Variable && is_string($param->var->name),$param,'dataset parameter');
            $value = $values[$i] ?? $param->default;
            must($value instanceof E,$param,'missing projection value');
            must($this->literalParameter($param->type,$value) ||
                ($value->hasAttribute('enumLabel') && $param->type instanceof Name &&
                    $this->name($param->type,true)===$this->name($value->class,true)) ||
                ($value instanceof E\ClassConstFetch && !$value->hasAttribute('enumLabel') && $param->type instanceof Identifier &&
                    (string)$param->type==='int'),$param,'dataset projection type');
            $bindings[$param->var->name] = $value;
        }
        $visitor = new class($bindings,$this->name(...)) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array $bindings,private Closure $resolve) {}
            public function enterNode(PhpParser\Node $node) {
                must(!$node instanceof E\Closure && (!$node instanceof E\ArrowFunction ||
                    (!$node->params && !$node->attrGroups && !$node->byRef && called($node->expr,['__','trans']))),
                    $node,'nested projection');
                if ($node instanceof E\Variable) {
                    must(is_string($node->name) && isset($this->bindings[$node->name]),$node,'captured dataset variable');
                    return clone $this->bindings[$node->name];
                }
                return null;
            }
            public function leaveNode(PhpParser\Node $node) {
                if ($node instanceof E\PropertyFetch && $node->var->hasAttribute('enumLabel') &&
                    $node->name instanceof Identifier && (string)$node->name==='value' &&
                    $node->var->getAttribute('backingScalar')) return clone $node->var->getAttribute('backingScalar');
                if ($node instanceof E\BinaryOp\Concat && $node->left instanceof S\String_ &&
                    $node->right instanceof S\String_) return new S\String_($node->left->value.$node->right->value);
                if (called($node,['class_basename']) && count($node->args)===1 &&
                    ($class=$node->args[0]->value ?? null) instanceof E\ClassConstFetch &&
                    $class->class instanceof Name && $class->name instanceof Identifier && (string)$class->name==='class')
                    return new S\String_(basename(str_replace('\\','/',($this->resolve)($class->class,true))));
                if (!$node instanceof S\InterpolatedString) return null;
                $text = '';
                foreach ($node->parts as $part) {
                    must($part instanceof S\String_ || $part instanceof S\Int_ ||
                        $part instanceof PhpParser\Node\InterpolatedStringPart,$part,'dataset interpolation');
                    $text .= $part->value;
                }
                return new S\String_($text,$node->getAttributes());
            }
        };
        $tree = new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor(),$visitor);
        $result = $tree->traverse([$fn->expr])[0];
        must($this->literalParameter($fn->returnType,$result) ||
            ($fn->returnType instanceof Identifier && (string)$fn->returnType==='array' &&
                ($this->indexedBuilder($result,true) || ($result instanceof E\Array_ && $this->datasetBuilder($result)))),$fn,'dataset projection result');
        return $result;
    }

    // Same-scope dataset helpers can share a closure among named rows.
    // Substitute its syntax only. A capture or reassignment needs review.
    private function closureRows(E $expr): ?E\Array_
    {
        if (!$expr instanceof E\FuncCall || !$expr->name instanceof Name ||
            !$expr->name->isUnqualified() || $expr->args) return null;
        $entry = $this->helpers[(string)$expr->name] ?? null;
        if (!$entry || $entry[1]!==null) return null;
        $fn = $entry[0];
        if ($fn->params || $fn->attrGroups || $fn->byRef || count($fn->stmts)!==2 ||
            !$fn->returnType instanceof Identifier || (string)$fn->returnType!=='array') return null;
        [$first,$last] = $fn->stmts;
        if (!$first instanceof T\Expression || !($assign=$first->expr) instanceof E\Assign ||
            !$assign->var instanceof E\Variable || !is_string($assign->var->name) ||
            !$assign->expr instanceof E\Closure || $assign->expr->uses ||
            !$last instanceof T\Return_ || !$last->expr instanceof E\Array_) return null;
        $visitor = new class($assign) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private E\Assign $assign) {}
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof E\Closure) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                if ($node instanceof E\Variable && $node->name===$this->assign->var->name) return clone $this->assign->expr;
                return null;
            }
        };
        $tree = new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor(),$visitor);
        return $tree->traverse([$last->expr])[0];
    }

    // Evaluate the small, closed subset of predicates used by named enum
    // providers. The case list and the method bodies come from the same
    // hashed declaration. Unknown syntax never defaults to a truth value.
    // Evaluate only enum lists made of explicit cases and finite list spreads.
    private function enumList(T\Enum_ $enum,E\Array_ $items,array $stack=[]): array
    {
        $names=[];
        foreach ($items->items as $item) {
            must($item && !$item->byRef && !$item->key,$items,'enum list item');
            $value=$item->value;
            if ($item->unpack) {
                must($value instanceof E\StaticCall && $value->class instanceof Name && (string)$value->class==='self' &&
                    $value->name instanceof Identifier && !$value->args,$value,'enum list spread');
                array_push($names,...$this->enumListMethod($enum,(string)$value->name,$stack));
                continue;
            }
            must($value instanceof E\ClassConstFetch && $value->class instanceof Name && (string)$value->class==='self' &&
                $value->name instanceof Identifier,$value,'enum case reference');
            must(array_filter($enum->stmts,static fn($stmt)=>$stmt instanceof T\EnumCase &&
                (string)$stmt->name===(string)$value->name)!==[],$value,'expected declared enum case');
            $names[]=(string)$value->name;
        }
        return $names;
    }

    private function enumListMethod(T\Enum_ $enum,string $name,array $stack): array
    {
        $method=$enum->getMethod($name);
        must($method && !isset($stack[$name]) && count($stack)<8 && $method->isStatic() &&
            $method->isPublic() && !$method->params && !$method->byRef && count($method->stmts ?? [])===1 &&
            $method->stmts[0] instanceof T\Return_ && $method->stmts[0]->expr instanceof E\Array_,
            $enum,'static enum list');
        $stack[$name]=true;
        return $this->enumList($enum,$method->stmts[0]->expr,$stack);
    }

    private function enumPredicate(E $expr,E\ClassConstFetch $case,string $param,bool $internal=false): int|bool|string
    {
        $class = ltrim($this->name($case->class,true),'\\');
        $enum = $this->enumSources[$class][1];
        $evaluate = fn(E $e)=>$this->enumPredicate($e,$case,$param,$internal);
        if ($expr instanceof E\Variable && $expr->name===$param) return (string)$case->name;
        if ($internal && $expr instanceof E\ConstFetch && in_array((string)$expr->name,['true','false'],true))
            return (string)$expr->name==='true';
        if ($expr instanceof S\Int_) return $expr->value;
        if ($expr instanceof E\ClassConstFetch && $expr->class instanceof Name && $expr->name instanceof Identifier &&
            ($internal ? (string)$expr->class==='self' : ltrim($this->name($expr->class,true),'\\')===$class)) {
            foreach ($enum->stmts as $stmt) {
                if ($stmt instanceof T\EnumCase && (string)$stmt->name===(string)$expr->name) return (string)$stmt->name;
            }
        }
        if (!$internal && called($expr,['in_array'])) {
            [$needle,$list,$strict]=argsOf($expr,3);
            must($list instanceof E\Array_ && $strict instanceof E\ConstFetch && (string)$strict->name==='true',
                $expr,'strict enum membership');
            $names=[];
            foreach ($list->items as $item) {
                must($item && !$item->key && !$item->unpack && !$item->byRef && $item->value instanceof E\ClassConstFetch,
                    $list,'enum membership case');
                $names[]=$evaluate($item->value);
            }
            return in_array($evaluate($needle),$names,true);
        }
        if (!$internal && $expr instanceof E\StaticCall && $expr->class instanceof Name &&
            ltrim($this->name($expr->class,true),'\\')===$class && $expr->name instanceof Identifier &&
            ($method=$enum->getMethod((string)$expr->name)) && $method->isPublic() && $method->isStatic() &&
            count($method->params)===1 && !$method->params[0]->byRef && !$method->params[0]->variadic &&
            count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\Return_ &&
            called($method->stmts[0]->expr,['in_array'])) {
            [$arg]=argsOf($expr,1);
            [$normalize,$list,$strict]=argsOf($method->stmts[0]->expr,3);
            must($arg instanceof E\Variable && $arg->name===$param && $strict instanceof E\ConstFetch &&
                (string)$strict->name==='true' && $list instanceof E\StaticCall && $list->class instanceof Name &&
                (string)$list->class==='self' && $list->name instanceof Identifier && !$list->args &&
                $normalize instanceof E\StaticCall && $normalize->class instanceof Name && (string)$normalize->class==='self' &&
                $normalize->name instanceof Identifier,$expr,'enum membership helper');
            [$input]=argsOf($normalize,1);
            $normalizer=$enum->getMethod((string)$normalize->name);
            // The input is already a case. Only the first match arm can be taken.
            must($input instanceof E\Variable && $input->name===$method->params[0]->var->name &&
                $normalizer && $normalizer->isStatic() && count($normalizer->params)===1 &&
                count($normalizer->stmts ?? [])===1 && $normalizer->stmts[0] instanceof T\Return_ &&
                ($match=$normalizer->stmts[0]->expr) instanceof E\Match_ &&
                $match->cond instanceof E\ConstFetch && (string)$match->cond->name==='true' &&
                ($guard=$match->arms[0]->conds[0] ?? null) instanceof E\Instanceof_ &&
                $guard->class instanceof Name && (string)$guard->class==='self' && $guard->expr instanceof E\Variable &&
                $guard->expr->name===$normalizer->params[0]->var->name && $match->arms[0]->body instanceof E\Variable &&
                $match->arms[0]->body->name===$guard->expr->name,$expr,'identity enum normalization');
            return in_array((string)$case->name,$this->enumListMethod($enum,(string)$list->name,[]),true);
        }
        if ($expr instanceof E\BinaryOp\Identical) return $evaluate($expr->left)===$evaluate($expr->right);
        if ($expr instanceof E\BinaryOp\NotIdentical) return $evaluate($expr->left)!==$evaluate($expr->right);
        if ($expr instanceof E\BooleanNot) return !$evaluate($expr->expr);
        if ($expr instanceof E\BinaryOp\BooleanAnd) return $evaluate($expr->left) && $evaluate($expr->right);
        if (!$internal && $expr instanceof E\MethodCall && !$expr->args && $expr->name instanceof Identifier &&
            $expr->var instanceof E\Variable && $expr->var->name===$param &&
            ($method=$enum->getMethod((string)$expr->name)) && $method->isPublic() && !$method->isStatic() &&
            !$method->params && !$method->byRef && count($method->stmts ?? [])===1 &&
            $method->stmts[0] instanceof T\Return_ && $method->stmts[0]->expr) {
            $result = $this->enumPredicate($method->stmts[0]->expr,$case,'this',true);
            must($method->returnType instanceof Identifier && (string)$method->returnType===get_debug_type($result),
                $expr,'enum predicate type');
            return $result;
        }
        if ($internal && $expr instanceof E\Match_) {
            $subject = $evaluate($expr->cond);
            $default = null;
            foreach ($expr->arms as $arm) {
                if (!$arm->conds) $default = $arm->body;
                foreach ($arm->conds ?? [] as $cond) if ($subject===$evaluate($cond)) return $evaluate($arm->body);
            }
            if ($default) return $evaluate($default);
        }
        throw new DomainException('unsupported enum predicate');
    }

    // A catalog can select cases by a pure match on the case itself.
    // Resolve the returned enum in the declaring file's import scope.
    private function enumCatalog(E $source): ?E\Array_
    {
        if (!$source instanceof E\StaticCall || !$source->class instanceof Name ||
            !$source->name instanceof Identifier || $source->args || (string)$source->name==='cases') return null;
        $class=ltrim($this->name($source->class,true),'\\');
        if (!isset($this->enumSources[$class])) return null;
        [,$enum,$imports]=$this->enumSources[$class];
        $fn=$enum->getMethod((string)$source->name);
        if (!$fn || !$fn->isPublic() || !$fn->isStatic() || $fn->params || $fn->byRef ||
            count($fn->stmts ?? [])!==1 || !$fn->stmts[0] instanceof T\Return_ ||
            !($values=$fn->stmts[0]->expr) || !called($values,['array_values'])) return null;
        [$filter]=argsOf($values,1);
        must(called($filter,['array_filter']),$source,'enum catalog filter');
        [$cases,$predicate]=argsOf($filter,2);
        must($cases instanceof E\StaticCall && $cases->class instanceof Name && (string)$cases->class==='self' &&
            $cases->name instanceof Identifier && (string)$cases->name==='cases' && !$cases->args &&
            $predicate instanceof E\ArrowFunction && !$predicate->byRef && count($predicate->params)===1 &&
            !$predicate->params[0]->byRef && $predicate->params[0]->type instanceof Name &&
            (string)$predicate->params[0]->type==='self' && $predicate->returnType instanceof Identifier &&
            (string)$predicate->returnType==='bool' && ($eq=$predicate->expr) instanceof E\BinaryOp\Identical &&
            ($call=$eq->left) instanceof E\MethodCall && !$call->args && $call->name instanceof Identifier &&
            $call->var instanceof E\Variable && $call->var->name===$predicate->params[0]->var->name,
            $source,'enum catalog predicate');
        $method=$enum->getMethod((string)$call->name);
        must($method && !$method->isStatic() && !$method->params && !$method->byRef &&
            $method->returnType instanceof Name && $method->returnType->isUnqualified() &&
            count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\Return_ &&
            ($match=$method->stmts[0]->expr) instanceof E\Match_ && $match->cond instanceof E\Variable &&
            $match->cond->name==='this',$source,'enum catalog match');
        $type=(string)$method->returnType;
        $result=$imports[strtolower($type)] ?? substr($class,0,strrpos($class,'\\')+1).$type;
        must(isset($this->enumSources[$result]),$source,'indexed catalog result');
        [$this->sourceHashes[$result],$target]=$this->enumSources[$result];
        $read=static function(E $value) use ($type,$target) {
            must($value instanceof E\ClassConstFetch && $value->class instanceof Name &&
                (string)$value->class===$type && $value->name instanceof Identifier,$value,'enum catalog value');
            foreach ($target->stmts as $stmt) if ($stmt instanceof T\EnumCase &&
                (string)$stmt->name===(string)$value->name) return (string)$value->name;
            throw new DomainException('unknown catalog case');
        };
        $wanted=$read($eq->right);
        $map=[];
        $default=null;
        foreach ($match->arms as $arm) {
            $value=$read($arm->body);
            if (!$arm->conds) $default=$value;
            foreach ($arm->conds ?? [] as $cond) {
                must($cond instanceof E\ClassConstFetch && $cond->class instanceof Name &&
                    (string)$cond->class==='self' && $cond->name instanceof Identifier,$cond,'enum catalog key');
                $map[(string)$cond->name] ??= $value;
            }
        }
        $all=clone $source;
        $all->name=new Identifier('cases');
        $rows=$this->enumRows($all);
        $items=[];
        foreach ($rows->items as $item) {
            $value=$map[(string)$item->value->name] ?? $default;
            must($value!==null,$source,'incomplete catalog match');
            if ($value===$wanted) $items[]=$item;
        }
        return new E\Array_($items,$source->getAttributes());
    }

    private function filterCases(E $source,E $filter,bool $reject): E\Array_
    {
        $rows = $this->enumRows($source);
        must($rows!==$source && $filter instanceof E\ArrowFunction && !$filter->byRef && !$filter->attrGroups &&
            count($filter->params)===1 && $filter->returnType instanceof Identifier &&
            (string)$filter->returnType==='bool',$filter,'enum predicate');
        $param = $filter->params[0];
        must(!$param->attrGroups && !$param->byRef && !$param->variadic && !$param->default &&
            $param->type instanceof Name && $this->name($param->type,true)===$this->name($source->class,true),
            $param,'enum predicate parameter');
        $items = [];
        foreach ($rows->items as $item) {
            $match = $this->enumPredicate($filter->expr,$item->value,$param->var->name);
            must(is_bool($match),$filter,'boolean enum predicate');
            if ($match!==$reject) $items[] = $item;
        }
        return new E\Array_($items,$source->getAttributes());
    }

    // Fold two finite provider loops into the named rows they append.
    private array $definitionSources=[];

    private function definitionName(Name $name,string $scope,array $imports): string
    {
        if ($name instanceof Name\FullyQualified) return (string)$name;
        must($name->isUnqualified(),$name,'definition alias');
        return $imports[strtolower((string)$name)] ?? substr($scope,0,strrpos($scope,'\\')+1).$name;
    }

    private function definitionValue(string $name,string $getter,E $source): array
    {
        for ($depth=0;$depth<8;$depth++) {
            must(isset($this->definitionSources[$name]),$source,'indexed definition '.$name);
            [$this->sourceHashes[$name],$node,$imports]=$this->definitionSources[$name];
            must(!$node->getMethod('__construct'),$source,'definition constructor');
            if ($method=$node->getMethod($getter)) {
                must($method->isPublic() && !$method->isStatic() && !$method->params &&
                    count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\Return_ &&
                    ($value=$method->stmts[0]->expr),$source,'literal definition getter');
                if ($value instanceof E\ClassConstFetch && $value->class instanceof Name &&
                    (string)$value->class==='self' && $value->name instanceof Identifier) {
                    foreach ($node->getConstants() as $decl) foreach ($decl->consts as $constant)
                        if ((string)$constant->name===(string)$value->name) return [$constant->value,$name,$imports];
                }
                return [$value,$name,$imports];
            }
            must($node->extends,$source,'missing definition getter');
            $name=$this->definitionName($node->extends,$name,$imports);
        }
        throw new DomainException('definition inheritance depth');
    }

    // Expand a closed registry of constructor-free definitions. Validate
    // every member, including excluded rows, before returning a dataset.
    private function registryDataset(E\Closure $fn): ?E\Array_
    {
        [$init,$loop,$end]=$fn->stmts;
        if (!$loop instanceof T\Foreach_ || !$loop->expr instanceof E\StaticCall ||
            !$loop->expr->class instanceof Name || !$loop->expr->name instanceof Identifier ||
            (string)$loop->expr->name!=='kinds' || $loop->expr->args) return null;
        $class=ltrim($this->name($loop->expr->class,true),'\\');
        if (!isset($this->definitionSources[$class])) return null;
        [$this->sourceHashes[$class],$registry,$imports]=$this->definitionSources[$class];
        $pp=new PhpParser\PrettyPrinter\Standard;
        must(!$loop->keyVar && !$loop->byRef && $loop->valueVar instanceof E\Variable &&
            is_string($key=$loop->valueVar->name) && $end instanceof T\Return_ && $end->expr instanceof E\Variable &&
            is_string($table=$end->expr->name) && $key!==$table && $pp->prettyPrint([$init])==='$'.$table.' = [];' &&
            count($loop->stmts)===1 && ($if=$loop->stmts[0]) instanceof T\If_ && !$if->else && !$if->elseifs &&
            $pp->prettyPrint($if->stmts)==='$'.$table.'[$'.$key.'] = [$'.$key.'];' &&
            $if->cond instanceof E\MethodCall && $if->cond->name instanceof Identifier &&
            $if->cond->var instanceof E\MethodCall && $if->cond->var->name instanceof Identifier &&
            $pp->prettyPrintExpr($if->cond)===$loop->expr->class.'::get($'.$key.')->'.$if->cond->var->name.'()->'.$if->cond->name.'()',
            $fn,'filtered registry provider');
        $load=$registry->getMethod('load');
        $all=$registry->getMethod('all');
        $get=$registry->getMethod('get');
        must($load && $all && $get && $load->isStatic() && !$load->params &&
            str_contains($pp->prettyPrint($all->stmts),'self::load()') &&
            str_contains($pp->prettyPrint($registry->getMethod('kinds')->stmts),'array_keys(self::all())') &&
            str_contains($pp->prettyPrint($get->stmts),'return $definitions[$kind];') &&
            str_contains($pp->prettyPrint($load->stmts),'$collected[$instance->getKind()] = $instance;'),
            $fn,'registry mapping');
        $items=$seen=[];
        foreach ($load->stmts as $stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign ||
                !$stmt->expr->var instanceof E\Variable || $stmt->expr->var->name!=='candidates' ||
                !$stmt->expr->expr instanceof E\Array_) continue;
            foreach ($stmt->expr->expr->items as $item) {
                must($item && !$item->unpack && !$item->byRef && !$item->key && $item->value instanceof E\ClassConstFetch &&
                    $item->value->class instanceof Name && (string)$item->value->name==='class',$fn,'registry member');
                $member=$this->definitionName($item->value->class,$class,$imports);
                [$label]=$this->definitionValue($member,'getKind',$fn);
                [$system,$scope,$aliases]=$this->definitionValue($member,(string)$if->cond->var->name,$fn);
                must($label instanceof S\String_ && !isset($seen[$label->value]) &&
                    $system instanceof E\ClassConstFetch && $system->class instanceof Name &&
                    $system->name instanceof Identifier,$fn,'registry kind');
                $seen[$label->value]=true;
                $enum=$this->definitionName($system->class,$scope,$aliases);
                must(isset($this->enumSources[$enum]),$fn,'indexed registry enum');
                [$this->sourceHashes[$enum],$node]=$this->enumSources[$enum];
                $case=new E\ClassConstFetch(new Name\FullyQualified($enum),$system->name);
                $predicate=new E\MethodCall(new E\Variable('case'),$if->cond->name);
                $include=$this->enumPredicate($predicate,$case,'case');
                must(is_bool($include),$fn,'boolean registry predicate');
                if ($include) $items[]=new ArrayItem(new E\Array_([new ArrayItem($label)]),$label);
            }
        }
        must($items,$fn,'empty registry selection');
        return new E\Array_($items,$fn->getAttributes());
    }

    private function loopDataset(E $expr): ?E\Array_
    {
        $fn = $expr;
        if ($expr instanceof E\FuncCall && $expr->name instanceof Name && $expr->name->isUnqualified() && !$expr->args) {
            [$fn,$imports] = $this->helpers[(string)$expr->name] ?? [null,null];
            if (!$fn instanceof T\Function_ || $imports!==null) return null;
        } elseif (!$expr instanceof E\Closure || $expr->uses) return null;
        if ($fn->params || $fn->attrGroups || $fn->byRef || !$fn->returnType instanceof Identifier ||
            (string)$fn->returnType!=='array' || !in_array(count($fn->stmts),[3,4],true)) return null;
        if ($fn instanceof E\Closure && count($fn->stmts)===3 && ($rows=$this->registryDataset($fn))) return $rows;
        $body = $fn->stmts;
        $end = array_pop($body);
        $outer = array_pop($body);
        $init = array_pop($body);
        if (!$outer instanceof T\Foreach_ || count($outer->stmts)!==1 ||
            !($inner=$outer->stmts[0]) instanceof T\Foreach_ || count($inner->stmts)!==1 ||
            !$inner->stmts[0] instanceof T\Expression || !($write=$inner->stmts[0]->expr) instanceof E\Assign ||
            !$write->var instanceof E\ArrayDimFetch || !$write->var->dim || !$write->var->var instanceof E\Variable ||
            !$write->expr instanceof E\Array_ || !$end instanceof T\Return_ || !$end->expr instanceof E\Variable ||
            !$init instanceof T\Expression || !$init->expr instanceof E\Assign || !$init->expr->var instanceof E\Variable ||
            !$init->expr->expr instanceof E\Array_ || $init->expr->expr->items ||
            $init->expr->var->name!==$end->expr->name || $write->var->var->name!==$end->expr->name ||
            $inner->keyVar || $inner->byRef || !$inner->valueVar instanceof E\Variable ||
            $outer->keyVar || $outer->byRef) return null;
        $source = $outer->expr;
        if ($body) {
            $first = $body[0];
            if (!$source instanceof E\Variable || !$first instanceof T\Expression || !$first->expr instanceof E\Assign ||
                !$first->expr->var instanceof E\Variable || $first->expr->var->name!==$source->name) return null;
            $source = $first->expr->expr;
        }
        if (!$source instanceof E\Array_) return null;
        $result = [];
        foreach ($source->items as $item) {
            must($item && !$item->key && !$item->unpack && !$item->byRef,$source,'indexed outer row');
            $bindings = [];
            if ($outer->valueVar instanceof E\List_) {
                must($item->value instanceof E\Array_ && count($item->value->items)===count($outer->valueVar->items),
                    $outer,'outer row arity');
                foreach ($outer->valueVar->items as $i=>$target) {
                    $cell = $item->value->items[$i];
                    must($target && !$target->key && !$target->byRef && $target->value instanceof E\Variable &&
                        is_string($target->value->name) && $cell && !$cell->key && !$cell->byRef && !$cell->unpack,
                        $outer,'outer row cell');
                    $bindings[$target->value->name] = $cell->value;
                }
            } elseif ($outer->valueVar instanceof E\Variable && $item->value instanceof S\String_) {
                $bindings[$outer->valueVar->name] = $item->value;
            } else return null;
            if ($inner->expr instanceof E\Variable && isset($bindings[$inner->expr->name])) {
                $input = $bindings[$inner->expr->name];
                $entries = $this->enumRows($input);
                if ($entries===$input) return null;
                unset($bindings[$inner->expr->name]);
            } else $entries = $this->datasetTable($inner->expr);
            if (!$entries instanceof E\Array_) return null;
            foreach ($entries->items as $entry) {
                must($entry && !$entry->key && !$entry->unpack && !$entry->byRef && count($result)<4096,
                    $inner,'finite inner row');
                $bindings[$inner->valueVar->name] = $entry->value;
                $params = [];
                foreach ($bindings as $name=>$value) {
                    must($value instanceof S\String_ || $value->hasAttribute('enumLabel') ||
                        ($value instanceof E\ClassConstFetch && $value->class instanceof Name &&
                        $value->name instanceof Identifier && (string)$value->name==='class'),$value,'provider literal');
                    $params[] = new PhpParser\Node\Param(new E\Variable($name));
                }
                $projection = new E\ArrowFunction(['params'=>$params,'expr'=>$write->expr]);
                $row = $this->projectRow($projection,array_values($bindings));
                $projection->expr = $write->var->dim;
                $key = $this->projectRow($projection,array_values($bindings));
                must($key instanceof S\String_,$key,'provider label');
                $result[] = new ArrayItem($row,$key);
            }
        }
        return new E\Array_($result,$expr->getAttributes());
    }

    // Resolve a recursive enum-file provider only inside an opt-in
    // source tree. Match declarations textually, including misnamed files:
    // the test itself checks whether the declared class can be loaded.
    private function enumFileRows(array $tree): array
    {
        foreach ($tree as $i=>$loop) {
            if (!$loop instanceof T\Foreach_ || $i<3 || $loop->keyVar || $loop->byRef ||
                !$loop->expr instanceof E\Variable || !$loop->valueVar instanceof E\Variable ||
                count($loop->stmts)!==6) continue;
            $dir=$tree[$i-3]->expr ?? null;
            $files=$tree[$i-2]->expr ?? null;
            $table=$tree[$i-1]->expr ?? null;
            if (!$dir instanceof E\Assign || !$dir->var instanceof E\Variable || !called($dir->expr,['realpath']) ||
                !($path=$dir->expr->args[0]->value ?? null) instanceof E\BinaryOp\Concat ||
                !$path->left instanceof S\String_ || !$path->left->getAttribute('sourceDirectory') ||
                !$path->right instanceof S\String_ || !$files instanceof E\Assign || !$files->var instanceof E\Variable ||
                $files->var->name!==$loop->expr->name || !$table instanceof E\Assign || !$table->var instanceof E\Variable ||
                !$table->expr instanceof E\Array_ || $table->expr->items) continue;
            $root=realpath($path->left->value.$path->right->value);
            if (!$root || !isset($this->indexedTrees[$root])) continue;
            $printer=new PhpParser\PrettyPrinter\Standard;
            $folder='$'.$dir->var->name;
            $pipeline=$printer->prettyPrintExpr($files->expr);
            $expected=$folder." === false ? [] : collect(new RecursiveIteratorIterator(new RecursiveDirectoryIterator(".
                $folder.")))->filter(fn(SplFileInfo \$f) => \$f->isFile() && \$f->getExtension() === 'php')".
                '->map(fn(SplFileInfo $f) => $f->getPathname())->values()->all()';
            if ($pipeline!==$expected) continue;
            [$read,$namespace,$enum,$fq,$short,$append]=$loop->stmts;
            if (!$read instanceof T\Expression || !$read->expr instanceof E\Assign ||
                !$read->expr->var instanceof E\Variable || !called($read->expr->expr,['file_get_contents']) ||
                !$namespace instanceof T\If_ || !$enum instanceof T\If_ ||
                !$fq instanceof T\Expression || !$fq->expr instanceof E\Assign || !$fq->expr->var instanceof E\Variable ||
                !$short instanceof T\Expression || !$short->expr instanceof E\Assign || !$short->expr->var instanceof E\Variable ||
                !$append instanceof T\Expression || !$append->expr instanceof E\Assign) continue;
            [$input]=argsOf($read->expr->expr,1);
            if (!$input instanceof E\Variable || $input->name!==$loop->valueVar->name) continue;
            $matches=[];
            foreach ([$namespace,$enum] as $idx=>$if) {
                if ($if->else || $if->elseifs || count($if->stmts)!==1 || !$if->stmts[0] instanceof T\Continue_ ||
                    $if->stmts[0]->num || !$if->cond instanceof E\BooleanNot ||
                    !called($if->cond->expr,['preg_match'])) continue 2;
                [$pattern,$content,$output]=argsOf($if->cond->expr,3);
                if (!$pattern instanceof S\String_ || $pattern->value!==['/^namespace\s+(.+);/m','/^enum\s+(\w+)/m'][$idx] ||
                    !$content instanceof E\Variable || $content->name!==$read->expr->var->name ||
                    !$output instanceof E\Variable) continue 2;
                $matches[]='$'.$output->name.'[1]';
            }
            $strip=$short->expr->expr;
            if ($printer->prettyPrintExpr($fq->expr->expr)!=='trim('.$matches[0].") . '\\\\' . ".$matches[1] ||
                !$strip instanceof E\StaticCall || !$strip->class instanceof Name || !$strip->name instanceof Identifier ||
                (string)$strip->name!=='after' || (string)$strip->class!=='Str' ||
                $printer->prettyPrintExpr($append->expr)!=='$'.$table->var->name.'[] = [$'.$short->expr->var->name.
                    ', $'.$fq->expr->var->name.', $'.$input->name.']') continue;
            [$class,$prefix]=argsOf($strip,2);
            if (!$class instanceof E\Variable || $class->name!==$fq->expr->var->name ||
                !$prefix instanceof S\String_ || $prefix->value==='') continue;
            $rows=[];
            $this->listedSources[$this->treeNames[$root]]=$this->indexedTrees[$root];
            foreach ($this->indexedTrees[$root] as $file) {
                $text=file_get_contents($file);
                if (!preg_match('/^namespace\s+(.+);/m',$text,$ns) || !preg_match('/^enum\s+(\w+)/m',$text,$ident)) continue;
                $name=trim($ns[1]).'\\'.$ident[1];
                $this->sourceHashes[$name]=hash('sha256',$text);
                $label=explode($prefix->value,$name,2)[1] ?? $name;
                $rows[]=new ArrayItem(new E\Array_(array_map(static fn($v)=>new ArrayItem(new S\String_($v)),[$label,$name,$file])));
            }
            array_splice($tree,$i-3,4,[new T\Expression(new E\Assign($dir->var,new S\String_($root))),
                new T\Expression(new E\Assign($table->var,new E\Array_($rows)))]);
            break;
        }
        return $tree;
    }

    private function staticMapRows(E $expr): ?E\Array_
    {
        if ($expr instanceof E\MethodCall && $expr->name instanceof Identifier && (string)$expr->name==='all' &&
            !$expr->args && ($map=$expr->var) instanceof E\MethodCall && $map->name instanceof Identifier &&
            (string)$map->name==='map' && called($map->var,['collect']) && count($map->args)===1) {
            [$constant]=argsOf($map->var,1);
            [$fn]=argsOf($map,1);
            if (!$constant instanceof E\ClassConstFetch || !$constant->class instanceof Name ||
                !$constant->name instanceof Identifier || !$fn instanceof E\ArrowFunction ||
                !$fn->expr instanceof E\Array_) return null;
            $name=ltrim($this->name($constant->class,true),'\\');
            if (!isset($this->datasetModels[$name])) return null;
            [$hash,$model]=$this->datasetModels[$name];
            foreach ($model->getConstants() as $decl) foreach ($decl->consts as $c) {
                if (!$decl->isPublic() || (string)$c->name!==(string)$constant->name || !$c->value instanceof E\Array_) continue;
                $rows=[];
                foreach ($c->value->items as $item) {
                    must($item && !$item->unpack && !$item->byRef && $item->key instanceof S\String_ &&
                        $item->value instanceof S\String_,$expr,'literal model map');
                    $rows[]=new ArrayItem($this->projectRow($fn,[$item->value,$item->key]),$item->key);
                }
                $this->sourceHashes[$name]=$hash;
                return new E\Array_($rows);
            }
        }
        if (!$expr instanceof E\StaticCall || !$expr->class instanceof Name || !$expr->name instanceof Identifier ||
            count($expr->args)!==1 || !($value=$expr->args[0]->value ?? null) instanceof E\ClassConstFetch ||
            !$value->class instanceof Name || !$value->name instanceof Identifier) return null;
        $name=ltrim($this->name($expr->class,true),'\\');
        if (!isset($this->datasetModels[$name])) return null;
        [$hash,$model,$imports]=$this->datasetModels[$name];
        $fn=$model->getMethod((string)$expr->name);
        if (!$fn || !$fn->isStatic() || !$fn->isPublic() || count($fn->params)!==1 || $fn->params[0]->byRef ||
            count($fn->stmts ?? [])!==1 || !$fn->stmts[0] instanceof T\Return_ ||
            !called($fn->stmts[0]->expr,['array_keys'])) return null;
        [$filter]=argsOf($fn->stmts[0]->expr,1);
        if (!called($filter,['array_filter'])) return null;
        [$source,$match]=argsOf($filter,2);
        if (!$source instanceof E\ClassConstFetch || !$source->class instanceof Name || (string)$source->class!=='self' ||
            !$source->name instanceof Identifier || !$match instanceof E\ArrowFunction || count($match->params)!==1 ||
            !$match->expr instanceof E\BinaryOp\Identical || !$match->expr->left instanceof E\Variable ||
            !$match->expr->right instanceof E\Variable || $match->expr->left->name!==$match->params[0]->var->name ||
            $match->expr->right->name!==$fn->params[0]->var->name) return null;
        $enum=ltrim($this->name($value->class,true),'\\');
        foreach ($model->getConstants() as $decl) foreach ($decl->consts as $c) {
            if ((string)$c->name!==(string)$source->name || !$c->value instanceof E\Array_) continue;
            $rows=[];
            foreach ($c->value->items as $item) {
                must($item && !$item->unpack && !$item->byRef && $item->key instanceof S\String_ &&
                    ($case=$item->value) instanceof E\ClassConstFetch && $case->name instanceof Identifier &&
                    $case->class instanceof Name && ($imports[strtolower((string)$case->class)] ?? null)===$enum,
                    $expr,'literal enum map');
                if ((string)$case->name===(string)$value->name) $rows[]=new ArrayItem($item->key);
            }
            $this->sourceHashes[$name]=$hash;
            return new E\Array_($rows);
        }
        return null;
    }

    // The named rows of a generator made of loops over literal lists.
    private function generatorRows(array $stmts, array $bindings = [], int $limit = 1024): ?array
    {
        $rows = [];
        foreach ($stmts as $stmt) {
            if ($stmt instanceof T\Foreach_) {
                if ($stmt->byRef || !$stmt->valueVar instanceof E\Variable || !is_string($stmt->valueVar->name) ||
                    ($stmt->keyVar && (!$stmt->keyVar instanceof E\Variable || !is_string($stmt->keyVar->name))) ||
                    !$stmt->expr instanceof E\Array_ || !$this->literalValue($stmt->expr)) return null;
                $keyed = count(array_filter($stmt->expr->items,static fn($item)=>(bool)$item->key));
                if ($keyed && $keyed!==count($stmt->expr->items)) return null;
                $seen = [];
                foreach ($stmt->expr->items as $index=>$item) {
                    $key = $item->key ?? new S\Int_($index);
                    // PHP makes integers of these keys, and a repeated one replaces the entry.
                    if ((!$key instanceof S\Int_ && !$key instanceof S\String_) || isset($seen[$key->value]) ||
                        ($key instanceof S\String_ && is_int(array_key_first([$key->value=>true])))) return null;
                    $seen[$key->value] = true;
                    $inner = $bindings;
                    $inner[$stmt->valueVar->name] = $item->value;
                    if ($stmt->keyVar) $inner[$stmt->keyVar->name] = $key;
                    $more = $this->generatorRows($stmt->stmts,$inner,$limit-count($rows));
                    if ($more===null) return null;
                    array_push($rows,...$more);
                }
            } elseif ($stmt instanceof T\Expression && ($yield=$stmt->expr) instanceof E\Yield_ &&
                $yield->key && $yield->value instanceof E\Array_) {
                $params = array_map(static fn($name)=>new PhpParser\Node\Param(new E\Variable($name)),array_keys($bindings));
                [$key,$row] = array_map(fn($part)=>$this->projectRow(new E\ArrowFunction(['params'=>$params,'expr'=>$part]),
                    array_values($bindings)),[$yield->key,$yield->value]);
                if (!$key instanceof S\String_) return null;
                $rows[] = new ArrayItem($row,$key);
            } else return null;
            if (count($rows)>$limit) return null;
        }
        return $rows;
    }

    private function expandDataset(E $expr, bool $nested = false): E
    {
        if ($mapped=$this->staticMapRows($expr)) return $mapped;
        if ($expr instanceof E\Array_ && array_filter($expr->items,static fn($item)=>$item?->unpack)) {
            $entries=[];
            foreach ($expr->items as $item) {
                if ($item && $item->unpack && $item->value instanceof E\ClassConstFetch &&
                    ($literal=$this->datasetScalar($item->value)) instanceof E\Array_) {
                    array_push($entries,...$literal->items);
                    continue;
                }
                if ($item && $item->unpack && ($rows=$this->staticMapRows($item->value)))
                    array_push($entries,...$rows->items);
                else $entries[]=$item;
            }
            $expr=new E\Array_($entries,$expr->getAttributes());
        }

        if ($expr instanceof E\StaticCall && $expr->class instanceof Name && $expr->name instanceof Identifier &&
            !$expr->args && (string)$expr->name!=='cases') {
            $class=ltrim($this->name($expr->class,true),'\\');
            $enum=$this->enumSources[$class][1] ?? null;
            $fn=$enum?->getMethod((string)$expr->name);
            if ($fn && $fn->isPublic() && $fn->isStatic() && !$fn->params && !$fn->byRef &&
                count($fn->stmts ?? [])===1 && $fn->stmts[0] instanceof T\Return_ &&
                ($list=$fn->stmts[0]->expr) instanceof E\Array_) {
                $all=$this->enumRows(new E\StaticCall($expr->class,'cases'));
                $lookup=$items=[];
                foreach ($all->items as $item) $lookup[(string)$item->value->name]=$item;
                foreach ($list->items as $item) {
                    if (!$item || $item->key || $item->unpack || $item->byRef ||
                        !$item->value instanceof E\ClassConstFetch || !$item->value->class instanceof Name ||
                        (string)$item->value->class!=='self' || !$item->value->name instanceof Identifier ||
                        !isset($lookup[(string)$item->value->name])) return $expr;
                    $items[]=$lookup[(string)$item->value->name];
                }
                return new E\Array_($items,$expr->getAttributes());
            }
        }
        // Cartesian products of named and positional tables in generator datasets.
        if ($expr instanceof E\Closure && !$expr->params && !$expr->uses && !$expr->byRef && !$expr->attrGroups &&
            !$expr->returnType && count($expr->stmts)===2 && $expr->stmts[0] instanceof T\Expression &&
            ($assign=$expr->stmts[0]->expr) instanceof E\Assign && $assign->expr instanceof E\Array_ &&
            $assign->var instanceof E\Variable && ($outer=$expr->stmts[1]) instanceof T\Foreach_ &&
            !$outer->byRef && $outer->expr instanceof E\Variable && $outer->expr->name===$assign->var->name &&
            $outer->keyVar instanceof E\Variable && $outer->valueVar instanceof E\Variable && count($outer->stmts)===1 &&
            ($inner=$outer->stmts[0]) instanceof T\Foreach_ && !$inner->byRef && !$inner->keyVar &&
            $inner->valueVar instanceof E\Variable && $inner->expr instanceof E\Array_ && count($inner->stmts)===1 &&
            $inner->stmts[0] instanceof T\Expression && ($yield=$inner->stmts[0]->expr) instanceof E\Yield_ &&
            $yield->key instanceof S\InterpolatedString && $yield->value instanceof E\Array_) {
            $items=[];
            $project=new E\ArrowFunction(['params'=>array_map(static fn($v)=>new PhpParser\Node\Param($v),
                [$outer->keyVar,$outer->valueVar,$inner->valueVar]),'expr'=>$yield->value]);
            foreach ($assign->expr->items as $left) foreach ($inner->expr->items as $right) {
                must($left && $right && !$left->byRef && !$right->byRef && !$left->unpack && !$right->unpack &&
                    $left->key instanceof S\String_ && $left->value instanceof E\ClassConstFetch &&
                    $right->value instanceof S\String_ && count($items)<1024,$expr,'generator tables');
                $label='';
                foreach ($yield->key->parts as $part) {
                    if ($part instanceof PhpParser\Node\InterpolatedStringPart) $label.=$part->value;
                    elseif ($part instanceof E\Variable && $part->name===$outer->keyVar->name) $label.=$left->key->value;
                    elseif ($part instanceof E\Variable && $part->name===$inner->valueVar->name) $label.=$right->value->value;
                    else throw new DomainException('dataset label');
                }
                $items[]=new ArrayItem($this->projectRow($project,[$left->key,$left->value,$right->value]),new S\String_($label));
            }
            return new E\Array_($items,$expr->getAttributes());
        }

        if (!$nested && called($expr,['range']) && count($expr->args)===2) {
            [$first,$last] = array_map($this->datasetScalar(...),argsOf($expr,2));
            must($first instanceof S\Int_ && $last instanceof S\Int_ &&
                abs($last->value-$first->value)<1024,$expr,'bounded dataset range');
            return new E\Array_(array_map(static fn($n)=>new ArrayItem(new S\Int_($n)),
                range($first->value,$last->value)),$expr->getAttributes());
        }
        if ($expr instanceof E\Variable && is_string($expr->name) && isset($this->datasetLocals[$expr->name])) {
            $assignment = $this->datasetLocals[$expr->name]->expr;
            if ($assignment instanceof E\Assign && $assignment->expr instanceof E\Array_ &&
                $this->constantValue($assignment->expr)) return $assignment->expr;
        }
        if ($expr instanceof E\Closure && !$expr->uses && !$expr->params && !$expr->byRef &&
            !$expr->attrGroups && !$expr->returnType && count($expr->stmts)===1 &&
            ($loop=$expr->stmts[0]) instanceof T\Foreach_ && !$loop->byRef && !$loop->keyVar &&
            $loop->valueVar instanceof E\Variable && count($loop->stmts)===1 &&
            $loop->stmts[0] instanceof T\Expression && ($yield=$loop->stmts[0]->expr) instanceof E\Yield_ &&
            called($yield->key,['class_basename']) && $yield->value instanceof E\Array_ &&
            count($yield->value->items)===1 && ($table=$this->datasetProvider($loop->expr))) {
            [$label] = argsOf($yield->key,1);
            $cell = $yield->value->items[0];
            must($cell && !$cell->byRef && !$cell->key && !$cell->unpack &&
                $cell->value instanceof E\Variable && $cell->value->name===$loop->valueVar->name &&
                $label instanceof E\Variable && $label->name===$loop->valueVar->name,
                $loop,'class dataset projection');
            $rows = [];
            foreach ($table->items as $item) {
                must($item && !$item->key && !$item->unpack && !$item->byRef &&
                    $item->value instanceof E\ClassConstFetch && $item->value->class instanceof Name &&
                    $item->value->name instanceof Identifier && (string)$item->value->name==='class',
                    $loop,'expected class list');
                $name = ltrim($this->name($item->value->class,true),'\\');
                $rows[] = new ArrayItem(new S\String_($name),new S\String_(basename(str_replace('\\','/',$name))));
            }
            return new E\Array_($rows);
        }
        if ($expr instanceof E\Closure && !$expr->uses && !$expr->params && !$expr->byRef &&
            !$expr->returnType && !$expr->attrGroups &&
            ($expr->stmts[0] ?? null) instanceof T\Expression && $expr->stmts[0]->expr instanceof E\Yield_) {
            $rows = [];
            foreach ($expr->stmts as $stmt) {
                must($stmt instanceof T\Expression && $stmt->expr instanceof E\Yield_ &&
                    $stmt->expr->key instanceof S\String_ && $stmt->expr->value instanceof E\Array_,$stmt,'named dataset yield');
                $rows[] = new ArrayItem($stmt->expr->value,$stmt->expr->key,false,$stmt->getAttributes());
            }
            return new E\Array_($rows,$expr->getAttributes());
        }
        if ($loop=$this->loopDataset($expr)) return $loop;
        if ($expr instanceof E\Closure && !$expr->uses && !$expr->params && !$expr->byRef && !$expr->attrGroups &&
            ($expr->stmts[0] ?? null) instanceof T\Foreach_ && ($rows=$this->generatorRows($expr->stmts))!==null)
            return new E\Array_($rows,$expr->getAttributes());
        if ($closures = $this->closureRows($expr)) return $closures;
        if ($catalogue = $this->catalogueRows($expr)) return $catalogue;
        if (called($expr,['array_map']) && count($expr->args)===3) {
            [$projection,$keys,$input] = argsOf($expr,3);
            if (!called($keys,['array_keys']) || count($keys->args)!==1 ||
                fingerprint($keys->args[0]->value)!==fingerprint($input)) return $expr;
            $table = $this->datasetTable($input);
            if (!$table instanceof E\Array_ || !$this->literalValue($table)) return $expr;
            $rows = $seen = [];
            foreach ($table->items as $entry) {
                must($entry->key instanceof S\String_ && !is_numeric($entry->key->value) &&
                    !isset($seen[$entry->key->value]),$entry,'unique provider keys');
                $seen[$entry->key->value] = true;
                $row = $this->projectRow($projection,[$entry->key,$entry->value]);
                $rows[] = new ArrayItem($this->expandDataset($row));
            }
            return new E\Array_($rows);
        }
        if ($expr instanceof E\Closure && ($expr->stmts[1] ?? null) instanceof T\Expression && $expr->stmts[1]->expr instanceof E\Yield_ && !$expr->uses && !$expr->params && !$expr->byRef &&
            ($expr->stmts[0] ?? null) instanceof T\Expression && $expr->stmts[0]->expr instanceof E\Assign) {
            $assignment = $expr->stmts[0]->expr;
            must($assignment->var instanceof E\Variable && $assignment->expr instanceof E\ArrowFunction,$expr,'dataset builder');
            $rows = [];
            foreach (array_slice($expr->stmts,1) as $stmt) {
                must($stmt instanceof T\Expression && $stmt->expr instanceof E\Yield_ &&
                    $stmt->expr->key instanceof S\String_ && $stmt->expr->value instanceof E\Array_,$stmt,'named dataset yield');
                $row = clone $stmt->expr->value;
                foreach ($row->items as $i=>$item) {
                    $call = $item->value;
                    if (!$call instanceof E\FuncCall || !$call->name instanceof E\Variable ||
                        $call->name->name!==$assignment->var->name) continue;
                    $row->items[$i] = clone $item;
                    $row->items[$i]->value = $this->projectRow($assignment->expr,argsOf($call,count($call->args)));
                }
                $rows[] = new ArrayItem($row,$stmt->expr->key);
            }
            return new E\Array_($rows,$expr->getAttributes());
        }
        if (called($expr,['array_values']) && count($expr->args)===1 &&
            called($expr->args[0]->value ?? null,['array_filter']) &&
            ($expr->args[0]->value->args[0]->value ?? null) instanceof E\StaticCall) {
            [$filter] = argsOf($expr,1);
            [$source,$fn] = argsOf($filter,2);
            return $this->filterCases($source,$fn,false);
        }
        if ($expr instanceof E\MethodCall && $expr->name instanceof Identifier && (string)$expr->name==='all' &&
            $expr->var instanceof E\MethodCall) {
            $map = $expr->var;
            $extra = null;
            if ($map->name instanceof Identifier && (string)$map->name==='put') {
                [$label,$value] = argsOf($map,2);
                must($label instanceof S\String_ && $this->constantValue($value),$map,'literal extra row');
                $extra = new ArrayItem($value,$label);
                $map = $map->var;
            }
            if ($map instanceof E\MethodCall && $map->name instanceof Identifier && (string)$map->name==='mapWithKeys' &&
                ($reject=$map->var) instanceof E\MethodCall && $reject->name instanceof Identifier &&
                (string)$reject->name==='reject' && called($reject->var,['collect'])) {
                argsOf($expr,0);
                [$source] = argsOf($reject->var,1);
                [$predicate] = argsOf($reject,1);
                [$fn] = argsOf($map,1);
                $items = [];
                foreach ($this->filterCases($source,$predicate,true)->items as $item) {
                    $row = $this->projectRow($fn,[$item->value]);
                    must($row instanceof E\Array_ && count($row->items)===1 &&
                        $row->items[0]->key instanceof S\String_,$row,'named enum row');
                    $items[] = $row->items[0];
                }
                if ($extra) $items[] = $extra;
                return new E\Array_($items,$expr->getAttributes());
            }
        }
        // Expand a literal collection of groups before naming the inner rows.
        if ($expr instanceof E\MethodCall && $expr->name instanceof Identifier && (string)$expr->name==='all' &&
            !$expr->args && ($flat=$expr->var) instanceof E\MethodCall && $flat->name instanceof Identifier &&
            (string)$flat->name==='flatMap' && called($flat->var,['collect'])) {
            [$source]=argsOf($flat->var,1);
            [$outer]=argsOf($flat,1);
            must($source instanceof E\Array_ && $outer instanceof E\ArrowFunction && count($outer->params)===2 &&
                !$outer->attrGroups && !$outer->byRef && $outer->returnType instanceof Identifier && (string)$outer->returnType==='array' &&
                $outer->expr instanceof E\MethodCall && $outer->expr->var instanceof E\MethodCall &&
                ($inner=$outer->expr->var->args[0]->value ?? null) instanceof E\ArrowFunction &&
                count($inner->params)===1,$expr,'literal grouped dataset');
            $rows=[];
            foreach ($source->items as $item) {
                must($item && !$item->byRef && !$item->unpack && $item->key instanceof S\String_ &&
                    !is_numeric($item->key->value) && $item->value instanceof S\String_,$source,'string dataset group');
                $captures=[];
                foreach ([$item->value,$item->key] as $i=>$arg) {
                    $param=$outer->params[$i];
                    must(!$param->byRef && !$param->variadic && !$param->attrGroups &&
                        $this->literalParameter($param->type,$arg) &&
                        $param->var->name!==$inner->params[0]->var->name,$outer,'dataset capture');
                    $captures[$param->var->name]=$arg;
                }
                $visitor=new class($captures) extends PhpParser\NodeVisitorAbstract {
                    public function __construct(private array $captures) {}
                    public function leaveNode(PhpParser\Node $node) {
                        if ($node instanceof E\Variable && is_string($node->name) && isset($this->captures[$node->name]))
                            return clone $this->captures[$node->name];
                        return null;
                    }
                };
                $tree=new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor(),$visitor);
                $part=$this->expandDataset($tree->traverse([$outer->expr])[0],true);
                must($part instanceof E\Array_,$outer,'named dataset group');
                array_push($rows,...$part->items);
            }
            return new E\Array_($rows,$expr->getAttributes());
        }
        if ($expr instanceof E\MethodCall && $expr->name instanceof Identifier &&
            (string)$expr->name==='all' && $expr->var instanceof E\MethodCall &&
            $expr->var->name instanceof Identifier && (string)$expr->var->name==='mapWithKeys' &&
            called($expr->var->var,['collect'])) {
            argsOf($expr,0);
            [$source] = argsOf($expr->var->var,1);
            [$fn] = argsOf($expr->var,1);
            if (called($source,['range'])) {
                [$first,$last] = argsOf($source,2);
                must($first instanceof S\Int_ && $last instanceof S\Int_ &&
                    abs($last->value-$first->value)<1024,$source,'bounded collection range');
                $source = new E\Array_(array_map(static fn($n)=>new ArrayItem(new S\Int_($n)),range($first->value,$last->value)));
            }
            $source=$this->datasetScalar($source);
            $rows = $this->enumCatalog($source) ?? $this->enumRows($source);
            must($rows instanceof E\Array_ && ($source!==$rows || $this->constantValue($rows)),$source,'literal collection');
            $source = $rows;
            $items = $seen = [];
            foreach ($source->items as $index=>$item) {
                $values = [$item->value];
                if ($item->key) {
                    must($item->key instanceof S\String_ && !is_numeric($item->key->value) &&
                        !isset($seen[$item->key->value]),$item,'collection key');
                    $seen[$item->key->value] = true;
                }
                if ($fn instanceof E\ArrowFunction && count($fn->params)===2) $values[] = $item->key ?? new S\Int_($index);
                $row = $this->projectRow($fn,$values);
                must($row instanceof E\Array_ && count($row->items)===1 &&
                    $row->items[0]->key instanceof S\String_,$row,'named collection row');
                $items[] = $row->items[0];
            }
            return new E\Array_($items,$expr->getAttributes());
        }
        if ($json=$this->partitionRows($expr)) return $json;
        if ($json=$this->jsonRows($expr)) return $json;
        // A values() trait that reads all backing values preserves cases() order.
        if (called($expr,['array_combine']) && count($expr->args)===2) {
            [$keys,$map] = argsOf($expr,2);
            if (!$keys instanceof E\StaticCall || !$keys->class instanceof Name ||
                !$keys->name instanceof Identifier || (string)$keys->name!=='values' ||
                $keys->args || !called($map,['array_map'])) return $expr;
            [$fn,$source] = argsOf($map,2);
            $cases = $this->enumRows($source);
            if ($cases===$source || $this->name($source->class,true)!==$this->name($keys->class,true)) return $expr;
            $class = ltrim($this->name($source->class,true),'\\');
            [,$enum,$imports] = $this->enumSources[$class];
            $uses = $enum->getTraitUses();
            if ($enum->getMethod('values') || count($uses)!==1 || $uses[0]->adaptations ||
                count($uses[0]->traits)!==1) return $expr;
            $trait = $uses[0]->traits[0];
            $name = $trait->isFullyQualified() ? (string)$trait :
                ($imports[strtolower((string)$trait)] ?? substr($class,0,strrpos($class,'\\')+1).$trait);
            if (!isset($this->valueTraits[$name])) return $expr;
            $this->sourceHashes[$name] = $this->valueTraits[$name];
            $items = [];
            foreach ($cases->items as $item) {
                $key = $item->value->getAttribute('backingScalar');
                must($key instanceof S\String_,$source,'string enum backing');
                // PHP converts canonical integer strings to positional keys.
                if (is_int(array_key_first([$key->value=>true]))) $key = null;
                $items[] = new ArrayItem($this->projectRow($fn,[$item->value]),$key);
            }
            return new E\Array_($items,$expr->getAttributes());
        }
        if (called($expr,['array_map']) && count($expr->args)===2) {
            [$fn,$range] = argsOf($expr,2);
            if (called($range,['array_filter']) && count($range->args)===2) {
                [$source,$filter] = argsOf($range,2);
                $cases = $this->enumRows($source);
                if ($cases===$source || !$filter instanceof E\ArrowFunction ||
                    !$filter->expr instanceof E\BinaryOp\NotIdentical ||
                    !$filter->expr->right instanceof E\ClassConstFetch) return $expr;
                $excluded = $filter->expr->right;
                must($excluded->class instanceof Name && $excluded->name instanceof Identifier &&
                    $this->name($excluded->class,true)===$this->name($source->class,true) &&
                    (!$filter->returnType || ($filter->returnType instanceof Identifier &&
                        (string)$filter->returnType==='bool')),$filter,'enum filter');
                $projection = clone $filter;
                $projection->expr = $filter->expr->left;
                $projection->returnType = null;
                $items = [];
                $found = false;
                foreach ($cases->items as $item) {
                    $left = $this->projectRow($projection,[$item->value]);
                    must($left instanceof E\ClassConstFetch && $left->hasAttribute('enumLabel'),$left,'filtered case');
                    if ((string)$left->name===(string)$excluded->name) {
                        $found = true;
                        continue;
                    }
                    $items[] = new ArrayItem($this->projectRow($fn,[$item->value]));
                }
                must($found,$excluded,'unknown excluded case');
                return new E\Array_($items,$expr->getAttributes());
            }
            $rows=$this->enumRows($range);
            if ($rows!==$range)
                return new E\Array_(array_map(fn($row)=>new ArrayItem($this->projectRow($fn,[$row->value])),$rows->items),
                    $expr->getAttributes());
            if (!called($range,['range'])) return $expr;
            [$first,$last] = array_map($this->datasetScalar(...),argsOf($range,2));
            must($first instanceof S\Int_ && $last instanceof S\Int_ &&
                abs($last->value-$first->value)<1024,$range,'bounded dataset range');
            if ($nested && $fn instanceof E\ArrowFunction && !$fn->params && $fn->expr instanceof E\MethodCall &&
                called($fn->expr->var,['fake']) && $this->datasetBuilder($fn->expr)) {
                $expr=clone $expr;
                $expr->setAttribute('boundedInputMap',true);
                return $expr;
            }
            // UUIDs must be created by the application, never during discovery.
            if ($nested && $fn instanceof E\ArrowFunction && $fn->expr instanceof E\Cast\String_ &&
                $fn->expr->expr instanceof E\StaticCall && $this->datasetBuilder($fn->expr->expr)) {
                $expr=clone $expr;
                $expr->setAttribute('boundedInputMap',true);
                return $expr;
            }
            // Keep nested input maps compact. Top-level datasets still need
            // an explicit row per element to preserve discovery and labels.
            if ($nested && $range->args[1]->value!==$last && $fn instanceof E\ArrowFunction && count($fn->params)===1 &&
                ($fn->expr instanceof E\Array_ || $this->indexedBuilder($fn->expr,true))) {
                $sample = $this->projectRow($fn,[$first]);
                if ($this->datasetBuilder($sample)) {
                    $expr = clone $expr;
                    $expr->setAttribute('boundedInputMap',true);
                    return $expr;
                }
            }
            if ($fn instanceof E\ArrowFunction && !$fn->params && $fn->expr instanceof E\Cast\String_ &&
                $fn->expr->expr instanceof E\StaticCall && $fn->expr->expr->class instanceof Name &&
                $this->name($fn->expr->expr->class)==='\\Illuminate\\Support\\Str' &&
                $fn->expr->expr->name instanceof Identifier && (string)$fn->expr->expr->name==='uuid' &&
                !$fn->expr->expr->args) {
                $expr = clone $expr;
                $expr->setAttribute('uuidDataset',true);
                return $expr;
            }
            $items = [];
            foreach (range($first->value,$last->value) as $n) {
                $items[] = new ArrayItem($this->projectRow($fn,[new S\Int_($n)]));
            }
            return new E\Array_($items,$expr->getAttributes());
        }
        if (called($expr,['array_fill_keys']) && count($expr->args)===2) {
            [$keys,$value] = argsOf($expr,2);
            $keys = $this->expandDataset($keys);
            if (!$keys instanceof E\Array_ || !$this->literalValue($value)) return $expr;
            $items = [];
            foreach ($keys->items as $key) {
                must($key && !$key->byRef && !$key->unpack && $key->value instanceof S\String_ &&
                    !is_numeric($key->value),$keys,'dataset fill key');
                $items[] = new ArrayItem($value,$key->value);
            }
            return new E\Array_($items,$expr->getAttributes());
        }
        if (!$expr instanceof E\Array_) return $expr;
        $items = [];
        foreach ($expr->items as $item) {
            must($item && !$item->byRef,$expr,'dataset reference');
            $cell = $item->unpack && !$nested ? $this->datasetTable($item->value) : $item->value;
            $value = $this->expandDataset($cell,true);
            if (!$nested && !$item->key && $value instanceof E\ConstFetch && $value->name->isUnqualified()) {
                $name = (string)$value->name;
                if (str_starts_with($name,'CURLE_') && in_array($name,self::BUILTIN_CONSTANTS,true) &&
                    !isset($this->constants[$name]) && defined($name) && is_int(constant($name)))
                    $value = new S\Int_(constant($name),$value->getAttributes());
            }
            if ($item->unpack) {
                // A spread inside a named argument may still be a supported
                // runtime expression. Keep it intact for datasetBuilder().
                // datasetRows() rejects unresolved spreads at table level.
                if (!$value instanceof E\Array_) {
                    $items[] = $item;
                    continue;
                }
                foreach ($value->items as $entry) {
                    must(!$entry->key || $entry->key instanceof S\String_ && !is_numeric($entry->key->value),
                        $entry,'dataset spread key');
                    $items[] = $entry;
                }
            } else {
                $copy = clone $item;
                $copy->value = $value;
                $items[] = $copy;
            }
        }
        // PHP casts canonical integer-string keys to integers. Pest labels
        // these rows by value. Mixed implicit keys can collide, so require
        // every key to be explicit before normalising them.
        if (!$nested && !array_filter($items,static fn($item)=>!$item->key instanceof S\String_ || $item->unpack)) {
            $seen = [];
            foreach ($items as $i=>$item) {
                $key = $item->key->value;
                must(!isset($seen[$key]),$item,'duplicate row');
                $seen[$key] = true;
                if (is_int(array_key_first([$key=>true]))) {
                    $items[$i] = clone $item;
                    $items[$i]->key = null;
                }
            }
        }
        return new E\Array_($items,$expr->getAttributes());
    }
}
