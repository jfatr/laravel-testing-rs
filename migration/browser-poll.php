<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

trait BrowserPolling
{
    // The test owns the redirect assertion. If the suffix never changes,
    // take the final reading after the last pause rather than throwing.
    private function landingRead(array $body, array $object, T\Class_ $class, array $params): E\MethodCall
    {
        [$setup,$init,$loop,$fallback]=$body;
        [$observe,$guard,$wait]=$loop->stmts;
        $set=$observe->expr ?? null;
        $return=$guard->stmts[0] ?? null;
        must($init instanceof T\Expression && $observe instanceof T\Expression && $set instanceof E\Assign &&
            $set->var instanceof E\Variable && is_string($set->var->name) && $set->var->name!=='this' &&
            !isset($params[$set->var->name]) && $set->var->name!==($init->expr->var->name ?? null) &&
            $set->expr instanceof E\MethodCall && !$set->expr->args &&
            $guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->cond instanceof E\BooleanNot && called($guard->cond->expr,['str_ends_with']) &&
            $return instanceof T\Return_ && $return->expr instanceof E\Variable &&
            $return->expr->name===$set->var->name && $fallback->expr instanceof E\MethodCall &&
            fingerprint($fallback->expr)===fingerprint($set->expr),$loop,'expected URL suffix wait');
        [$target,$suffix]=argsOf($guard->cond->expr,2);
        must($target instanceof E\Variable && $target->name===$set->var->name,$guard,'expected observed URL');
        $read=$this->stringScript($object,$class,$params,$set->expr);
        must(lit(argsOf($read,1)[0])==='location.href' && !$read->hasAttribute('trimText') &&
            !$read->hasAttribute('beforeRead') && !$read->hasAttribute('readWait'),$read,'expected current URL');
        [$timeout,$delay]=$this->pauseTiming($init,$loop->cond,$wait,$object[1],$class,$params);
        $steps=$this->actionBlock([$setup],$object,$class,$params,0);
        must(count($steps)===1 && ($steps[0]->hasAttribute('frontendPath') || (string)$steps[0]->name==='click'),
            $setup,'expected redirect action');
        $read->setAttribute('landingRead',[$steps,lit($this->literal($suffix,$class,$params)),$timeout,$delay]);
        return $read;
    }

    // A redirect may happen between observations. Test every included
    // and excluded fragment against the same URL on each iteration.
    private function urlWait(array $body, array $object, T\Class_ $class, array $params, int $depth): array
    {
        [$classes,$field]=$object;
        [$init,$loop,$failure]=$body;
        [$observe,$guard,$wait]=$loop->stmts;
        $set=$observe->expr ?? null;
        $url=$set->expr->expr ?? null;
        must($init instanceof T\Expression && $observe instanceof T\Expression && $set instanceof E\Assign &&
            $set->var instanceof E\Variable && is_string($set->var->name) && $set->var->name!=='this' &&
            !isset($params[$set->var->name]) && $set->var->name!==($init->expr->var->name ?? null) &&
            $set->expr instanceof E\Cast\String_ && $url instanceof E\MethodCall && $url->name instanceof Identifier &&
            (string)$url->name==='url' && !$url->args && $url->var instanceof E\MethodCall &&
            $guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->stmts[0] instanceof T\Return_,$loop,'expected URL observation and early return');
        $this->handle($classes,$field,$url->var);
        [$timeout,$delay]=$this->pauseTiming($init,$loop->cond,$wait,$field,$class,$params);
        $this->scriptTimeout($failure,$params,$class,$classes,$field);
        $terms=[];
        $test=$guard->cond;
        while ($test instanceof E\BinaryOp\BooleanAnd) {
            array_unshift($terms,$test->right);
            $test=$test->left;
        }
        array_unshift($terms,$test);
        $conditions=[];
        foreach ($terms as $term) {
            $negate=$term instanceof E\BooleanNot;
            if ($negate) $term=$term->expr;
            must(called($term,['str_contains']),$term,'expected URL fragment check');
            [$source,$fragment]=argsOf($term,2);
            must($source instanceof E\Variable && $source->name===$set->var->name,$term,'expected the observed URL');
            $conditions[]=($negate ? '!' : '').'observed.contains('.$this->pollString($this->literal($fragment,$class,$params)).')';
        }
        $predicate='{ let observed=page.url(); '.implode(' && ',$conditions).' }';
        $step=clone $wait->expr;
        $step->setAttribute('guardedWait',[$predicate,$timeout,$delay,true]);
        $next=$guard->stmts[0]->expr;
        if ($next instanceof E\Variable && $next->name==='this') return [$step];
        must($next instanceof E\MethodCall && $next->var instanceof E\Variable && $next->var->name==='this' &&
            $next->name instanceof Identifier,$guard,'expected page action after URL match');
        return [$step,...$this->expand($object,[$this->boundCall($next,$class,$params)],true,$depth+1,$class)];
    }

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

