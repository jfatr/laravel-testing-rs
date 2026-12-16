<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Identifier};

// Expand only a complete, side-effect-free setup followed by a single read
// or a single locator action. Unknown statements must keep the case in review.
trait BrowserPageReads
{
    private function callParameters(T\ClassMethod $method, E\MethodCall $call, T\Class_ $class): array
    {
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
        return $this->parameters($method,$args,$call,$class);
    }

    private function boundCall(E\MethodCall $call, T\Class_ $class, array $params): E\MethodCall
    {
        $step=clone $call;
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

    public function returnsValue(array $object, E\MethodCall $call): bool
    {
        foreach ($object[0] as $class) {
            $method=$class->getMethod((string)$call->name);
            if (!$method) continue;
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

    private function trimmedCells(array $body, array $classes, string $field, T\Class_ $class, array $params, E $result): E\MethodCall
    {
        [$callback,$list]=argsOf($result,2);
        must(called($callback,['trim']) && $callback->isFirstClassCallable() && $list instanceof E\Variable &&
            is_string($list->name) && count($body)>=2 && count($body)<=4,$result,'expected trimmed cell list');
        $last=array_pop($body);
        $setup=array_pop($body);
        $set=$last->expr ?? null;
        must($last instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            $set->var->name===$list->name && $set->expr instanceof E\MethodCall,$result,'unexpected cell source');
        if (($body[0]->expr ?? null) instanceof E\Assign) {
            $stmt=array_shift($body);
            $local=$stmt->expr;
            must($stmt instanceof T\Expression && $local->var instanceof E\Variable &&
                is_string($local->var->name) && !isset($params[$local->var->name]),$stmt,'expected local cell selector');
            $params[$local->var->name]=$this->literal($local->expr,$class,$params);
        }
        $driver=$this->driverSetup($setup,$classes,$field,$params);
        $read=$this->locatorStep($set->expr,$driver,$class,$params);
        must((string)$read->name==='allInnerTexts' && count($body)<=1,$result,'expected cell text read');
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

    private function expectationValue(E $expr, array $object, T\Class_ $class, array $params, int $depth=0): E
    {
        must($depth<12,$expr,'deep page expectation');
        if ($expr instanceof E\MethodCall && $expr->var instanceof E\Variable &&
            $expr->var->name==='this' && $expr->name instanceof Identifier) {
            $read=$this->read($object,$this->boundCall($expr,$class,$params),$class);
            return new E\Variable('@pageRead',['expectationRead'=>$read]);
        }
        if (called($expr,['in_array','implode','sprintf'])) {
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
        $return=array_pop($body);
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
            $read->setAttribute('beforeCount',$steps);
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
            must(in_array((string)$read->name,['innerText','getAttribute','isEnabled'],true) && !$read->hasAttribute('readWait') &&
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
