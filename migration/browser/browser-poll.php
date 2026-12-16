<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

trait BrowserPolling
{
    // Capture the original rows before an action. A debounced search may
    // leave the same rows visible, so the poll can finish without a change.
    private int $snapshotIndex=0;

    private function snapshotRead(array $object, T\Class_ $class, array $params, E $expr): ?E\MethodCall
    {
        if (!$expr instanceof E\MethodCall || !$expr->var instanceof E\Variable ||
            $expr->var->name!=='this' || !$expr->name instanceof Identifier) return null;
        $name=(string)$expr->name;
        $scope=$class->getMethod($name)?->isPrivate() ? [$class] : $object[0];
        foreach ($scope as $owner) {
            if (!$method=$owner->getMethod($name)) continue;
            $body=$method->stmts ?? [];
            if (!$method->returnType instanceof Identifier || (string)$method->returnType!=='string' ||
                !(end($body)->expr ?? null) instanceof E\Cast\String_) return null;
            return $this->stringScript($object,$class,$params,$expr);
        }
        return null;
    }

    private function stringScript(array $object, T\Class_ $class, array $params, E\MethodCall $call): E\MethodCall
    {
        must($call->var instanceof E\Variable && $call->var->name==='this' &&
            $call->name instanceof Identifier,$call,'expected local snapshot reader');
        $read=$this->read($object,$this->boundCall($call,$class,$params),$class);
        must((string)$read->name==='script' && $read->getAttribute('pageCast')==='string' &&
            !$read->hasAttribute('locatorChain'),$call,'expected string script snapshot');
        return $read;
    }

    private function changeWait(array $body, array $object, T\Class_ $class, array $params): E\MethodCall
    {
        [$init,$loop,$after]=$body;
        $guard=$loop->stmts[0] ?? null;
        must($init instanceof T\Expression && count($loop->stmts)===2 && $guard instanceof T\If_ &&
            !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->cond instanceof E\BinaryOp\NotIdentical && $guard->cond->left instanceof E\MethodCall,
            $loop,'expected change guard');
        foreach ([$guard->stmts[0],$after] as $return) {
            must($return instanceof T\Return_ && $return->expr instanceof E\Variable &&
                $return->expr->name==='this',$loop,'expected fluent change wait');
        }
        $old=$this->literal($guard->cond->right,$class,$params);
        must($old->getAttribute('scriptSnapshot'),$guard,'expected previous browser snapshot');
        $read=$this->stringScript($object,$class,$params,$guard->cond->left);
        [$timeout,$delay]=$this->pauseTiming($init,$loop->cond,$loop->stmts[1],$object[1],$class,$params);
        $step=clone $loop->stmts[1]->expr;
        $step->setAttribute('changeWait',[$read,$old->getAttribute('pageString'),$timeout,$delay]);
        return $step;
    }

    // A private navigation probe reads one pathname per iteration. A page
    // transition can destroy the JS context, in which case PHP uses a fallback.
    // Preserve the short-circuit search over a fixed list of labels.
    private function anyVisible(T\ClassMethod $fn, E\MethodCall $call, array $classes, T\Class_ $class,
        string $field, int $depth): string
    {
        must($call->var instanceof E\Variable && $call->var->name==='this' &&
            $fn->isPrivate() && !$fn->isStatic() && !$fn->byRef && !$fn->params &&
            $fn->returnType instanceof Identifier && (string)$fn->returnType==='bool' &&
            count($fn->stmts)===3,$call,'expected local visibility list');
        [$init,$loop,$fallback]=$fn->stmts;
        $set=$init->expr ?? null;
        $guard=$loop->stmts[0] ?? null;
        $result=static fn($node,string $wanted)=>$node instanceof T\Return_ &&
            $node->expr instanceof E\ConstFetch && strtolower((string)$node->expr->name)===$wanted;
        must($init instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && $set->var->name!=='this' && $set->expr instanceof E\Array_ &&
            count($set->expr->items)>0 && count($set->expr->items)<=32 && !$loop->byRef && !$loop->keyVar &&
            $loop->expr instanceof E\Variable && $loop->expr->name===$set->var->name &&
            $loop->valueVar instanceof E\Variable && is_string($loop->valueVar->name) &&
            !in_array($loop->valueVar->name,['this',$set->var->name],true) && count($loop->stmts)===1 &&
            $guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->cond instanceof E\MethodCall && count($guard->cond->args)===1 &&
            $result($guard->stmts[0],'true') && $result($fallback,'false'),$call,'expected first visible label');
        $this->firstVisible($classes,$field,$guard->cond);
        [$selector]=argsOf($guard->cond,1);
        $tests=[];
        foreach ($set->expr->items as $item) {
            must($item && !$item->key && !$item->byRef && !$item->unpack && $item->value instanceof S\String_,
                $call,'expected literal visibility labels');
            $query=$this->literal($selector,$class,[$loop->valueVar->name=>$item->value],$depth+1);
            must($query instanceof S\String_ && $query->value!=='',$call,'expected fixed visibility selector');
            $tests[]='browser.first_visible(&page,'.quoteRs($query->value).').await';
        }
        return '('.implode(' || ',$tests).')';
    }