    // A standalone OR may return true from a later arm while an earlier
    // arm is pending. It can return false only after all arms were readable.
    private const UNCONFIRMED = '{ unconfirmed.set(true); false }';

    private function confirmAlternatives(string $test): string
    {
        return '{ let deadline=std::time::Instant::now()+'.(BrowserWait::$timeout===5000 ? 'std::time::Duration::from_secs(5)' : 'laravel_testing::wait_limit()').'; loop { '.
            'let unconfirmed=std::cell::Cell::new(false); if '.$test.' { break true; } '.
            'if !unconfirmed.get() { break false; } '.
            'assert!(std::time::Instant::now()<deadline,"could not confirm browser alternatives"); '.
            'tokio::time::sleep(std::time::Duration::from_millis(10).min(deadline.saturating_duration_since(std::time::Instant::now()))).await; } }';
    }

    private function visibilitySample(string $query): string
    {
        return 'browser.sample_visible(&page, '.$query.').await.expect("checking visibility")';
    }

    private function visibilityTest(string $query, ?string $pending): string
    {
        if ($pending===null) return 'browser.first_visible(&page, '.$query.').await';
        $fallback=in_array($pending,['true','false'],true) ? '.unwrap_or('.$pending.')' : '.unwrap_or_else(|| '.$pending.')';
        return $this->visibilitySample($query).$fallback;
    }

