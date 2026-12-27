<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Identifier, Name};

// Expand only a complete, side-effect-free setup followed by a single read
// or a single locator action. Unknown statements must keep the case in review.
trait BrowserPageReads
{
    private function callParameters(T\ClassMethod $method, E\MethodCall $call, T\Class_ $class): array
    {
        if (count($method->params)===1 && $method->params[0]->variadic) {
            $param=$method->params[0];
            must(!$param->byRef && $param->type instanceof Identifier && (string)$param->type==='string',
                $param,'expected a variadic string list');
            $items=[];
            foreach (argsOf($call,count($call->args)) as $arg) {
                must($arg instanceof S\String_ || ($arg->hasAttribute('pageString') && !$arg->hasAttribute('pageModel')),
                    $arg,'expected a string argument');
                $items[]=new PhpParser\Node\ArrayItem($arg);
            }
            return [$param->var->name=>new E\Array_($items)];
        }
        $args=[];
        $names=array_map(static fn($p)=>$p->var->name,$method->params);
        $named=false;
        foreach ($call->args as $i=>$arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->byRef && !$arg->unpack,$call,'unsupported page argument');
            if ($arg->name) {
                $named=true;
                $i=array_search((string)$arg->name,$names,true);
            } else must(!$named,$call,'positional after named argument');
            must($i!==false && isset($names[$i]) && !isset($args[$i]),$call,'unknown or duplicate page parameter');
            $args[$i]=$arg->value;
        }
        // Fixture constants live in the application, not the Page Object
        // directory. Resolve a missing typed default once at its action.
        if ($call->getAttribute('pageAction')) {
            $bindings=$call->getAttribute('pageBindings',[]);
            foreach ($method->params as $i=>$param) {
                $default=$param->default;
                if (isset($args[$i]) || !$default instanceof E\ClassConstFetch ||
                    !$default->class instanceof PhpParser\Node\Name || !$default->name instanceof Identifier ||
                    !$param->type instanceof Identifier || (string)$param->type!=='string') continue;
                $owner=$this->name($default->class);
                if (!str_starts_with($owner,'Tests\\') || isset($this->classes[$owner])) continue;
                $id='_page_string_'.count($bindings);
                $args[$i]=new E\Variable($id,['pageString'=>$id]);
                $constant=new E\ClassConstFetch(new PhpParser\Node\Name\FullyQualified($owner),$default->name);
                $bindings[$id]=[$constant,$args[$i]];
            }
            if ($bindings) $call->setAttribute('pageBindings',$bindings);
        }
        return $this->parameters($method,$args,$call,$class);
    }

    private function boundCall(E\MethodCall $call, T\Class_ $class, array $params): E\MethodCall
    {
        $step=clone $call;
        if ($call->name instanceof Identifier && in_array((string)$call->name,['withKeyDown','withinFrame'],true)) {
            [$subject,$callback]=argsOf($call,2);
            $actions=BrowserCompiler::callbackActions($callback,(string)$call->name);
            foreach ($actions as $i=>$chain) {
                $actions[$i]=array_map(fn($action)=>$this->boundCall($action,$class,$params),$chain);
            }
            $step->setAttribute('callbackActions',$actions);
            $step->args=[new PhpParser\Node\Arg($this->literal($subject,$class,$params)),$call->args[1]];
            return $step;
        }
        $step->args=[];
        foreach ($call->args as $arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->unpack && !$arg->byRef,$call,'unsupported page argument');
            $copy=clone $arg;
            $copy->value=$this->literal($arg->value,$class,$params);
            $step->args[]=$copy;
        }
        return $step;
    }

    private function locatorStep(E $expr, string $local, T\Class_ $class, array $params): E\MethodCall
    {
        must($expr instanceof E\MethodCall && $expr->name instanceof Identifier,$expr,'expected locator call');
        $loose=(string)$expr->name==='unstrict';
        if ($loose) {
            [$arrow]=argsOf($expr,1);
            must($expr->var instanceof E\Variable && $expr->var->name===$local &&
                $arrow instanceof E\ArrowFunction && !$arrow->params && !$arrow->byRef &&
                $arrow->expr instanceof E\MethodCall,$expr,'expected simple locator callback');
            $expr=$arrow->expr;
        }
        $steps=[];
        $base=$expr;
        while ($base instanceof E\MethodCall && $base->name instanceof Identifier) {
            array_unshift($steps,$this->boundCall($base,$class,$params));
            $base=$base->var;
        }
        must($base instanceof E\Variable && $base->name===$local && count($steps)>=2 &&
            (string)$steps[0]->name==='locator',$expr,'wrong locator root');
        $last=array_pop($steps);
        $last->setAttribute('locatorChain',$steps);
        $last->setAttribute('loose',$loose);
        return $last;
    }

    private function driverSetup(T $stmt, array $classes, string $field, array $params): string
    {
        $set=$stmt->expr ?? null;
        must($stmt instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && $set->var->name!=='this' && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\MethodCall,$stmt,'invalid page handle assignment');
        $this->handle($classes,$field,$set->expr);
        return $set->var->name;
    }

    // A dialog action may finish by returning its visible description.
    // The setup and rejection guard must run before reading the text.
    public function dialogRead(array $object, E\MethodCall $call): bool
    {
        foreach ($object[0] as $class) {
            if (!$method=$class->getMethod((string)$call->name)) continue;
            $body=$method->stmts ?? [];
            return $method->returnType instanceof Identifier && (string)$method->returnType==='string' && count($body)===3 &&
                $body[0] instanceof T\Expression && $body[0]->expr instanceof E\MethodCall &&
                $body[1] instanceof T\If_ && $body[2] instanceof T\Return_ && called($body[2]->expr,['trim']);
        }
        return false;
    }

    public function returnsValue(array $object, E\MethodCall $call, bool $typedOnly=false): bool
    {
        foreach ($object[0] as $class) {
            $method=$class->getMethod((string)$call->name);
            if (!$method) continue;
            if ($method->returnType instanceof PhpParser\Node\Name &&
                isset($this->classes[$this->name($method->returnType)])) return false;
            if ($method->returnType instanceof Identifier &&
                in_array((string)$method->returnType,['array','string','bool','int','float'],true)) return true;
            if ($typedOnly) return false;
            $last=$method->stmts[array_key_last($method->stmts ?? [])] ?? null;
            return $last instanceof T\Return_ && $last->expr && !($last->expr instanceof E\Variable && $last->expr->name==='this');
        }
        return false;
    }

    // Recognize a bounded do/while probe that returns false instead of
    // throwing. Preserve the immediate initial check and the last delay.
    private function optionalVisibility(array $body, array $classes, string $field, T\Class_ $class, array $params): E\MethodCall
    {
        [$init,$loop,$fallback]=$body;
        $set=$init->expr ?? null;
        $limit=$loop->cond;
        $guard=$loop->stmts[0] ?? null;
        $wait=$loop->stmts[1] ?? null;
        $success=$guard->stmts[0] ?? null;
        must($init instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\BinaryOp\Plus && $this->clock($set->expr->left) &&
            $limit instanceof E\BinaryOp\Smaller && $this->clock($limit->left) &&
            $limit->right instanceof E\Variable && $limit->right->name===$set->var->name &&
            count($loop->stmts)===2 && $guard instanceof T\If_ && !$guard->else && !$guard->elseifs &&
            count($guard->stmts)===1 && $guard->cond instanceof E\MethodCall &&
            $success instanceof T\Return_ && $success->expr instanceof E\ConstFetch &&
            strtolower((string)$success->expr->name)==='true' &&
            $fallback instanceof T\Return_ && $fallback->expr instanceof E\ConstFetch &&
            strtolower((string)$fallback->expr->name)==='false' &&
            $wait instanceof T\Expression && $this->onField($wait->expr,$field,'wait'),
            $loop,'unsupported optional visibility loop');
        $this->firstVisible($classes,$field,$guard->cond);
        [$target]=argsOf($guard->cond,1);
        [$delay]=argsOf($wait->expr,1);
        $timeout=$this->literal($set->expr->right,$class,$params);
        foreach ([$timeout,$delay] as $duration) {
            must(($duration instanceof S\Int_ || $duration instanceof S\Float_) &&
                $duration->value>=0.001 && $duration->value<=3600,$loop,'unsupported visibility duration');
        }
        $test=clone $guard->cond;
        $test->setAttribute('optionalVisibility',[$this->literal($target,$class,$params),
            (int)round($timeout->value*1000),(int)round($delay->value*1000)]);
        return $test;
    }

    // A numeric summary can start as a loading message. Match the first
    // run of ASCII digits, including zero, without joining separate counts.
    private function firstNumber(array $body, array $object, T\Class_ $class, array $params, E\MethodCall $call): E\MethodCall
    {
        [$init,$loop,$error]=$body;
        [$first,$guard,$wait]=$loop->stmts;
        $set=$first->expr ?? null;
        $test=$guard->cond ?? null;
        $return=$guard->stmts[0] ?? null;
        must($init instanceof T\Expression && $first instanceof T\Expression && $set instanceof E\Assign &&
            $set->expr instanceof E\MethodCall && $set->expr->var instanceof E\Variable &&
            $set->expr->var->name==='this' && $guard instanceof T\If_ && !$guard->else && !$guard->elseifs &&
            count($guard->stmts)===1 && $test instanceof E\BinaryOp\Identical && called($test->left,['preg_match']) &&
            $test->right instanceof S\Int_ && $test->right->value===1,$loop,'expected numeric summary loop');
        [$pattern,$input,$matches]=argsOf($test->left,3);
        $locals=['this',...array_keys($params),$init->expr->var->name ?? null];
        foreach ([$set->var,$matches] as $var) {
            must($var instanceof E\Variable && is_string($var->name) && !in_array($var->name,$locals,true),
                $var,'expected distinct summary locals');
            $locals[]=$var->name;
        }
        $capture=$return->expr->expr ?? null;
        must($pattern instanceof S\String_ && $pattern->value==='/(\d+)/' &&
            $input instanceof E\Variable && $input->name===$set->var->name &&
            $return instanceof T\Return_ && $return->expr instanceof E\Cast\Int_ &&
            $capture instanceof E\ArrayDimFetch && $capture->var instanceof E\Variable &&
            $capture->var->name===$matches->name && $capture->dim instanceof S\Int_ &&
            $capture->dim->value===1,$guard,'expected first digit capture');
        [$timeout,$delay]=$this->pauseTiming($init,$loop->cond,$wait,$object[1],$class,$params);
        $this->scriptTimeout($error,$params,$class);
        $read=$this->read($object,$this->boundCall($set->expr,$class,$params),$class,1);
        $chain=$read->getAttribute('locatorChain',[]);
        must((string)$read->name==='innerText' && !$read->args && count($chain)===2 &&
            (string)$chain[0]->name==='locator' && (string)$chain[1]->name==='first' && !$chain[1]->args &&
            $read->getAttribute('pageCast')==='string' && !$read->hasAttribute('readWait') &&
            !$read->hasAttribute('beforeRead') && !$read->hasAttribute('trimText'),$read,'expected first summary text');
        $selector=quoteRs(lit(argsOf($chain[0],1)[0]));
        $probe=clone $call;
        $probe->setAttribute('firstNumber','browser_first_number(&page, '.$selector.', '.$timeout.', '.$delay.').await?');
        return $probe;
    }

    private function measuredJson(array $body, array $object, T\Class_ $class, array $params,
        E $decode, ?PhpParser\Node $type): E\MethodCall
    {
        $last=array_pop($body);
        $set=$last->expr ?? null;
        must($last instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && $set->var->name!=='this' && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\Cast\String_ && $this->onField($set->expr->expr,$object[1],'script'),
            $decode,'expected measured script');
        $optional=$decode instanceof E\Ternary;
        if ($optional) {
            must($type instanceof PhpParser\Node\NullableType && $decode->cond instanceof E\BinaryOp\Identical &&
                $decode->cond->left instanceof E\Variable && $decode->cond->left->name===$set->var->name &&
                $decode->cond->right instanceof S\String_ && $decode->cond->right->value==='' &&
                $decode->if instanceof E\ConstFetch && strtolower((string)$decode->if->name)==='null',
                $decode,'expected missing measurement guard');
            $type=$type->type;
            $decode=$decode->else;
        }
        [$raw,$assoc,$depth,$flags]=argsOf($decode,4);
        must($type instanceof Identifier && (string)$type==='array' && $raw instanceof E\Variable &&
            $raw->name===$set->var->name && $assoc instanceof E\ConstFetch && strtolower((string)$assoc->name)==='true' &&
            $depth instanceof S\Int_ && $depth->value===512 && $flags instanceof E\ConstFetch &&
            (string)$flags->name==='JSON_THROW_ON_ERROR',$decode,'expected associative strict JSON decode');
        $read=$this->boundCall($set->expr->expr,$class,$params);
        $read->setAttribute('pageCast','string');
        $read->setAttribute('measuredJson',$optional);
        if ($body) {
            must(count($body)===2 && $body[0] instanceof T\Expression &&
                $this->onField($body[0]->expr,$object[1],'resize'),$decode,'expected viewport setup');
            $resize=$this->boundCall($body[0]->expr,$class,$params);
            $steps=$this->actionBlock([$body[1]],$object,$class,$params,0);
            must(count($steps)===1 && $steps[0]->hasAttribute('visibilityPoll'),$decode,'expected viewport readiness');
            $read->setAttribute('beforeRead',[$resize,...$steps]);
        }
        return $read;
    }

    private function readWait(T $stmt, array $object, T\Class_ $class, array $params, int $depth): array
    {
        $step=$stmt->expr ?? null;
        must($stmt instanceof T\Expression && $step instanceof E\MethodCall &&
            $step->var instanceof E\Variable && $step->var->name==='this',$stmt,'unsupported read wait');
        $bound=$this->boundCall($step,$class,$params);
        $bound->setAttribute('inlineReadWait',true);
        $actions=$this->expand($object,[$bound],false,$depth+1,$class);
        must(count($actions)===1 && (string)$actions[0]->name==='assertVisible' &&
            $actions[0]->hasAttribute('visibilityPoll'),$stmt,'expected bounded visibility wait');
        return [argsOf($actions[0],1)[0],...$actions[0]->getAttribute('visibilityPoll')];
    }

    private function namedCellCounts(array $body, array $classes, string $field, T\Class_ $class,
        array $params, E\Array_ $result): E\MethodCall
    {
        $guard=array_pop($body);
        $condition=$guard->cond;
        must(!$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $condition instanceof E\BinaryOp\Smaller && called($condition->left,['count']) &&
            $condition->right instanceof S\Int_ && $condition->right->value>0,
            $guard,'expected minimum table width');
        [$cells]=argsOf($condition->left,1);
        must($cells instanceof E\Variable && is_string($cells->name) && !isset($params[$cells->name]) &&
            $cells->name!=='this' && $result->items,$result,'expected named table counts');
        $minimum=$condition->right->value;
        $indices=[];
        foreach ($result->items as $item) {
            must($item && !$item->byRef && !$item->unpack && $item->key instanceof S\String_ &&
                preg_match('/^[a-zA-Z_]\w*$/D',$item->key->value) && !isset($indices[$item->key->value]) &&
                $item->value instanceof E\Cast\Int_ && called($item->value->expr,['trim']),
                $result,'expected named integer cell');
            [$cell]=argsOf($item->value->expr,1);
            must($cell instanceof E\ArrayDimFetch && $cell->var instanceof E\Variable &&
                $cell->var->name===$cells->name && $cell->dim instanceof S\Int_ &&
                $cell->dim->value>=0 && $cell->dim->value<$minimum,$item,'cell outside checked width');
            $indices[$item->key->value]=$cell->dim->value;
        }
        // Only a count of the very same row may appear in the diagnostic.
        $this->scriptTimeout($guard->stmts[0],$params+[$cells->name=>'cellList'],$class);
        $read=$this->cellList($body,$classes,$field,$class,$params,$cells);
        $read->setAttribute('namedCellCounts',[$minimum,$indices]);
        return $read;
    }

    private function trimmedCells(array $body, array $classes, string $field, T\Class_ $class, array $params, E $result): E\MethodCall
    {
        [$callback,$list]=argsOf($result,2);
        // BrowserPanel::lastLines strips avatar initials without dropping "0" or blank cells.
        $last=$callback instanceof E\Closure && fingerprint($callback)===
            '4e72a96c0e925f8d5d0bab6c77b6464dfaa1950e48e2735bf084ba35d995692b';
        must(($last || (called($callback,['trim']) && $callback->isFirstClassCallable())) &&
            $list instanceof E\Variable && is_string($list->name),$result,'expected trimmed cell list');
        $read=$this->cellList($body,$classes,$field,$class,$params,$list);
        $read->setAttribute('lastLine',$last);
        return $read;
    }

    private function cellList(array $body, array $classes, string $field, T\Class_ $class,
        array $params, E\Variable $list): E\MethodCall
    {
        must(count($body)>=2 && count($body)<=4,$list,'invalid table setup');
        $last=array_pop($body);
        $setup=array_pop($body);
        $set=$last->expr ?? null;
        must($last instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            $set->var->name===$list->name && $set->expr instanceof E\MethodCall,$list,'unexpected cell source');
        if (($body[0]->expr ?? null) instanceof E\Assign) {
            $stmt=array_shift($body);
            $local=$stmt->expr;
            must($stmt instanceof T\Expression && $local->var instanceof E\Variable &&
                is_string($local->var->name) && !isset($params[$local->var->name]),$stmt,'expected local cell selector');
            $params[$local->var->name]=$this->literal($local->expr,$class,$params);
        }
        $driver=$this->driverSetup($setup,$classes,$field,$params);
        must($driver!==$list->name && !isset($params[$list->name]),$list,'shadowed cell list');
        $read=$this->locatorStep($set->expr,$driver,$class,$params);
        must((string)$read->name==='allInnerTexts' && count($body)<=1,$list,'expected cell text read');
        if ($body) {
            $read->setAttribute('readWait',$this->readWait($body[0],[$classes,$field],$class,$params,0));
        }
        $read->setAttribute('trimCells',true);
        return $read;
    }

    // Keep locale parsing in PHP, including PCRE's Unicode digit rules.
    // Only the text returned by the browser crosses into the service.
    private function numericRead(array $body, array $object, T\Class_ $class, array $params, int $depth): E\MethodCall
    {
        $raw=$body[0]->expr ?? null;
        $return=array_pop($body);
        $guard=array_pop($body);
        must($body[0] instanceof T\Expression && $raw instanceof E\Assign &&
            $raw->var instanceof E\Variable && is_string($raw->var->name) && !isset($params[$raw->var->name]) &&
            $raw->expr instanceof E\MethodCall && $raw->expr->var instanceof E\Variable &&
            $raw->expr->var->name==='this' && $guard instanceof T\If_ && !$guard->else && !$guard->elseifs &&
            count($guard->stmts)===1,$return,'expected guarded numeric read');
        $this->scriptTimeout($guard->stmts[0],$params+[$raw->var->name=>true]);
        $same=static fn($a,$b)=>$a instanceof E\Variable && $b instanceof E\Variable && $a->name===$b->name;
        $empty=static fn($node)=>$node instanceof S\String_ && $node->value==='';
        $test=$guard->cond;
        if ($return->expr instanceof E\Cast\Double) {
            $filter=$body[1]->expr ?? null;
            $replace=$body[2]->expr ?? null;
            must(count($body)===3 && $body[1] instanceof T\Expression && $body[2] instanceof T\Expression &&
                $filter instanceof E\Assign && $filter->var instanceof E\Variable && is_string($filter->var->name) &&
                !isset($params[$filter->var->name]) && !$same($filter->var,$raw->var) &&
                $filter->expr instanceof E\BinaryOp\Coalesce && $empty($filter->expr->right) &&
                called($filter->expr->left,['preg_replace']) && $replace instanceof E\Assign &&
                $same($replace->var,$filter->var) && called($replace->expr,['str_replace']) &&
                $same($return->expr->expr,$filter->var),$return,'expected localized amount');
            [$pattern,$replacement,$subject]=argsOf($filter->expr->left,3);
            [$from,$to,$input]=argsOf($replace->expr,3);
            must(lit($pattern)==='/[^\d,.-]/u' && $empty($replacement) && $same($subject,$raw->var) &&
                $same($input,$filter->var) && $test instanceof E\BinaryOp\BooleanOr &&
                $test->left instanceof E\BinaryOp\Identical && $same($test->left->left,$filter->var) &&
                $empty($test->left->right) && $test->right instanceof E\BooleanNot &&
                called($test->right->expr,['is_numeric']) && $same(argsOf($test->right->expr,1)[0],$filter->var),
                $return,'unsupported numeric validation');
            foreach ([[$from,['.',',']],[$to,['','.']]] as [$array,$expected]) {
                must($array instanceof E\Array_ && count($array->items)===2,$return,'expected decimal separators');
                foreach ($array->items as $i=>$item) {
                    must($item && !$item->unpack && !$item->byRef && !$item->key && lit($item->value)===$expected[$i],
                        $return,'unexpected decimal separator');
                }
            }
            $mode='amount';
        } else {
            must(count($body)===1 && $test instanceof E\BinaryOp\NotIdentical && called($test->left,['preg_match']) &&
                $test->right instanceof S\Int_ && $test->right->value===1 &&
                called($return->expr->expr,['str_replace']),$return,'expected pagination total');
            [$pattern,$subject,$matches]=argsOf($test->left,3);
            [$from,$to,$capture]=argsOf($return->expr->expr,3);
            must(lit($pattern)==='/de\s+([\d.]+)/u' && $same($subject,$raw->var) &&
                $matches instanceof E\Variable && is_string($matches->name) && !isset($params[$matches->name]) &&
                !$same($matches,$raw->var) && lit($from)==='.' && $empty($to) &&
                $capture instanceof E\ArrayDimFetch && $same($capture->var,$matches) &&
                $capture->dim instanceof S\Int_ && $capture->dim->value===1,$return,'unexpected pagination capture');
            $mode='total';
        }
        $read=$this->read($object,$this->boundCall($raw->expr,$class,$params),$class,$depth+1);
        must((string)$read->name==='innerText' && !$read->hasAttribute('numericRead') &&
            in_array($read->getAttribute('pageCast'),[null,'string'],true),$return,'expected text for numeric read');
        $read->setAttribute('numericRead',$mode);
        return $read;
    }

    // Keep an empty menu distinct from a list containing one empty label.
    private function splitScript(array $body, string $field, T\Class_ $class, array $params): E\MethodCall
    {
        [$setup,$assignment,$return]=$body;
        $selector=$setup->expr ?? null;
        $set=$assignment->expr ?? null;
        $choice=$return->expr;
        must($setup instanceof T\Expression && $selector instanceof E\Assign &&
            $selector->var instanceof E\Variable && is_string($selector->var->name) &&
            !isset($params[$selector->var->name]) && called($selector->expr,['json_encode']) &&
            $assignment instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && $set->var->name!==$selector->var->name && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\Cast\String_ && $this->onField($set->expr->expr,$field,'script') &&
            $choice->cond instanceof E\BinaryOp\Identical && $choice->cond->left instanceof E\Variable &&
            $choice->cond->left->name===$set->var->name && $choice->cond->right instanceof S\String_ &&
            $choice->cond->right->value==='' && $choice->if instanceof E\Array_ && !$choice->if->items &&
            called($choice->else,['explode']),$return,'expected split script list');
        [$separator,$joined]=argsOf($choice->else,2);
        must($separator instanceof S\String_ && $separator->value!=='' && preg_match('//u',$separator->value) &&
            !preg_match('/[\x00-\x08\x0b\x0c\x0e-\x1f]/',$separator->value) && $joined instanceof E\Variable &&
            $joined->name===$set->var->name,$choice,'invalid script list separator or value');
        $params[$selector->var->name]=$this->literal($selector->expr,$class,$params);
        $read=$this->boundCall($set->expr->expr,$class,$params);
        $read->setAttribute('pageCast','string');
        $read->setAttribute('splitScript',$separator->value);
        return $read;
    }

    // Bind media and file bytes at the assignment, after the preceding
    // browser actions. An assertion can inspect the same media more than once.
    private function mediaBinding(E\Assign $set, array $params): ?array
    {
        $read=$set->expr;
        if (!$read instanceof E\MethodCall || !$read->name instanceof Identifier) return null;
        $method=(string)$read->name;
        if ($method==='getFirstMedia') {
            $fresh=$read->var;
            must($fresh instanceof E\MethodCall && $fresh->name instanceof Identifier &&
                (string)$fresh->name==='fresh' && !$fresh->args && $fresh->var instanceof E\Variable &&
                is_string($fresh->var->name) && isset($params[$fresh->var->name]) &&
                $params[$fresh->var->name]->hasAttribute('pageModel'),$read,'expected fresh media owner');
            [$collection]=argsOf($read,1);
            must($collection instanceof S\String_,$read,'expected media collection');
            $copy=clone $read;
            $copy->var=clone $fresh;
            $copy->var->var=$params[$fresh->var->name];
            return ['media',$copy];
        }
        if ($method!=='get' || !$read->var instanceof E\StaticCall) return null;
        $disk=$read->var;
        must($disk->class instanceof Name && $this->name($disk->class)==='Illuminate\Support\Facades\Storage' &&
            $disk->name instanceof Identifier && (string)$disk->name==='disk',$read,'expected storage disk');
        [$name]=argsOf($disk,1);
        [$path]=argsOf($read,1);
        must($name instanceof S\String_ && $path instanceof E\MethodCall &&
            $path->name instanceof Identifier && (string)$path->name==='getPathRelativeToRoot' &&
            !$path->args && $path->var instanceof E\Variable && is_string($path->var->name) &&
            isset($params[$path->var->name]) && $params[$path->var->name]->getAttribute('mediaType')==='media',
            $read,'expected relative media path');
        $copy=clone $read;
        $copy->var=clone $disk;
        $copy->var->class=new PhpParser\Node\Name\FullyQualified($this->name($disk->class));
        $path=clone $path;
        $path->var=$params[$path->var->name];
        $copy->args=[new PhpParser\Node\Arg($path)];
        return ['bytes',$copy];
    }

    private function pageExpectation(E $expr, array $object, T\Class_ $class, array $params, int $depth=0): E
    {
        must($depth<24,$expr,'deep page expectation chain');
        $check=clone $expr;
        if ($expr instanceof E\PropertyFetch && $expr->name instanceof Identifier && (string)$expr->name==='not') {
            $check->var=$this->pageExpectation($expr->var,$object,$class,$params,$depth+1);
            return $check;
        }
        if (called($expr,['expect'])) {
            argsOf($expr,1);
        } else {
            must($expr instanceof E\MethodCall && $expr->name instanceof Identifier &&
                in_array((string)$expr->name,['and','toBe','toBeNull','toStartWith','toBeTrue','toBeFalse'],true),
                $expr,'unsupported page expectation');
            $check->var=$this->pageExpectation($expr->var,$object,$class,$params,$depth+1);
        }
        $check->args=[];
        foreach (argsOf($expr,count($expr->args)) as $arg) {
            $check->args[]=new PhpParser\Node\Arg($this->expectationValue($arg,$object,$class,$params));
        }
        return $check;
    }

    private function expectationValue(E $expr, array $object, T\Class_ $class, array $params, int $depth=0): E
    {
        must($depth<12,$expr,'deep page expectation');
        if ($expr instanceof E\MethodCall && $expr->var instanceof E\Variable &&
            $expr->var->name==='this' && $expr->name instanceof Identifier) {
            $read=$this->read($object,$this->boundCall($expr,$class,$params),$class);
            return new E\Variable('@pageRead',['expectationRead'=>$read]);
        }
        if ($expr instanceof E\MethodCall && $expr->var instanceof E\Variable && is_string($expr->var->name) &&
            isset($params[$expr->var->name]) && $params[$expr->var->name]->getAttribute('mediaType')==='media' &&
            $expr->name instanceof Identifier && (string)$expr->name==='getCustomProperty') {
            [$property]=argsOf($expr,1);
            must($property instanceof S\String_,$expr,'expected literal media property');
            $copy=clone $expr;
            $copy->var=$params[$expr->var->name];
            return $copy;
        }
        if (called($expr,['in_array','implode','sprintf','hash'])) {
            $copy=clone $expr;
            $copy->args=[];
            foreach (argsOf($expr,count($expr->args)) as $arg) {
                $copy->args[]=new PhpParser\Node\Arg($this->expectationValue($arg,$object,$class,$params,$depth+1));
            }
            return $copy;
        }
        return $this->literal($expr,$class,$params);
    }

    public function read(array $object, E\MethodCall $call, ?T\Class_ $caller=null, int $depth=0, bool $numeric=false): E\MethodCall
    {
        must($depth<12,$call,'recursive page read');
        [$classes,$field]=$object;
        $scope=$caller?->getMethod((string)$call->name)?->isPrivate() ? [$caller] : $classes;
        foreach ($scope as $class) {
            if ($method=$class->getMethod((string)$call->name)) break;
        }
        must($method && !$method->isStatic() && !$method->byRef && !$method->isAbstract() &&
            ($method->isPublic() || ($caller && ($method->isProtected() || $caller===$class))),$call,'invalid page read');
        $params=$this->callParameters($method,$call,$class);
        $body=array_values(array_filter($method->stmts,static fn($s)=>!$s instanceof T\Nop));
        $body=$this->optionBranch($body,$params);
        if (!$depth && !$caller && $numeric && count($body)===3 &&
            $body[0] instanceof T\Expression && $body[0]->expr instanceof E\StaticCall &&
            $body[2] instanceof T\Return_ && $body[2]->expr instanceof E\StaticCall &&
            $method->returnType instanceof Identifier && (string)$method->returnType==='string') {
            return $this->blobRead($body,$object,$class,$params);
        }
        if (!$depth && !$caller && count($body)===4 && $body[2] instanceof T\Do_ &&
            count($body[2]->stmts)===3 && $body[3] instanceof T\Return_ &&
            $method->returnType instanceof Identifier && (string)$method->returnType==='string') {
            return $this->landingRead($body,$object,$class,$params);
        }
        if (!$depth && count($body)===3 && $body[1] instanceof T\While_ && count($body[1]->stmts)===3 &&
            $method->returnType instanceof Identifier && (string)$method->returnType==='int') {
            return $this->firstNumber($body,$object,$class,$params,$call);
        }
        if (count($body)===4 && $body[1] instanceof T\While_ && (string)$method->returnType==='string' &&
            count($body[1]->stmts)===3 && ($body[1]->stmts[1] ?? null) instanceof T\If_) {
            // A competing wait may return the winning toast's text. Reuse
            // the action's guard order, deadline and failure-only screenshot.
            $winner=clone $body[1]->stmts[1];
            $return=$winner->stmts[0] ?? null;
            must($return instanceof T\Return_ && $return->expr instanceof E\Cast\String_ &&
                $this->onField($return->expr->expr,$field,'text'),$winner,'expected returned toast text');
            $read=$this->boundCall($return->expr->expr,$class,$params);
            argsOf($read,1);
            $winner->stmts[0]=new T\Return_(new E\Variable('this'));
            $body[1]=clone $body[1];
            $body[1]->stmts[1]=$winner;
            $read->setAttribute('beforeRead',[$this->competingWait($body,$classes,$field,$class,$params)]);
            $read->setAttribute('pageCast','string');
            return $read;
        }
        if (!$depth && count($body)===4 && $body[1] instanceof T\Do_ && count($body[1]->stmts)===3 &&
            (string)$method->returnType==='array') {
            return $this->snapshotProbe(false,$body,$object,$class,$params);
        }
        if (!$depth && (!$caller || $call->hasAttribute('nestedSnapshot')) && in_array(count($body),[3,4],true) &&
            $method->returnType instanceof Identifier && (string)$method->returnType==='string' &&
            ($loop=$body[count($body)-2]) instanceof T\Do_ && count($loop->stmts)===3 &&
            end($body) instanceof T\Expression && end($body)->expr instanceof E\Throw_) {
            return $this->snapshotProbe(true,$body,$object,$class,$params);
        }
        if (count($body)===4 && $body[1] instanceof T\Do_ && (string)$method->returnType==='string' &&
            count($body[1]->stmts)===4 && $body[3] instanceof T\Expression && $body[3]->expr instanceof E\Throw_) {
            return $this->servicedProbe($body,$field,$class,$params,true);
        }
        if (count($body)>=3 && $body[count($body)-2] instanceof T\Do_ && end($body) instanceof T\Return_ &&
            ($body[count($body)-2]->stmts[0]->expr->expr ?? null) instanceof E\Cast\Bool_) {
            $probe=clone $call;
            $probe->setAttribute('scriptLoop',$this->scriptLoop($body,$field,$class,$params));
            return $probe;
        }
        if (count($body)===3 && $body[1] instanceof T\Do_) {
            return $this->optionalVisibility($body,$classes,$field,$class,$params);
        }
        $last=end($body);
        if ($numeric && $depth===0 && count($body)===1 && $last instanceof T\Return_) {
            $result=$last->expr;
            if ($result instanceof E\Array_ && $result->items && (string)$method->returnType==='array') {
                $fields=[];
                foreach ($result->items as $item) {
                    must($item && !$item->byRef && !$item->unpack && $item->key instanceof S\String_ &&
                        preg_match('/^[a-zA-Z_]\w*$/D',$item->key->value) && !isset($fields[$item->key->value]) &&
                        $item->value instanceof E\MethodCall && $item->value->var instanceof E\Variable &&
                        $item->value->var->name==='this' && $item->value->name instanceof Identifier,
                        $result,'expected distinct named field reads');
                    $fieldRead=$this->read($object,$this->boundCall($item->value,$class,$params),$class,$depth+1);
                    must(in_array((string)$fieldRead->name,['inputValue','innerText','textContent','text','script'],true),
                        $item,'expected field value');
                    $fields[$item->key->value]=$fieldRead;
                }
                $read=clone $call;
                $read->setAttribute('fieldReads',$fields);
                return $read;
            }
            if ($result instanceof E\BinaryOp\BooleanOr || $result instanceof E\BinaryOp\BooleanAnd ||
                called($result,['str_contains'])) {
                $read=clone $call;
                $read->setAttribute('conditionRead',$this->condition($result,$classes,$field,$class,$params));
                return $read;
            }
            if ($result instanceof E\BinaryOp\Identical && $result->right instanceof E\ConstFetch &&
                strtolower((string)$result->right->name)==='true' && $this->onField($result->left,$field,'script')) {
                $read=$this->boundCall($result->left,$class,$params);
                $read->setAttribute('strictTrue',true);
                return $read;
            }
            if (called($result,['str_replace'])) {
                [$find,$replace,$subject]=argsOf($result,3);
                must($find instanceof E\Array_ && count($find->items)===3 && lit($replace)==='' &&
                    $subject instanceof E\MethodCall && $subject->var instanceof E\Variable &&
                    $subject->var->name==='this',$result,'expected amount grouping separators');
                foreach (['.',' ',"\u{a0}"] as $i=>$separator) {
                    $item=$find->items[$i];
                    must($item && !$item->key && !$item->byRef && !$item->unpack &&
                        lit($item->value)===$separator,$result,'unexpected grouping separator');
                }
                $read=$this->read($object,$this->boundCall($subject,$class,$params),$class,$depth+1);
                must((string)$read->name==='innerText',$result,'expected grouped text');
                $read->setAttribute('ungroup',true);
                return $read;
            }
            if ($result instanceof E\ArrayDimFetch && $result->dim && $result->var instanceof E\MethodCall &&
                $result->var->var instanceof E\Variable && $result->var->var->name==='this') {
                $key=$this->literal($result->dim,$class,$params);
                $read=$this->read($object,$this->boundCall($result->var,$class,$params),$class,$depth+1);
                must($key instanceof S\Int_ && $read->getAttribute('trimCells'),$result,'expected a cell index');
                $read->setAttribute('cellIndex',$key->value);
                return $read;
            }
        }
        if (count($body)===3 && $last instanceof T\Return_ && $last->expr instanceof E\Ternary &&
            called($last->expr->else,['explode'])) {
            return $this->splitScript($body,$field,$class,$params);
        }
        if ($numeric && $last instanceof T\Return_ && (count($body)===5 && $last->expr instanceof E\Cast\Double ||
            count($body)===3 && $last->expr instanceof E\Cast\Int_ && $body[1] instanceof T\If_)) {
            return $this->numericRead($body,$object,$class,$params,$depth);
        }
        if ($numeric && count($body)===6 && $last instanceof T\Return_ &&
            $last->expr instanceof E\Cast\Int_ && $body[4] instanceof T\If_) {
            [$pause,$driver,$assignment,$filter,$guard]=$body;
            $wait=$this->readWait($pause,$object,$class,$params,$depth);
            $local=$this->driverSetup($driver,$classes,$field,$params);
            $raw=$assignment->expr ?? null;
            $digits=$filter->expr ?? null;
            $fresh=static fn($v)=>$v instanceof E\Variable && is_string($v->name) &&
                !isset($params[$v->name]) && !in_array($v->name,[$local,'this'],true);
            $empty=static fn($v)=>$v instanceof S\String_ && $v->value==='';
            must($assignment instanceof T\Expression && $raw instanceof E\Assign && $fresh($raw->var) &&
                $raw->expr instanceof E\Cast\String_ && $filter instanceof T\Expression &&
                $digits instanceof E\Assign && $fresh($digits->var) && $digits->var->name!==$raw->var->name &&
                $digits->expr instanceof E\BinaryOp\Coalesce && $empty($digits->expr->right) &&
                called($digits->expr->left,['preg_replace']),$call,'expected integer text filter');
            [$pattern,$replacement,$subject]=argsOf($digits->expr->left,3);
            must(lit($pattern)==='/[^\d-]/u' && $empty($replacement) && $subject instanceof E\Variable &&
                $subject->name===$raw->var->name && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
                $guard->cond instanceof E\BinaryOp\Identical && $guard->cond->left instanceof E\Variable &&
                $guard->cond->left->name===$digits->var->name && $empty($guard->cond->right) &&
                $last->expr->expr instanceof E\Variable && $last->expr->expr->name===$digits->var->name,
                $call,'expected guarded signed integer');
            $this->scriptTimeout($guard->stmts[0],$params+[$raw->var->name=>true]);
            $read=$this->locatorStep($raw->expr->expr,$local,$class,$params);
            must((string)$read->name==='innerText',$call,'expected numeric inner text');
            $read->setAttribute('readWait',$wait);
            $read->setAttribute('numericRead','digits');
            return $read;
        }
        if (count($body)===2 && $body[0] instanceof T\Expression && $last instanceof T\Return_ &&
            $last->expr instanceof E\Cast\Int_ && called($last->expr->expr,['preg_replace']) &&
            (string)$method->returnType==='int') {
            $set=$body[0]->expr;
            [$pattern,$replacement,$subject]=argsOf($last->expr->expr,3);
            must($set instanceof E\Assign && $set->var instanceof E\Variable && is_string($set->var->name) &&
                !isset($params[$set->var->name]) && $set->var->name!=='this' &&
                $set->expr instanceof E\Cast\String_ && $this->onField($set->expr->expr,$field,'script') &&
                $subject instanceof E\Variable && $subject->name===$set->var->name &&
                lit($pattern)==='/\D+/' && lit($replacement)==='',$last,'expected decimal page label');
            $read=$this->boundCall($set->expr->expr,$class,$params);
            argsOf($read,1);
            $read->setAttribute('digitCount',true);
            return $read;
        }
        $return=array_pop($body);
        if ($numeric && !$depth && $return instanceof T\Return_ && $return->expr instanceof E\Array_ &&
            end($body) instanceof T\If_ && (string)$method->returnType==='array') {
            return $this->namedCellCounts($body,$classes,$field,$class,$params,$return->expr);
        }
        if ($return instanceof T\Return_ && called($return->expr,['array_values'])) {
            [$filter]=argsOf($return->expr,1);
            must(called($filter,['array_filter']),$return,'expected filtered cells');
            [$map,$predicate]=argsOf($filter,2);
            must(called($map,['array_map']) && $predicate instanceof E\ArrowFunction &&
                !$predicate->byRef && count($predicate->params)===1,$return,'expected cell filter');
            $param=$predicate->params[0];
            $test=$predicate->expr;
            must(!$param->byRef && !$param->variadic && !$param->default && (string)$param->type==='string' &&
                (string)$predicate->returnType==='bool' && $test instanceof E\BinaryOp\NotIdentical &&
                $test->left instanceof E\Variable && $test->left->name===$param->var->name &&
                $test->right instanceof S\String_ && $test->right->value==='',$return,'expected nonempty cell test');
            $read=$this->trimmedCells($body,$classes,$field,$class,$params,$map);
            $read->setAttribute('nonemptyCells',true);
            return $read;
        }
        if ($return instanceof T\Return_ && called($return->expr,['array_map'])) {
            return $this->trimmedCells($body,$classes,$field,$class,$params,$return->expr);
        }
        must($return instanceof T\Return_ && $return->expr,$call,'complex page read');
        if (count($body)===2 && $body[0] instanceof T\Expression && ($lookup=$body[0]->expr) instanceof E\Assign &&
            called($lookup->expr,['array_search']) && $body[1] instanceof T\If_) {
            [$needle,$headers,$strict]=argsOf($lookup->expr,3);
            $needle=$this->literal($needle,$class,$params);
            $headers=$this->literal($headers,$class,$params);
            $guard=$body[1];
            must($needle instanceof S\String_ && $headers instanceof E\Array_ && $strict instanceof E\ConstFetch &&
                strtolower((string)$strict->name)==='true' && $lookup->var instanceof E\Variable &&
                is_string($lookup->var->name) && $lookup->var->name!=='this' && !isset($params[$lookup->var->name]) &&
                !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
                $guard->cond instanceof E\BinaryOp\Identical && $guard->cond->left instanceof E\Variable &&
                $guard->cond->left->name===$lookup->var->name && $guard->cond->right instanceof E\ConstFetch &&
                strtolower((string)$guard->cond->right->name)==='false',$guard,'expected strict column lookup');
            $this->scriptTimeout($guard->stmts[0],$params,$class);
            $names=[];
            foreach ($headers->items as $item) {
                must(!$item->key && $item->value instanceof S\String_,$headers,'expected literal columns');
                $names[]=$item->value->value;
            }
            $index=array_search($needle->value,$names,true);
            must($index!==false,$guard,'unknown column');
            $params[$lookup->var->name]=new S\Int_($index);
            $body=[];
        }
        // A pure selector local can be shared by the readiness check and
        // the locator. Leave the actual Playwright handle to driverSetup.
        while (($set=$body[0]->expr ?? null) instanceof E\Assign &&
            !$set->expr instanceof E\MethodCall && !$set->expr instanceof E\Cast) {
            must($body[0] instanceof T\Expression && $set->var instanceof E\Variable &&
                is_string($set->var->name) && $set->var->name!=='this' &&
                !isset($params[$set->var->name]),$call,'unexpected selector local');
            $params[$set->var->name]=$this->literal($set->expr,$class,$params);
            array_shift($body);
        }
        if (!$depth && !$caller && $numeric && $body && (called($return->expr,['json_decode']) ||
            ($return->expr instanceof E\Ternary && called($return->expr->else,['json_decode'])))) {
            return $this->measuredJson($body,$object,$class,$params,$return->expr,$method->returnType);
        }
        if ($call->hasAttribute('descriptionGetter') && !$body && called($return->expr,['str_replace']) &&
            $method->returnType instanceof Identifier && (string)$method->returnType==='string') {
            [$spaces,$replacement,$choice]=argsOf($return->expr,3);
            must($spaces instanceof E\Array_ && count($spaces->items)===2 &&
                $replacement instanceof S\String_ && $replacement->value===' ' &&
                $choice instanceof E\Ternary && $choice->else instanceof S\String_ && $choice->else->value==='' &&
                $choice->if instanceof E\MethodCall && $choice->if->var instanceof E\Variable &&
                $choice->if->var->name==='this' && $choice->if->name instanceof Identifier,
                $return,'expected guarded description');
            foreach (["\u{00a0}","\u{202f}"] as $i=>$space) {
                $item=$spaces->items[$i];
                must($item && !$item->key && !$item->unpack && !$item->byRef &&
                    $item->value instanceof S\String_ && $item->value->value===$space,$spaces,'expected nonbreaking spaces');
            }
            $read=$this->read($object,$this->boundCall($choice->if,$class,$params),$class,$depth+1);
            must((string)$read->name==='innerText',$choice,'expected description text');
            $read->setAttribute('visibleText',$this->condition($choice->cond,$classes,$field,$class,$params,pending:self::UNCONFIRMED));
            $read->setAttribute('normalizedSpaces',true);
            return $read;
        }
        if (!$depth && !$body && $return->expr instanceof E\Ternary &&
            $return->expr->else instanceof S\String_ && $return->expr->else->value==='' &&
            called($return->expr->if,['trim']) && (string)$method->returnType==='string') {
            [$text]=argsOf($return->expr->if,1);
            must($text instanceof E\MethodCall && $text->var instanceof E\Variable &&
                $text->var->name==='this' && $text->name instanceof Identifier,$return,'expected guarded text read');
            $read=$this->read($object,$this->boundCall($text,$class,$params),$class,$depth+1);
            must((string)$read->name==='innerText',$return,'expected visible inner text');
            $read->setAttribute('trimText',true);
            $read->setAttribute('visibleText',$this->condition($return->expr->cond,$classes,$field,$class,$params));
            return $read;
        }
        if (count($body)===2 && $body[1] instanceof T\If_ && $return->expr instanceof E\Cast\String_) {
            $set=$body[0]->expr ?? null;
            $guard=$body[1];
            must($body[0] instanceof T\Expression && $set instanceof E\Assign &&
                $set->var instanceof E\Variable && is_string($set->var->name) && $set->var->name!=='this' &&
                !isset($params[$set->var->name]) && $set->expr instanceof E\MethodCall &&
                $this->onField($set->expr,$field,'script') && !$guard->else && !$guard->elseifs &&
                count($guard->stmts)===1 && $guard->cond instanceof E\BinaryOp\Identical &&
                $guard->cond->left instanceof E\Variable && $guard->cond->left->name===$set->var->name &&
                $guard->cond->right instanceof E\ConstFetch && strtolower((string)$guard->cond->right->name)==='null' &&
                $return->expr->expr instanceof E\Variable && $return->expr->expr->name===$set->var->name,
                $call,'expected required script result');
            $this->scriptTimeout($guard->stmts[0],$params);
            $read=$this->boundCall($set->expr,$class,$params);
            $read->setAttribute('requiredScript',$guard->getStartLine());
            $read->setAttribute('pageCast','string');
            return $read;
        }
        // A tab switch must run at the point of observation, even inside
        // a short-circuited expression. Never lift it into test setup.
        if ($numeric && !$depth && count($body)===1 && $method->returnType instanceof Identifier && (string)$method->returnType==='int' &&
            $body[0] instanceof T\Expression && $body[0]->expr instanceof E\MethodCall &&
            $body[0]->expr->var instanceof E\Variable && $body[0]->expr->var->name==='this' &&
            $return->expr instanceof E\MethodCall && $return->expr->var instanceof E\Variable &&
            $return->expr->var->name==='this' && $return->expr->name instanceof Identifier) {
            $steps=$this->expand($object,[$this->boundCall($body[0]->expr,$class,$params)],false,1,$class);
            $read=$this->read($object,$this->boundCall($return->expr,$class,$params),$class,1,true);
            must((string)$read->name==='count' && $read->hasAttribute('locatorChain'),$return,'expected locator count');
            foreach ($steps as $step) {
                must($step->hasAttribute('guardedWait') || $step->hasAttribute('visibilityPoll') ||
                    $step->hasAttribute('locatorChain') || in_array((string)$step->name,['click','assertVisible','assertEnabled'],true),
                    $step,'unsupported count setup');
            }
            $read->setAttribute('beforeRead',$steps);
            return $read;
        }
        // A direct action can also live behind a menu. Evaluate the two
        // early returns before clicking or probing the menu item.
        if ($numeric && !$depth && count($body)===4 && (string)$method->returnType==='bool' &&
            $body[0] instanceof T\If_ && $body[2] instanceof T\If_ && $body[1] instanceof T\Expression &&
            ($assign=$body[1]->expr) instanceof E\Assign && $assign->var instanceof E\Variable &&
            is_string($assign->var->name) && $assign->var->name!=='this' && !isset($params[$assign->var->name]) &&
            $assign->expr instanceof S\String_ && $body[3] instanceof T\Expression &&
            $this->onField($body[3]->expr,$field,'click') && $return->expr instanceof E\MethodCall) {
            $guards=[];
            foreach ([0=>'true',2=>'false'] as $i=>$expected) {
                $guard=$body[$i];
                must(!$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
                    $guard->stmts[0] instanceof T\Return_ && $guard->stmts[0]->expr instanceof E\ConstFetch &&
                    strtolower((string)$guard->stmts[0]->expr->name)===$expected,$guard,'expected menu early return');
                if ($i===2) $params[$assign->var->name]=$assign->expr;
                $guards[]=$this->condition($guard->cond,$classes,$field,$class,$params);
            }
            $read=clone $call;
            $read->setAttribute('menuRead',[$guards,$this->actionBlock([$body[3]],$object,$class,$params,0),
                $this->condition($return->expr,$classes,$field,$class,$params)]);
            return $read;
        }
        if ($numeric && !$depth && count($body)===5 && $method->returnType instanceof Identifier &&
            (string)$method->returnType==='bool' && $body[1] instanceof T\Expression &&
            ($assign=$body[1]->expr) instanceof E\Assign && $assign->var instanceof E\Variable &&
            is_string($assign->var->name) && $assign->var->name!=='this' && !isset($params[$assign->var->name]) &&
            $assign->expr instanceof S\String_ && $return->expr instanceof E\MethodCall &&
            $return->expr->var instanceof E\Variable && $return->expr->var->name==='this' &&
            $return->expr->name instanceof Identifier) {
            $params[$assign->var->name]=$assign->expr;
            unset($body[1]);
            $steps=$this->actionBlock($body,$object,$class,$params,0);
            $read=$this->read($object,$this->boundCall($return->expr,$class,$params),$class,1);
            must($read->hasAttribute('optionalVisibility'),$return,'expected optional menu probe');
            $read->setAttribute('beforeProbe',$steps);
            return $read;
        }
        if ($numeric && !$depth && $body && $method->returnType instanceof Identifier &&
            (string)$method->returnType==='bool') {
            $result=$return->expr;
            $negate=$result instanceof E\BooleanNot;
            if ($negate) $result=$result->expr;
            $after=[];
            // Preserve a stored result when the helper closes the menu
            // before returning. Cleanup must not affect the observation.
            if ($result instanceof E\Variable && count($body)>=3 &&
                ($set=$body[count($body)-3]->expr ?? null) instanceof E\Assign &&
                $set->var instanceof E\Variable && is_string($set->var->name) &&
                $set->var->name===$result->name && $result->name!=='this' && !isset($params[$result->name]) &&
                $set->expr instanceof E\MethodCall && $set->expr->var instanceof E\Variable &&
                $set->expr->var->name==='this') {
                [$assignment,$close,$wait]=array_splice($body,-3);
                must($assignment instanceof T\Expression && $close instanceof T\Expression &&
                    $this->onField($close->expr,$field,'script'),$close,'expected menu cleanup script');
                $after=[$this->boundCall($close->expr,$class,$params),
                    ...$this->actionBlock([$wait],$object,$class,$params,0)];
                $result=$set->expr;
            }
            if ($result instanceof E\MethodCall && $result->var instanceof E\Variable &&
                $result->var->name==='this' && $result->name instanceof Identifier &&
                (count($result->args)===2 || $after)) {
                $read=$this->read($object,$this->boundCall($result,$class,$params),$class,1);
                must($read->hasAttribute('optionalVisibility'),$return,'expected bounded visibility result');
                $read->setAttribute('beforeProbe',$this->actionBlock($body,$object,$class,$params,0));
                $read->setAttribute('afterProbe',$after);
                $read->setAttribute('negateProbe',$negate);
                return $read;
            }
        }
        $wait=null;
        if (($body[0]->expr ?? null) instanceof E\MethodCall) {
            $wait=$this->readWait(array_shift($body),$object,$class,$params,$depth);
        }
        $expr=$return->expr;
        $asInteger=$numeric && $expr instanceof E\Cast\Int_ && called($expr->expr,['trim']);
        if ($asInteger) $expr=$expr->expr;
        $trim=called($expr,['trim']);
        if ($trim) [$expr]=argsOf($expr,1);
        if ($expr instanceof E\Variable && $body) {
            $last=array_pop($body);
            $set=$last->expr ?? null;
            must($last instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
                is_string($expr->name) && $expr->name===$set->var->name && !isset($params[$expr->name]) &&
                $expr->name!=='this',$return,'expected returned read local');
            $expr=$set->expr;
        }
        $cast=$expr instanceof E\Cast ? $expr : null;
        if ($cast) $expr=$cast->expr;
        must(count($body)<=1 && $expr instanceof E\MethodCall && $expr->name instanceof Identifier,$call,'expected browser read');
        if ($body) {
            $local=$this->driverSetup($body[0],$classes,$field,$params);
            $read=$this->locatorStep($expr,$local,$class,$params);
        } elseif ($expr->var instanceof E\Variable && $expr->var->name==='this') {
            $read=$this->read($object,$this->boundCall($expr,$class,$params),$class,$depth+1,$numeric);
            must(!($cast || $trim) || !$read->hasAttribute('splitScript'),$expr,'unexpected list conversion');
            must(!($cast || $trim) || !$read->hasAttribute('numericRead'),$expr,'unexpected numeric conversion');
            must(!$cast || !$read->hasAttribute('pageCast'),$expr,'multiple page read casts');
        } else {
            must($this->onField($expr,$field,(string)$expr->name),$expr,'not a page read');
            $read=$this->boundCall($expr,$class,$params);
        }
        if ($wait) {
            $operation=(string)$read->name;
            $direct=!$depth && !$caller && in_array($operation,['script','isVisible'],true);
            must(($direct || in_array($operation,['innerText','getAttribute','isEnabled'],true)) &&
                !$read->hasAttribute('readWait') &&
                !$read->hasAttribute('numericRead'),$expr,'expected a single wait before reading text');
            $read->setAttribute('readWait',$wait);
        }
        if ($cast) {
            $kind=match(true) {
                $cast instanceof E\Cast\Bool_=>'bool',
                $cast instanceof E\Cast\String_=>'string',
                $cast instanceof E\Cast\Int_=>'int',
                default=>throw new DomainException('unsupported page read cast')
            };
            $read->setAttribute('pageCast',$kind);
        }
        if ($trim) {
            must(in_array((string)$read->name,['innerText','inputValue','textContent','text'],true) ||
                ((string)$read->name==='script' && $read->getAttribute('pageCast')==='string'),$expr,'expected text to trim');
            $read->setAttribute('trimText',true);
            if ($asInteger) $read->setAttribute('numericRead','integer');
        }
        return $read;
    }
}