    private function pathPredicate(E\MethodCall $probe, T\Class_ $class, string $field): string
    {
        $body=static function (E $call, string $type) use ($class): array {
            must($call instanceof E\MethodCall && !$call->args && $call->var instanceof E\Variable &&
                $call->var->name==='this' && $call->name instanceof Identifier,$call,'expected local path reader');
            $fn=$class->getMethod((string)$call->name);
            must($fn && $fn->isPrivate() && !$fn->isStatic() && !$fn->byRef && !$fn->params &&
                $fn->returnType instanceof Identifier && (string)$fn->returnType===$type &&
                count($fn->stmts ?? [])===2,$call,'unsupported path reader');
            return $fn->stmts;
        };
        [$assign,$return]=$body($probe,'bool');
        $set=$assign->expr ?? null;
        $or=$return->expr ?? null;
        must($assign instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && $set->var->name!=='this' && $return instanceof T\Return_ &&
            $or instanceof E\BinaryOp\BooleanOr && $or->left instanceof E\BinaryOp\Identical &&
            called($or->right,['str_starts_with']),$probe,'expected path or prefix');
        [$path,$prefix]=argsOf($or->right,2);
        must($path instanceof E\Variable && $path->name===$set->var->name &&
            $or->left->left instanceof E\Variable && $or->left->left->name===$path->name &&
            $or->left->right instanceof S\String_ && $prefix instanceof S\String_,$probe,'invalid path comparison');
        [$try,$last]=$body($set->expr,'string');
        must($try instanceof T\TryCatch && !$try->finally && count($try->stmts)===1 && count($try->catches)===1 &&
            $try->stmts[0] instanceof T\Expression && $last instanceof T\Return_,$probe,'expected guarded path read');
        $catch=$try->catches[0];
        $read=$try->stmts[0]->expr;
        must(count($catch->types)===1 && $this->name($catch->types[0])==='Throwable' &&
            count($catch->stmts)===1 && $catch->stmts[0] instanceof T\Return_ &&
            $catch->stmts[0]->expr instanceof S\String_ && $read instanceof E\Assign &&
            $read->var instanceof E\Variable && is_string($read->var->name) && $read->var->name!=='this' &&
            $read->expr instanceof E\Cast\String_ && $this->onField($read->expr->expr,$field,'script'),
            $probe,'invalid guarded path read');
        [$script]=argsOf($read->expr->expr,1);
        $choice=$last->expr;
        must($script instanceof S\String_ && $script->value==='window.location.pathname' &&
            $choice instanceof E\Ternary && $choice->cond instanceof E\BinaryOp\Identical &&
            $choice->cond->left instanceof E\Variable && $choice->cond->left->name===$read->var->name &&
            $choice->cond->right instanceof S\String_ && $choice->cond->right->value==='' &&
            $choice->if instanceof S\String_ && $choice->else instanceof E\Variable &&
            $choice->else->name===$read->var->name,$probe,'invalid empty path fallback');
        return '{ let path=browser_script(&page,"window.location.pathname".into()).await.and_then(browser_string); '.
            'let path=match path.as_deref() { Ok("")=>'.quoteRs($choice->if->value).', Ok(p)=>p, Err(_)=>'.
            quoteRs($catch->stmts[0]->expr->value).' }; path=='.quoteRs($or->left->right->value).
            ' || path.starts_with('.quoteRs($prefix->value).') }';
    }