    // A private navigation probe reads one pathname per iteration. A page
    // transition can destroy the JS context, in which case PHP uses a fallback.
    // Preserve the short-circuit search over a fixed list of labels.
    private function anyVisible(T\ClassMethod $fn, E\MethodCall $call, array $classes, T\Class_ $class,
        string $field, int $depth, ?string $pending): string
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
            $tests[]=$this->visibilityTest(quoteRs($query->value),$pending ?? self::UNCONFIRMED);
        }
        if ($pending===null) return $this->confirmAlternatives(implode(' || ',$tests));
        return $depth ? '('.implode(' || ',$tests).')' : implode(' || ',$tests);
    }

    private function scriptPath(E\FuncCall $parse, array $classes, string $field, T\Class_ $class): string
    {
        [$source,$component]=argsOf($parse,2);
        must($component instanceof E\ConstFetch && (string)$component->name==='PHP_URL_PATH' &&
            $source instanceof E\MethodCall && $source->var instanceof E\Variable && $source->var->name==='this' &&
            !$source->args && $source->name instanceof Identifier,$parse,'expected URL path from a page helper');
        $read=$this->read([$classes,$field],$source,$class);
        must($this->onField($read,$field,'script') && $read->getAttribute('pageCast')==='string' &&
            !$read->hasAttribute('requiredScript') && !$read->hasAttribute('readWait') &&
            lit(argsOf($read,1)[0])==='location.href',$parse,'expected the current browser URL');
        return 'reqwest::Url::parse(&browser_string(browser_script(&page, "location.href".into()).await?)?)?.path()';
    }

    // parse_url(..., PHP_URL_PATH) excludes the host, query and fragment.
    private function parsedPath(E\MethodCall $read, array $classes, string $field, T\Class_ $class): string
    {
        $fn=$read->name instanceof Identifier ? $class->getMethod((string)$read->name) : null;
        must($read->var instanceof E\Variable && $read->var->name==='this' && !$read->args &&
            $fn && $fn->isPrivate() && !$fn->params && !$fn->byRef && !$fn->isStatic() &&
            $fn->returnType instanceof Identifier && (string)$fn->returnType==='string' &&
            count($fn->stmts ?? [])===1 && $fn->stmts[0] instanceof T\Return_ &&
            $fn->stmts[0]->expr instanceof E\Cast\String_ && called($fn->stmts[0]->expr->expr,['parse_url']),
            $read,'expected a path reader');
        [$source,$component]=argsOf($fn->stmts[0]->expr->expr,2);
        must($component instanceof E\ConstFetch && (string)$component->name==='PHP_URL_PATH' &&
            $source instanceof E\Cast\String_ && $source->expr instanceof E\MethodCall &&
            $source->expr->name instanceof Identifier && (string)$source->expr->name==='url' &&
            !$source->expr->args && $source->expr->var instanceof E\MethodCall,$read,'expected current URL path');
        $this->handle($classes,$field,$source->expr->var);
        return 'reqwest::Url::parse(&page.url())?.path()';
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
    // A callback that reads a live preview must stay on the browser
    // executor. Validate the delegated wait and reuse its retry schedule.
    private function changedPreview(array $object, E\MethodCall $call, T\ClassMethod $method, T\Class_ $class): ?array
    {
        $body=$method->stmts ?? [];
        $cast=$body[0]->expr ?? null;
        if (count($body)!==1 || !$body[0] instanceof T\Return_ || !$cast instanceof E\Cast\Int_ ||
            !$cast->expr instanceof E\MethodCall || !($cast->expr->args[0]->value ?? null) instanceof E\Closure) return null;
        $delegate=$cast->expr;
        must($method->isPublic() && !$method->isStatic() && !$method->byRef && count($method->params)===2 &&
            $method->returnType instanceof Identifier && (string)$method->returnType==='int' &&
            $delegate->var instanceof E\Variable && $delegate->var->name==='this' &&
            $delegate->name instanceof Identifier && (string)$delegate->name!==(string)$call->name &&
            $call->var instanceof E\Variable,$call,'invalid preview helper');
        [$prior,$seconds]=$method->params;
        $args=argsOf($call,count($call->args));
        $before=$args[0] ?? null;
        must(count($args)<=2 && ($before instanceof S\Int_ || ($before instanceof E\Variable && is_string($before->name))) &&
            !$prior->byRef && !$prior->variadic && $prior->type instanceof Identifier && (string)$prior->type==='int' &&
            !$seconds->byRef && !$seconds->variadic && $seconds->type instanceof Identifier && (string)$seconds->type==='float',
            $call,'expected a previous preview and timeout');
        [$fn,$label,$duration]=argsOf($delegate,3);
        must($label instanceof S\String_ && $duration instanceof E\Variable && $duration->name===$seconds->var->name &&
            !$fn->byRef && !$fn->params && $fn->returnType instanceof PhpParser\Node\NullableType &&
            $fn->returnType->type instanceof Identifier && (string)$fn->returnType->type==='int' &&
            !$fn->static && count($fn->uses)===1 && !$fn->uses[0]->byRef && $fn->uses[0]->var->name===$prior->var->name &&
            count($fn->stmts)===2 && $fn->stmts[0] instanceof T\Expression && $fn->stmts[1] instanceof T\Return_,
            $fn,'expected preview capture');
        $set=$fn->stmts[0]->expr;
        $result=$fn->stmts[1]->expr;
        must($set instanceof E\Assign && $set->var instanceof E\Variable && is_string($set->var->name) &&
            !in_array($set->var->name,['this',$prior->var->name],true) && $set->expr instanceof E\MethodCall &&
            $set->expr->var instanceof E\Variable && $set->expr->var->name==='this' &&
            $set->expr->name instanceof Identifier && !$set->expr->args &&
            $result instanceof E\Ternary && $result->cond instanceof E\BinaryOp\BooleanAnd &&
            $result->if instanceof E\Variable && $result->if->name===$set->var->name &&
            $result->else instanceof E\ConstFetch && strtolower((string)$result->else->name)==='null',
            $fn,'expected a nullable changed preview');
        foreach ([$result->cond->left,$result->cond->right] as $i=>$test) {
            must($test instanceof E\BinaryOp\NotIdentical && $test->left instanceof E\Variable &&
                $test->left->name===$set->var->name && ($i===0
                    ? $test->right instanceof S\Int_ && $test->right->value===0
                    : $test->right instanceof E\Variable && $test->right->name===$prior->var->name),
                $fn,'expected a nonzero changed preview');
        }
        $wait=clone $delegate;
        $wait->args[2]=new PhpParser\Node\Arg($args[1] ?? $seconds->default ?? new S\Int_(0));
        $poll=$this->backendPoll($object,$wait,true);
        must($poll!==null,$wait,'missing callback wait');
        $count=$this->countProbe($set->expr,$object[0],$object[1],$class,[],true);
        $poll[0]=new E\ArrowFunction(['expr'=>new E\Variable('@changed',['changedPreview'=>[$count,$before]])]);
        return $poll;
    }

    public function backendPoll(array $object, E\MethodCall $call, bool $delegated=false): ?array
    {
        [$classes,$field]=$object;
        if (!$call->name instanceof Identifier) return null;
        $parents=array_values($classes);
        while ($class=array_shift($parents)) {
            if ($method=$class->getMethod((string)$call->name)) break;
        }
        if (!$delegated && $method && count($method->params)===2) return $this->changedPreview($object,$call,$method,$class);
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

    private function countProbe(E\MethodCall $expr, array $classes, string $field, T\Class_ $class, array $params, bool $poll=false): string
    {
        $read=$this->read([$classes,$field],$this->boundCall($expr,$class,$params),$class);
        $wrap=static fn(string $read)=>$poll ? 'Some('.$read.')' : $read;
        if ($number=$read->getAttribute('firstNumber')) return $wrap($number);
        if ($read->getAttribute('digitCount')) {
            $source=quoteRs(lit(argsOf($read,1)[0]));
            return $wrap('browser_digit_count(browser_script(&page, '.$source.'.to_owned()).await?)?');
        }
        if ((string)$read->name==='script' && $read->getAttribute('pageCast')==='int') {
            [$source]=argsOf($read,1);
            must($source instanceof S\String_ && !$read->hasAttribute('requiredScript') &&
                !$read->hasAttribute('trimText') && !$read->hasAttribute('splitScript'),$expr,'expected count script');
            return $wrap('browser_script(&page, '.quoteRs($source->value).'.to_owned()).await?.number()? as i64');
        }
        $chain=$read->getAttribute('locatorChain',[]);
        must((string)$read->name==='count' && !$read->args && count($chain)===1 &&
            (string)$chain[0]->name==='locator' && in_array($read->getAttribute('pageCast'),[null,'int'],true),
            $expr,'expected locator count');
        $selector=quoteRs(lit(argsOf($chain[0],1)[0]));
        if ($poll) return 'browser.sample_count(&page, '.$selector.').await?';
        return '{ let tab=page.playwright().clone(); laravel_browser::run(async move { TestApp::locator_count(&tab.locator('.$selector.')).await }).await?.min(100) as i64 }';
    }

    // A success toast takes priority. Only a missed probe may read the
    // rejection message, capture the modal and fail before the deadline.
    private function rejectionWait(array $body, array $object, T\Class_ $class, array $params): E\MethodCall
    {
        [$classes,$field]=$object;
        [$init,$loop,$capture,$final]=$body;
        [$success,$assignment,$guard,$wait]=$loop->stmts;
        $set=$assignment->expr ?? null;
        must($assignment instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && $set->var->name!=='this' && !isset($params[$set->var->name]) &&
            $set->var->name!==($init->expr->var->name ?? null) && $set->expr instanceof E\MethodCall &&
            $set->expr->var instanceof E\Variable && $set->expr->var->name==='this' &&
            $set->expr->name instanceof Identifier && !$set->expr->args,$loop,'expected modal message probe');
        $name=$set->var->name;
        $helper=$class->getMethod((string)$set->expr->name);
        must($helper && $helper->isPrivate() && !$helper->isStatic() && !$helper->byRef && !$helper->params &&
            $helper->returnType instanceof PhpParser\Node\NullableType && $helper->returnType->type instanceof Identifier &&
            (string)$helper->returnType->type==='string' && count($helper->stmts ?? [])===2,
            $loop,'expected nullable modal text');
        [$hidden,$text]=$helper->stmts;
        must($hidden instanceof T\If_ && !$hidden->else && !$hidden->elseifs && count($hidden->stmts)===1 &&
            $hidden->cond instanceof E\BooleanNot && $hidden->stmts[0] instanceof T\Return_ &&
            $hidden->stmts[0]->expr instanceof E\ConstFetch && strtolower((string)$hidden->stmts[0]->expr->name)==='null' &&
            $text instanceof T\Return_ && called($text->expr,['trim']),$loop,'expected hidden modal fallback');
        $visible=$this->condition($hidden->cond->expr,$classes,$field,$class,[],pending:'false');
        [$probe]=argsOf($text->expr,1);
        must($probe instanceof E\MethodCall && $probe->var instanceof E\Variable &&
            $probe->var->name==='this',$loop,'expected modal text helper');
        $read=$this->read($object,$this->boundCall($probe,$class,[]),$class);
        must((string)$read->name==='innerText',$probe,'expected modal inner text');
        $read->setAttribute('trimText',true);
        must($guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===2 &&
            $guard->cond instanceof E\BinaryOp\NotIdentical && $guard->cond->left instanceof E\Variable &&
            $guard->cond->left->name===$name && $guard->cond->right instanceof E\ConstFetch &&
            strtolower((string)$guard->cond->right->name)==='null',$loop,'expected modal rejection guard');
        [$snapshot,$error]=$guard->stmts;
        foreach ([$capture,$snapshot] as $shot) {
            must($shot instanceof T\Expression && $this->onField($shot->expr,$field,'screenshot'),
                $loop,'expected failure screenshot');
        }
        $parts=[];
        $message=$this->timeoutMessage($error);
        while ($message instanceof E\BinaryOp\Concat) {
            $part=$message->right;
            $message=$message->left;
            $parts[]=$part instanceof E\Variable && $part->name===$name
                ? '_rejection.as_str()' : $this->pollString($this->literal($part,$class,$params));
        }
        must($message instanceof S\String_ && in_array('_rejection.as_str()',$parts,true),$error,'missing rejection text');
        $parts[]=quoteRs($message->value);
        $loop=clone $loop;
        $loop->stmts=[$success,$wait];
        $action=$this->guardedWait([$init,$loop,$final],$classes,$field,$class,$params);
        $action->setAttribute('timeoutCapture',$this->boundCall($capture->expr,$class,$params));
        $action->setAttribute('rejectionGuard',[$visible,$read,$this->boundCall($snapshot->expr,$class,$params),
            '['.implode(', ',array_reverse($parts)).'].concat()']);
        return $action;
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
        $action->setAttribute('failureGuard',[$this->condition($first->cond,$classes,$field,$class,$params,pending:'false'),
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
