<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// Lower bounded Page Object script probes without loading the PHP classes.
trait BrowserScriptProbes
{
    // Poll a script, advancing a test fixture only after an unsuccessful
    // observation. Keep the final pause and the screenshot on timeout.
    private function servicedProbe(array $body, string $field, T\Class_ $class, array $params, bool $text): E\MethodCall
    {
        if (!$text) {
            $setup=array_shift($body);
            $set=$setup->expr ?? null;
            must($setup instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
                is_string($set->var->name) && !isset($params[$set->var->name]) && called($set->expr,['json_encode']),
                $setup,'expected encoded script argument');
            $params[$set->var->name]=$this->literal($set->expr,$class,$params);
        }
        [$init,$loop,$capture,$error]=$body;
        must($init instanceof T\Expression && $loop instanceof T\Do_ && count($loop->stmts)===($text ? 4 : 3) &&
            $capture instanceof T\Expression && $this->onField($capture->expr,$field,'screenshot'),
            $loop,'unsupported serviced script loop');
        $steps=$loop->stmts;
        if ($text) {
            $first=array_shift($steps);
            $set=$first->expr ?? null;
            must($first instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
                is_string($set->var->name) && !isset($params[$set->var->name]) &&
                $set->var->name!==($init->expr->var->name ?? null) && called($set->expr,['trim']),
                $first,'expected trimmed script result');
            [$cast]=argsOf($set->expr,1);
        }
        [$guard,$step,$wait]=$steps;
        $task=$step->expr ?? null;
        must($guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->stmts[0] instanceof T\Return_ && $guard->stmts[0]->expr instanceof E\Variable &&
            $step instanceof T\Expression && $task instanceof E\StaticCall && !$task->args &&
            $task->class instanceof Name && str_starts_with($this->name($task->class),'Tests\\') &&
            $task->name instanceof Identifier,$loop,'unsupported fixture step');
        if ($text) {
            must($cast instanceof E\Cast\String_ && $guard->cond instanceof E\BinaryOp\NotIdentical &&
                $guard->cond->left instanceof E\Variable && $guard->cond->left->name===$set->var->name &&
                $guard->cond->right instanceof S\String_ && $guard->cond->right->value==='' &&
                $guard->stmts[0]->expr->name===$set->var->name,$guard,'expected nonempty text return');
        } else {
            $cast=$guard->cond;
            must($cast instanceof E\Cast\Bool_ && $guard->stmts[0]->expr->name==='this',$guard,'expected fluent script guard');
        }
        must($this->onField($cast->expr,$field,'script'),$guard,'expected browser script');
        [$source]=argsOf($cast->expr,1);
        [$timeout,$delay]=$this->pauseTiming($init,$loop->cond,$wait,$field,$class,$params);
        $this->scriptTimeout($error,$params);
        $call=clone $cast->expr;
        $service=new E\StaticCall(new Name\FullyQualified($this->name($task->class)),$task->name);
        $call->setAttribute('servicedProbe',[$this->literal($source,$class,$params),
            new E\Variable('@pollStep',['pollStep'=>$service]),$timeout,$delay,
            $this->boundCall($capture->expr,$class,$params),$text]);
        return $call;
    }

    // A visible overlay may require repeated DOM actions before React
    // removes it. Preserve the final visibility check even after the deadline.
    private function dismissLoop(array $body, array $classes, string $field, T\Class_ $class, array $params): E\MethodCall
    {
        [$guard,$init,$loop,$failure]=$body;
        $set=$init->expr ?? null;
        $limit=$loop->cond->left ?? null;
        $action=$loop->stmts[0]->expr ?? null;
        $wait=$loop->stmts[1]->expr ?? null;
        $capture=$failure->stmts[0]->expr ?? null;
        must(!$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->stmts[0] instanceof T\Return_ && !$guard->stmts[0]->expr &&
            $guard->cond instanceof E\BooleanNot && $guard->cond->expr instanceof E\MethodCall &&
            $init instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\BinaryOp\Plus && $this->clock($set->expr->left) &&
            $loop->cond instanceof E\BinaryOp\BooleanAnd && $limit instanceof E\BinaryOp\Smaller &&
            $this->clock($limit->left) && $limit->right instanceof E\Variable && $limit->right->name===$set->var->name &&
            count($loop->stmts)===2 && $loop->stmts[0] instanceof T\Expression && $this->onField($action,$field,'script') &&
            $loop->stmts[1] instanceof T\Expression && $this->onField($wait,$field,'wait') &&
            !$failure->else && !$failure->elseifs && count($failure->stmts)===2 &&
            $failure->stmts[0] instanceof T\Expression && $this->onField($capture,$field,'screenshot') &&
            fingerprint($guard->cond->expr)===fingerprint($loop->cond->right) &&
            fingerprint($guard->cond->expr)===fingerprint($failure->cond),$loop,'unsupported dismissal loop');
        $this->scriptTimeout($failure->stmts[1],$params);
        $condition=$this->condition($failure->cond,$classes,$field,$class,$params);
        $timeout=$this->literal($set->expr->right,$class,$params);
        [$interval]=argsOf($wait,1);
        foreach ([$timeout,$interval] as $duration) {
            must(($duration instanceof S\Int_ || $duration instanceof S\Float_) &&
                $duration->value>=0.001 && $duration->value<=3600,$loop,'unsupported dismissal duration');
        }
        $step=$this->boundCall($action,$class,$params);
        $step->setAttribute('dismissLoop',[$condition,(int)round($timeout->value*1000),
            (int)round($interval->value*1000),$this->boundCall($capture,$class,$params)]);
        return $step;
    }