    // A subclass can advance a fixture before delegating each observation
    // to the caller's callback. Validate the entire wrapper and parent loop.
    private function pollWrapper(T\ClassMethod $method, array $parents): array
    {
        foreach ($method->params as $p) must(!$p->byRef && !$p->variadic,$p,'invalid callback parameter');
        $return=$method->stmts[0];
        $delegate=$return->expr ?? null;
        must($return instanceof T\Return_ && $delegate instanceof E\StaticCall &&
            $delegate->class instanceof Name && (string)$delegate->class==='parent' &&
            $delegate->name instanceof Identifier && (string)$delegate->name===(string)$method->name,
            $return,'expected parent poll');
        [$wrapper,$label,$timeout]=argsOf($delegate,3);
        [$probe,$what,$seconds]=array_map(static fn($p)=>$p->var->name,$method->params);
        must($wrapper instanceof E\Closure && !$wrapper->params && !$wrapper->static && !$wrapper->byRef &&
            !$wrapper->returnType && !$wrapper->attrGroups && count($wrapper->uses)===1 &&
            !$wrapper->uses[0]->byRef && $wrapper->uses[0]->var->name===$probe &&
            $label instanceof E\Variable && $label->name===$what &&
            $timeout instanceof E\Variable && $timeout->name===$seconds && count($wrapper->stmts)===2,
            $return,'unsupported poll wrapper');
        [$advance,$result]=$wrapper->stmts;
        $step=$advance->expr ?? null;
        must($advance instanceof T\Expression && $step instanceof E\StaticCall && !$step->args &&
            $step->class instanceof Name && str_starts_with($this->name($step->class),'Tests\\') &&
            $step->name instanceof Identifier && $result instanceof T\Return_ &&
            $result->expr instanceof E\FuncCall && $result->expr->name instanceof E\Variable &&
            $result->expr->name->name===$probe && !$result->expr->args,$return,'invalid poll callback forwarding');
        foreach ($parents as $owner) {
            if ($parent=$owner->getMethod((string)$method->name)) {
                must(!$parent->isPrivate() && !$parent->isStatic() && !$parent->byRef &&
                    count($parent->params)===3 && $parent->params[0]->type instanceof Identifier &&
                    (string)$parent->params[0]->type==='callable',
                    $return,'invalid parent callback helper');
                return [$parent,new E\StaticCall(new Name\FullyQualified($this->name($step->class)),$step->name)];
            }
        }
        throw new DomainException('missing parent poll');
    }

    // Match the semantics of a do/while that repeatedly calls a zero-argument
    // probe until the result is neither null nor false. In particular 0 succeeds.
    public function backendPoll(array $object, E\MethodCall $call): ?array
    {
        [$classes,$field]=$object;
        if (!$call->name instanceof Identifier) return null;
        $parents=array_values($classes);
        while ($class=array_shift($parents)) {
            if ($method=$class->getMethod((string)$call->name)) break;
        }
        if (!$method || count($method->params)!==3 || !$method->params[0]->type instanceof Identifier ||
            (string)$method->params[0]->type!=='callable') return null;
        must($method->isPublic() && !$method->isStatic() && !$method->byRef,$call,'invalid callback helper');
        $default=$method->params[2]->default;
        $step=null;
        if (count($method->stmts ?? [])===1) [$method,$step]=$this->pollWrapper($method,$parents);
        $body=$method->stmts ?? [];
        must(count($body)===3 &&
            $body[0] instanceof T\Expression && $body[1] instanceof T\Do_ && $body[2] instanceof T\Expression,
            $call,'unsupported callback helper');
        foreach ($method->params as $p) must(!$p->byRef && !$p->variadic,$p,'invalid callback parameter');
        [$probe,$label,$seconds]=array_map(static fn($p)=>$p->var->name,$method->params);
        $args=argsOf($call,count($call->args));
        $callback=$args[0] ?? null;
        $timeout=$args[2] ?? $default;
        must(count($args)>=2 && count($args)<=3 && ($callback instanceof E\ArrowFunction || $callback instanceof E\Closure) &&
            !$callback->byRef && !$callback->params && !$callback->attrGroups,$call,'expected zero-argument probe');
        $init=$body[0]->expr;
        $loop=$body[1];
        $end=$body[2]->expr;
        $limit=$loop->cond;
        must($init instanceof E\Assign && $init->var instanceof E\Variable && is_string($init->var->name) &&
            $init->expr instanceof E\BinaryOp\Plus && $this->clock($init->expr->left) &&
            $init->expr->right instanceof E\Variable && $init->expr->right->name===$seconds &&
            $limit instanceof E\BinaryOp\Smaller && $this->clock($limit->left) &&
            $limit->right instanceof E\Variable && $limit->right->name===$init->var->name &&
            count($loop->stmts)===3,$call,'unsupported backend deadline');
        [$assignment,$guard,$wait]=$loop->stmts;
        $set=$assignment->expr ?? null;
        must($assignment instanceof T\Expression && $set instanceof E\Assign &&
            $set->var instanceof E\Variable && is_string($set->var->name) &&
            count(array_unique([$probe,$label,$seconds,$set->var->name,$init->var->name]))===5 &&
            $set->expr instanceof E\FuncCall && $set->expr->name instanceof E\Variable &&
            $set->expr->name->name===$probe && !$set->expr->args &&
            $guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->stmts[0] instanceof T\Return_ && $guard->stmts[0]->expr instanceof E\Variable &&
            $guard->stmts[0]->expr->name===$set->var->name && $guard->cond instanceof E\BinaryOp\BooleanAnd &&
            $wait instanceof T\Expression && $this->onField($wait->expr,$field,'wait'),$call,'unsupported backend probe');
        foreach (['left'=>'null','right'=>'false'] as $side=>$constant) {
            $test=$guard->cond->$side;
            must($test instanceof E\BinaryOp\NotIdentical && $test->left instanceof E\Variable &&
                $test->left->name===$set->var->name && $test->right instanceof E\ConstFetch &&
                strtolower((string)$test->right->name)===$constant,$guard,'unsupported backend predicate');
        }
        must($end instanceof E\Throw_ && $end->expr instanceof E\New_ && $end->expr->class instanceof Name &&
            $this->name($end->expr->class)==='RuntimeException',$end,'expected backend timeout');
        [$message]=argsOf($end->expr,1);
        $parts=called($message,['sprintf']) ? argsOf($message,count($message->args)) : [$message];
        foreach ($parts as $part) $this->diagnostic($part,[$label=>true,$seconds=>true]);
        [$interval]=argsOf($wait->expr,1);
        foreach ([$timeout,$interval] as $duration) {
            must(($duration instanceof S\Int_ || $duration instanceof S\Float_) &&
                $duration->value>=0.001 && $duration->value<=3600,$loop,'unsupported backend duration');
        }
        return [$callback,$args[1],(int)round($timeout->value*1000),(int)round($interval->value*1000),$step];
    }

    // A table can finish with rows or any one of a list of empty states.
    // The foreach body must only return this on success. Keep the original
    // iteration order and evaluate each visibility probe lazily.
    private function tableWait(array $body, array $classes, string $field, T\Class_ $class, array $params): E\MethodCall
    {
        [$setup,$init,$loop,$final]=$body;
        $set=$setup->expr ?? null;
        [$first,$each,$delay]=$loop->stmts;
        must($setup instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($params[$set->var->name]) && $set->expr instanceof E\Array_ &&
            $each instanceof T\Foreach_ && !$each->byRef && !$each->keyVar && $each->expr instanceof E\Variable &&
            $each->expr->name===$set->var->name && $each->valueVar instanceof E\Variable &&
            is_string($each->valueVar->name) && count($each->stmts)===1,$loop,'unsupported table alternatives');
        $item=$each->valueVar->name;
        $list=$this->literal($set->expr,$class,$params);
        must($list->items && count($list->items)<=64 && !isset($params[$item]) && $item!==$set->var->name &&
            !in_array($init->expr->var->name ?? null,[$item,$set->var->name],true),$each,'invalid table labels');
        $next=$each->stmts[0];
        must($next instanceof T\If_ && $next->cond instanceof E\MethodCall,$each,'expected table probe');
        foreach ([$first,$next] as $guard) {
            must($guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
                $guard->stmts[0] instanceof T\Return_ && $guard->stmts[0]->expr instanceof E\Variable &&
                $guard->stmts[0]->expr->name==='this',$loop,'unsupported table success branch');
        }
        $test=clone $first;
        foreach ($list->items as $entry) {
            must(!$entry->key && $entry->value instanceof S\String_,$each,'expected literal table label');
            $step=$this->boundCall($next->cond,$class,[$item=>$entry->value]+$params);
            $test->cond=new E\BinaryOp\BooleanOr($test->cond,$step);
        }
        $loop=clone $loop;
        $loop->stmts=[$test,$delay];
        return $this->guardedWait([$init,$loop,$final],$classes,$field,$class,$params);
    }