    private function scriptLoop(array $body, string $field, T\Class_ $class, array $params, bool $untilZero=false): array
    {
        $fallback=$untilZero ? null : array_pop($body);
        $loop=array_pop($body);
        $init=array_pop($body);
        foreach ($body as $stmt) {
            $set=$stmt->expr ?? null;
            must($stmt instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
                is_string($set->var->name) && !isset($params[$set->var->name]),$stmt,'unexpected probe setup');
            $params[$set->var->name]=$this->literal($set->expr,$class,$params);
        }
        $set=$init->expr ?? null;
        must($init instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\BinaryOp\Plus && $this->clock($set->expr->left) &&
            ($loop instanceof T\Do_ || $loop instanceof T\While_) && $loop->cond instanceof E\BinaryOp\Smaller &&
            $this->clock($loop->cond->left) && $loop->cond->right instanceof E\Variable &&
            $loop->cond->right->name===$set->var->name && count($loop->stmts)===3,$init,'invalid script deadline');
        [$observe,$guard,$wait]=$loop->stmts;
        $read=$observe->expr ?? null;
        $return=$guard->stmts[0] ?? null;
        must($observe instanceof T\Expression && $read instanceof E\Assign && $read->var instanceof E\Variable &&
            is_string($read->var->name) && $read->var->name!==$set->var->name && !isset($params[$read->var->name]) &&
            ($untilZero ? $read->expr instanceof E\Cast\Int_ : $read->expr instanceof E\Cast\Bool_) && $this->onField($read->expr->expr,$field,'script') &&
            $guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&

            $return instanceof T\Return_ && $wait instanceof T\Expression && $this->onField($wait->expr,$field,'wait'),
            $loop,'invalid script poll');
        $test=$guard->cond;
        $negative=!$untilZero && $test instanceof E\BooleanNot;
        if ($negative) $test=$test->expr;
        if ($untilZero) {
            must($test instanceof E\BinaryOp\Identical && $test->right instanceof S\Int_ &&
                $test->right->value===0 && !$return->expr,$guard,'expected zero count and void return');
            $test=$test->left;
        }
        must($test instanceof E\Variable && $test->name===$read->var->name,$guard,'different script result');
        [$source]=argsOf($read->expr->expr,1);
        [$interval]=argsOf($wait->expr,1);
        $timeout=$this->literal($set->expr->right,$class,$params);
        foreach ([$timeout,$interval] as $duration) {
            must(($duration instanceof S\Int_ || $duration instanceof S\Float_) &&
                $duration->value>=0.001 && $duration->value<=3600,$loop,'unsupported script poll duration');
        }
        if ($untilZero) {
            // Falling off the end of a void helper is a normal timeout.
            must($loop instanceof T\Do_,$loop,'expected immediate counter probe');
        } elseif ($fallback instanceof T\Return_) {
            must($return->expr instanceof E\ConstFetch && strtolower((string)$return->expr->name)==='true' &&
                $fallback->expr instanceof E\ConstFetch && strtolower((string)$fallback->expr->name)==='false',
                $loop,'expected boolean script result');
        } else {
            must($return->expr instanceof E\Variable && $return->expr->name==='this',$loop,'expected fluent script result');
            $this->scriptTimeout($fallback,$params,$class);
        }
        return [$this->literal($source,$class,$params),(int)round($timeout->value*1000),
            (int)round($interval->value*1000),$loop instanceof T\Do_,$negative];
    }

    private function scriptTimeout(T $stmt, array $params, ?T\Class_ $class=null): void
    {
        $error=$stmt->expr->expr ?? null;
        must($stmt instanceof T\Expression && $stmt->expr instanceof E\Throw_ &&
            $error instanceof E\New_ && $error->class instanceof Name &&
            $this->name($error->class)==='RuntimeException',$stmt,'missing script timeout exception');
        [$message]=argsOf($error,1);
        $parts=called($message,['sprintf']) ? argsOf($message,count($message->args)) : [$message];
        foreach ($parts as $part) {
            if ($part instanceof E\Ternary) {
                must($part->cond instanceof E\BinaryOp\Identical && $part->cond->left instanceof E\Variable &&
                    $part->cond->right instanceof S\String_ && $part->if instanceof S\String_ &&
                    $part->else instanceof E\Variable && $part->else->name===$part->cond->left->name,
                    $part,'unsupported empty diagnostic');
                $part=$part->else;
            }
            $this->diagnostic($part,$params,$class);
        }
    }

    private function scriptGuard(array $body, array $classes, string $field, T\Class_ $class, array $params): E\MethodCall
    {
        [$guard,$log,$fail]=$body;
        $return=$guard->stmts[0] ?? null;
        $set=$log->expr ?? null;
        must(!$guard->else && !$guard->elseifs && count($guard->stmts)===1 && $return instanceof T\Return_ &&
            $return->expr instanceof E\Variable && $return->expr->name==='this' &&
            $guard->cond instanceof E\MethodCall && $guard->cond->var instanceof E\Variable &&
            $guard->cond->var->name==='this' && $guard->cond->name instanceof Identifier &&
            $log instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\Cast\String_ && $this->onField($set->expr->expr,$field,'script'),
            $guard,'unsupported script guard');
        $this->scriptTimeout($fail,$params+[$set->var->name=>true]);
        [$diagnostic]=argsOf($set->expr->expr,1);
        $call=$this->boundCall($guard->cond,$class,$params);
        $probe=$this->read([$classes,$field],$call,$class);
        must($probe->hasAttribute('scriptLoop'),$guard,'expected bounded script helper');
        $probe->setAttribute('scriptFailure',lit($this->literal($diagnostic,$class,$params)));
        return $probe;
    }
}