    // A timeout may explain the failure by checking a fixed set of
    // visible messages, then distinguishing an empty table from no table.
    private function screenDiagnosis(E\MethodCall $call, array $classes, string $field, T\Class_ $class): string
    {
        $method=$call->name instanceof Identifier ? $class->getMethod((string)$call->name) : null;
        must($method && $method->isPrivate() && !$method->isStatic() && !$method->byRef &&
            !$call->args && !$method->params && $call->var instanceof E\Variable && $call->var->name==='this' &&
            (string)$method->returnType==='string' && count($method->stmts)===4,$call,'expected screen diagnosis');
        [$first,$loop,$fallback,$last]=$method->stmts;
        $set=$first->expr ?? null;
        $guard=$loop->stmts[0] ?? null;
        $simple=static fn($branch)=>$branch instanceof T\If_ && !$branch->else && !$branch->elseifs &&
            count($branch->stmts)===1 && $branch->stmts[0] instanceof T\Return_;
        must($first instanceof T\Expression && $set instanceof E\Assign && $set->expr instanceof E\Array_ &&
            $set->var instanceof E\Variable && $loop instanceof T\Foreach_ && !$loop->byRef &&
            $loop->expr instanceof E\Variable && $loop->expr->name===$set->var->name &&
            $loop->keyVar instanceof E\Variable && $loop->valueVar instanceof E\Variable &&
            count($loop->stmts)===1 && $simple($guard) && $guard->stmts[0]->expr instanceof E\Variable &&
            $guard->stmts[0]->expr->name===$loop->valueVar->name && $simple($fallback) &&
            $last instanceof T\Return_,$call,'expected ordered screen diagnostics');
        $names=[$set->var->name,$loop->keyVar->name,$loop->valueVar->name];
        must(count(array_filter($names,'is_string'))===3 && count(array_unique($names))===3 &&
            !in_array('this',$names,true),$call,'invalid screen diagnosis locals');
        $code='';
        $seen=[];
        foreach ($set->expr->items as $item) {
            must($item && !$item->unpack && !$item->byRef && $item->key instanceof S\String_ &&
                !is_numeric($item->key->value) && !isset($seen[$item->key->value]),$call,'expected unique message');
            $seen[$item->key->value]=true;
            $test=$this->condition($guard->cond,$classes,$field,$class,[$loop->keyVar->name=>$item->key]);
            $code.='if '.$test.' { '.quoteRs(lit($item->value)).' } else ';
        }
        $test=$this->condition($fallback->cond,$classes,$field,$class,[]);
        return $code.'if '.$test.' { '.quoteRs(lit($fallback->stmts[0]->expr)).' } else { '.quoteRs(lit($last->expr)).' }';
    }

    private function countProbe(E\MethodCall $expr, array $classes, string $field, T\Class_ $class, array $params): string
    {
        $read=$this->read([$classes,$field],$this->boundCall($expr,$class,$params),$class);
        if ((string)$read->name==='script' && $read->getAttribute('pageCast')==='int') {
            [$source]=argsOf($read,1);
            must($source instanceof S\String_ && !$read->hasAttribute('requiredScript') &&
                !$read->hasAttribute('trimText') && !$read->hasAttribute('splitScript'),$expr,'expected count script');
            return 'browser_script(&page, '.quoteRs($source->value).'.to_owned()).await?.number()? as i64';
        }
        $chain=$read->getAttribute('locatorChain',[]);
        must((string)$read->name==='count' && !$read->args && count($chain)===1 &&
            (string)$chain[0]->name==='locator' && in_array($read->getAttribute('pageCast'),[null,'int'],true),
            $expr,'expected locator count');
        $selector=quoteRs(lit(argsOf($chain[0],1)[0]));
        return '{ let tab=page.playwright().clone(); laravel_browser::run(async move { tab.locator('.$selector.').count().await }).await? as i64 }';
    }

    // Preserve the order of competing conditions and capture the browser only
    // on timeout. A failure toast must win even if success is also visible.
    private function competingWait(array $body, array $classes, string $field, T\Class_ $class, array $params): E\MethodCall
    {
        [$init,$loop,$capture,$final]=$body;
        must(count($loop->stmts)===3 && $capture instanceof T\Expression &&
            $this->onField($capture->expr,$field,'screenshot'),$loop,'expected timeout screenshot');
        $loop=clone $loop;
        $first=array_shift($loop->stmts);
        $failure=$first->stmts[0]->expr ?? null;
        must($first instanceof T\If_ && !$first->else && !$first->elseifs && count($first->stmts)===1 &&
            $first->stmts[0] instanceof T\Expression && $failure instanceof E\Throw_ &&
            $failure->expr instanceof E\New_ && $failure->expr->class instanceof Name &&
            $this->name($failure->expr->class)==='RuntimeException',$loop,'unsupported failure guard');
        [$message]=argsOf($failure->expr,1);
        must($message instanceof E\BinaryOp\Concat && $message->left instanceof S\String_ &&
            $message->right instanceof E\Cast\String_ && $this->onField($message->right->expr,$field,'text'),
            $message,'unsupported failure message');
        [$target]=argsOf($message->right->expr,1);
        $action=$this->guardedWait([$init,$loop,$final],$classes,$field,$class,$params);
        $action->setAttribute('failureGuard',[$this->condition($first->cond,$classes,$field,$class,$params),
            lit($message->left),lit($this->literal($target,$class,$params))]);
        $action->setAttribute('timeoutCapture',$this->boundCall($capture->expr,$class,$params));
        return $action;
    }

    private function inputWait(array $body, array $classes, string $field, T\Class_ $class, array $params): E\MethodCall
    {
        [$setup,$init,$seed,$loop,$final]=$body;
        $driver=$this->driverSetup($setup,$classes,$field,$params);
        $var=$seed->expr ?? null;
        $guard=$loop->stmts[0] ?? null;
        must($seed instanceof T\Expression && $var instanceof E\Assign && $var->var instanceof E\Variable &&
            is_string($var->var->name) && $var->var->name!==$driver && !isset($params[$var->var->name]) &&
            $var->expr instanceof S\String_ && $var->expr->value==='' && count($loop->stmts)===2 &&
            $guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===2,
            $loop,'unsupported input wait');
        [$reading,$test]=$guard->stmts;
        $set=$reading->expr ?? null;
        must($reading instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            $set->var->name===$var->var->name && $set->expr instanceof E\Cast\String_ &&
            $test instanceof T\If_ && $test->cond instanceof E\BinaryOp\Identical &&
            $test->cond->left instanceof E\Variable && $test->cond->left->name===$var->var->name &&
            $guard->cond instanceof E\MethodCall,$guard,'invalid live input comparison');
        [$selector]=argsOf($guard->cond,1);
        must($selector instanceof E\Variable && is_string($selector->name),$guard,'expected input selector');
        $this->locatorRead($set->expr->expr,$driver,$selector->name,'inputValue',$guard->cond);
        $query=$this->pollString($this->literal($selector,$class,$params));
        $wanted=$this->pollString($this->literal($test->cond->right,$class,$params));
        $loop=clone $loop;
        $branch=clone $test;
        $branch->cond=$guard->cond;
        $loop->stmts[0]=$branch;
        $params[$var->var->name]=$var->expr;
        $params[$driver]=new S\String_('');
        $action=$this->guardedWait([$init,$loop,$final],$classes,$field,$class,$params);
        $wait=$action->getAttribute('guardedWait');
        $wait[0].=' && { let query='.$query.'.to_owned(); let tab=page.playwright().clone(); '.
            'laravel_browser::run(async move { tab.locator(&query).first().input_value(None).await }).await? } == '.$wanted;
        $action->setAttribute('guardedWait',$wait);
        return $action;
    }
}
