<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Identifier, Arg};

trait BrowserSelects
{
    // Match only the fixed, known selector grammar. Never evaluate arbitrary
    // regular expressions from a test or infer behavior from a helper name.
    private function optionBranch(array $body, array $params): array
    {
        $guard=$body[0] ?? null;
        if (!$guard instanceof T\If_ || !$guard->cond instanceof E\BinaryOp\Identical ||
            !called($guard->cond->left,['preg_match'])) return $body;
        $expected='/:(text-is|has-text)\\(["\'](.+?)["\']\\)/u';
        [$regex,$selector,$captures]=argsOf($guard->cond->left,3);
        $return=$guard->stmts[0] ?? null;
        $call=$return->expr ?? null;
        must(!$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->cond->right instanceof S\Int_ && $guard->cond->right->value===1 &&
            $regex instanceof S\String_ && $regex->value===$expected &&
            $selector instanceof E\Variable && is_string($selector->name) &&
            isset($params[$selector->name]) &&
            $captures instanceof E\Variable && is_string($captures->name) && !isset($params[$captures->name]) &&
            $return instanceof T\Return_ && $call instanceof E\MethodCall && $call->var instanceof E\Variable &&
            $call->var->name==='this' && $call->name instanceof Identifier,$guard,'unsupported option discriminator');
        $source=$params[$selector->name];
        if ($source instanceof S\String_) {
            must(preg_match($expected,$source->value,$groups)===1,$guard,'expected text option selector');
            $label=new S\String_($groups[2]);
        } else {
            // The operator must precede all runtime values. Capture the
            // label only after the actual selector has become visible.
            $prefix='';
            $stack=[$source];
            while ($stack) {
                $part=array_pop($stack);
                if ($part instanceof E\BinaryOp\Concat) {
                    array_push($stack,$part->right,$part->left);
                } elseif ($part instanceof S\String_) $prefix.=$part->value;
                else break;
            }
            must($source->hasAttribute('pageConcat') &&
                preg_match('/:(text-is|has-text)\(["\x27]$/u',$prefix,$groups)===1 &&
                substr_count($prefix,':text-is(')+substr_count($prefix,':has-text(')===1,
                $guard,'expected static option operator');
            $label=new E\Variable('@option',['pageOption'=>[$source,strlen($prefix)],'pageConcat'=>true]);
        }
        $args=argsOf($call,count($call->args));
        must(count($args)>=2 && $args[1] instanceof E\BinaryOp\Identical &&
            $args[1]->right instanceof S\String_ && $args[1]->right->value==='text-is',$call,'unexpected option matcher');
        foreach ([2=>$args[0],1=>$args[1]->left] as $i=>$arg) {
            must($arg instanceof E\ArrayDimFetch && $arg->var instanceof E\Variable &&
                $arg->var->name===$captures->name && $arg->dim instanceof S\Int_ &&
                $arg->dim->value===$i,$arg,'unexpected option capture');
        }
        $bound=clone $call;
        $bound->args[0]=new Arg($label);
        $bound->args[1]=new Arg(new E\ConstFetch(new PhpParser\Node\Name($groups[1]==='text-is' ? 'true' : 'false')));
        return [new T\Return_($bound)];
    }

    // A locator is live, but range(0, count() - 1) is evaluated once.
    private function fillLocatorRange(array $body, array $object, T\Class_ $class, array $params, int $depth): array
    {
        [$before,$page,$list,$loop,$last]=$body;
        foreach ([$page,$list] as $entry) {
            $set=$entry->expr ?? null;
            must($entry instanceof T\Expression && $set instanceof E\Assign && $set->expr instanceof E\MethodCall &&
                $set->var instanceof E\Variable && is_string($set->var->name) && $set->var->name!=='this' &&
                !isset($params[$set->var->name]) && !isset($seen[$set->var->name]),$entry,'invalid locator local');
            $seen[$set->var->name]=true;
        }
        $this->handle($object[0],$object[1],$page->expr->expr);
        $on=static fn($call,$name,$target)=>$call instanceof E\MethodCall && $call->name instanceof Identifier &&
            (string)$call->name===$name && $call->var instanceof E\Variable && $call->var->name===$target;
        $locator=$list->expr->expr;
        $index=$loop->valueVar;
        must($on($locator,'locator',$page->expr->var->name) && !$loop->byRef && !$loop->keyVar &&
            $index instanceof E\Variable && is_string($index->name) && $index->name!=='this' &&
            !isset($params[$index->name]) && !isset($seen[$index->name]) && called($loop->expr,['range']) &&
            count($loop->stmts)===1 && $loop->stmts[0] instanceof T\Expression &&
            $last instanceof T\Return_ && $last->expr instanceof E\Variable && $last->expr->name==='this',
            $loop,'expected locator range');
        [$start,$end]=argsOf($loop->expr,2);
        $fill=$loop->stmts[0]->expr;
        $target=$list->expr->var->name;
        must($start instanceof S\Int_ && $start->value===0 && $end instanceof E\BinaryOp\Minus &&
            $end->right instanceof S\Int_ && $end->right->value===1 && $on($end->left,'count',$target) &&
            !$end->left->args && $fill instanceof E\MethodCall && $fill->name instanceof Identifier &&
            (string)$fill->name==='fill' && $on($fill->var,'nth',$target),$loop,'expected indexed fill');
        [$nth]=argsOf($fill->var,1);
        must($nth instanceof E\Variable && $nth->name===$index->name,$nth,'unexpected range index');
        $step=clone $fill;
        $selector=$this->literal(argsOf($locator,1)[0],$class,$params);
        $value=$this->literal(argsOf($fill,1)[0],$class,$params);
        must($selector instanceof S\String_ && $selector->value!=='' && $value instanceof S\String_,
            $fill,'expected fixed locator and input');
        $step->setAttribute('fillRange',[$selector->value,$value->value]);
        return [...$this->actionBlock([$before],$object,$class,$params,$depth),$step];
    }

    // Capture the number of matches before any click can change the DOM.
    private function indexedRows(array $body, array $object, T\Class_ $class, array $params, int $depth): array
    {
        [$classes,$field]=$object;
        [$first,$empty,$loop,$last]=$body;
        $set=$first->expr ?? null;
        $init=$loop->init[0] ?? null;
        $test=$loop->cond[0] ?? null;
        $next=$loop->loop[0] ?? null;
        $local=$loop->stmts[0]->expr ?? null;
        must($first instanceof T\Expression && $set instanceof E\Assign && $set->expr instanceof E\MethodCall &&
            $set->expr->var instanceof E\Variable && $set->expr->var->name==='this' &&
            count($loop->init)===1 && count($loop->cond)===1 && count($loop->loop)===1 &&
            $init instanceof E\Assign && $init->expr instanceof S\Int_ && $init->expr->value===0 &&
            $test instanceof E\BinaryOp\Smaller && $next instanceof E\PostInc &&
            count($loop->stmts)>=2 && $loop->stmts[0] instanceof T\Expression && $local instanceof E\Assign &&
            $last instanceof T\Return_ && $last->expr instanceof E\Variable && $last->expr->name==='this',
            $loop,'expected an indexed row loop');
        foreach ([$set->var,$init->var,$local->var] as $var) {
            must($var instanceof E\Variable && is_string($var->name) && $var->name!=='this' &&
                !isset($params[$var->name]) && !isset($seen[$var->name]),$loop,'expected a fresh row local');
            $seen[$var->name]=true;
        }
        $count=$set->var->name;
        $index=$init->var->name;
        must($test->left instanceof E\Variable && $test->left->name===$index &&
            $test->right instanceof E\Variable && $test->right->name===$count &&
            $next->var instanceof E\Variable && $next->var->name===$index &&
            $empty->cond instanceof E\BinaryOp\Identical && $empty->cond->left instanceof E\Variable &&
            $empty->cond->left->name===$count && $empty->cond->right instanceof S\Int_ &&
            $empty->cond->right->value===0 && !$empty->else && !$empty->elseifs && count($empty->stmts)===1 &&
            $empty->stmts[0] instanceof T\Expression && $empty->stmts[0]->expr instanceof E\Throw_,
            $loop,'invalid row count or empty guard');
        $error=$empty->stmts[0]->expr->expr;
        must($error instanceof E\New_ && $error->class instanceof PhpParser\Node\Name &&
            $this->name($error->class)==='RuntimeException',$empty,'expected missing row error');
        [$message]=argsOf($error,1);
        must($message instanceof E\BinaryOp\Concat && $message->right instanceof E\MethodCall,
            $empty,'expected row diagnosis');
        $prefix=$this->pollString($this->literal($message->left,$class,$params));
        $diagnosis=$this->screenDiagnosis($message->right,$classes,$field,$class);
        $size=$this->countProbe($set->expr,$classes,$field,$class,$params);
        $start=clone $set->expr;
        $start->setAttribute('indexedRows',[$size,$prefix,$diagnosis]);
        $params[$index]=new E\Variable('@index',['countTarget'=>'_row_index']);
        $params[$local->var->name]=$this->literal($local->expr,$class,$params);
        $actions=$this->actionBlock(array_slice($loop->stmts,1),$object,$class,$params,$depth);
        $end=clone $set->expr;
        $end->setAttribute('guardEnd',true);
        return [$start,...$actions,$end];
    }

    // Bind validated diagnostic arguments separately from selector templates.
    // Compile fixed durations with PHP's own rounding rules.
    private function waitFailure(T $failure, T\Class_ $class, array $params, ?string $observed=null): E
    {
        if ($observed!==null) {
            must(!isset($params[$observed]),$failure,'overwritten menu parameter');
            $params[$observed]=new E\Variable('@observed',['pageString'=>'menu_observed']);
        }
        $this->scriptTimeout($failure,$params);
        $message=$this->timeoutMessage($failure);
        if (!called($message,['sprintf'])) return $this->literal($message,$class,$params);
        $args=argsOf($message,count($message->args));
        $format=array_shift($args);
        must($format instanceof S\String_,$message,'expected a literal wait format');
        return $this->waitFormat($format,$args,$class,$params,$observed);
    }

    private function waitFormat(S\String_ $format, array $args, T\Class_ $class, array $params, ?string $observed=null): E
    {
        must(substr_count($format->value,'%')===count($args) &&
            preg_match_all('/%s|%\.[0-9]f/',$format->value,$formats)===count($args),
            $format,'expected string wait diagnostic');
        $parts=preg_split('/%s|%\.[0-9]f/',$format->value);
        $result=new S\String_(array_shift($parts));
        foreach ($args as $i=>$arg) {
            if ($formats[0][$i]!=='%s') {
                $duration=$this->literal($arg,$class,$params);
                must($duration instanceof S\Float_ || $duration instanceof S\Int_,$arg,'expected fixed wait duration');
                $arg=new S\String_(sprintf($formats[0][$i],$duration->value));
            } elseif ($arg instanceof E\Ternary) {
                must($observed!==null && $arg->else->name===$observed && $arg->cond->right->value==='',
                    $arg,'expected empty menu observation');
                $id='@empty'.$i;
                $params[$id]=new E\Variable($id,['pageString'=>'menu_observed','emptyMenuLabel'=>$arg->if->value]);
                $arg=new E\Variable($id);
            }
            $result=new E\BinaryOp\Concat(new E\BinaryOp\Concat($result,$arg),new S\String_($parts[$i]));
        }
        return $this->literal($result,$class,$params);
    }

    // Some menus may already be open. Check before each click and during
    // the bounded wait afterwards. A null option means only open the menu.
    private function openRetry(array $body, array $object, T\Class_ $class, array $params, int $depth): array
    {
        [$classes,$field]=$object;
        global $pp;
        $hasOption=count($body)===4;
        if ($hasOption) {
            [$initial,$binding,$loop,$failure]=$body;
            $set=$binding->expr ?? null;
            must($binding instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
                is_string($set->var->name) && !isset($params[$set->var->name]) &&
                $set->expr instanceof E\BinaryOp\Coalesce && $set->expr->left instanceof E\Variable &&
                is_string($set->expr->left->name) && isset($params[$set->expr->left->name]),$loop,'invalid menu target');
            $option=$params[$set->expr->left->name];
            $params[$set->var->name]=$this->literal($set->expr,$class,$params);
        } else {
            [$initial,$loop,$failure]=$body;
        }
        $init=$loop->init[0] ?? null;
        $cond=$loop->cond[0] ?? null;
        $step=$loop->loop[0] ?? null;
        must(count($loop->init)===1 && count($loop->cond)===1 && count($loop->loop)===1 &&
            $init instanceof E\Assign && $init->var instanceof E\Variable && is_string($init->var->name) &&
            !isset($params[$init->var->name]) && $init->expr instanceof S\Int_ && $init->expr->value===0 &&
            $cond instanceof E\BinaryOp\Smaller && $cond->left instanceof E\Variable &&
            $cond->left->name===$init->var->name && $step instanceof E\PostInc && $step->var instanceof E\Variable &&
            $step->var->name===$init->var->name && count($loop->stmts)===4,$loop,'unsupported menu counter');
        $max=$this->literal($cond->right,$class,$params);
        must($max instanceof S\Int_ && $max->value>0 && $max->value<=100,$loop,'invalid menu limit');
        [$guard,$open,$deadline,$poll]=$loop->stmts;
        $return=$guard->stmts[$hasOption ? 1 : 0] ?? null;
        if ($hasOption) {
            $choose=$guard->stmts[0] ?? null;
            must($choose instanceof T\If_ && !$choose->else && !$choose->elseifs && count($choose->stmts)===1 &&
                $choose->cond instanceof E\BinaryOp\NotIdentical && $choose->cond->left instanceof E\Variable &&
                $choose->cond->left->name===$set->expr->left->name && $choose->cond->right instanceof E\ConstFetch &&
                strtolower((string)$choose->cond->right->name)==='null',$loop,'unexpected option branch');
        }
        must($guard instanceof T\If_ && !$guard->else && !$guard->elseifs &&
            count($guard->stmts)===($hasOption ? 2 : 1) && $return instanceof T\Return_ &&
            $return->expr instanceof E\Variable && $return->expr->name==='this' &&
            $deadline instanceof T\Expression && $poll instanceof T\While_ && count($poll->stmts)===2 &&
            $pp->prettyPrint([$poll->stmts[0]])===$pp->prettyPrint([$guard]),$loop,'unexpected menu branch');
        $expand=function(T $stmt) use($object,$class,$params,$depth): array {
            must($stmt instanceof T\Expression && $stmt->expr instanceof E\MethodCall &&
                $stmt->expr->var instanceof E\Variable && $stmt->expr->var->name==='this',$stmt,'expected menu action');
            $action=$this->boundCall($stmt->expr,$class,$params);
            return $this->expand($object,[$action],false,$depth+1,$class);
        };
        $test=$this->condition($guard->cond,$classes,$field,$class,$params);
        [$timeout,$interval]=$this->pauseTiming($deadline,$poll->cond,$poll->stmts[1],$field,$class,$params);
        $actions=$expand($initial);
        $marker=static function(string $kind,mixed $data=true) use($initial): E\MethodCall {
            $op=clone $initial->expr;
            $op->setAttribute('menuRetry',[$kind,$data]);
            return $op;
        };
        $actions[]=$marker('begin',$max->value);
        $actions[]=$marker('already',$test);
        if ($hasOption) array_push($actions,...$expand($open));
        else {
            must($open instanceof T\Expression && $this->onField($open->expr,$field,'click'),$loop,'expected menu toggle');
            $actions[]=$this->boundCall($open->expr,$class,$params);
        }
        $actions[]=$marker('poll',[$this->condition($guard->cond,$classes,$field,$class,$params,pending:'false'),$timeout,$interval]);
        $actions[]=$marker('end',$this->waitFailure($failure,$class,$params));
        if ($hasOption && !$option instanceof E\ConstFetch) array_push($actions,...$expand($choose->stmts[0]));
        return $actions;
    }

    // A bounded menu retry opens, probes and optionally clicks the option,
    // then closes and waits only on failure, including the last attempt.
    private function selectRetry(array $body, array $object, T\Class_ $class, array $params, int $depth): array
    {
        [$classes,$field]=$object;
        [$initial,$loop,$failure]=$body;
        $init=$loop->init[0] ?? null;
        $cond=$loop->cond[0] ?? null;
        $step=$loop->loop[0] ?? null;
        must(count($loop->init)===1 && count($loop->cond)===1 && count($loop->loop)===1 &&
            $init instanceof E\Assign && $init->var instanceof E\Variable && is_string($init->var->name) &&
            !isset($params[$init->var->name]) && $init->expr instanceof S\Int_ && $init->expr->value===1 &&
            $cond instanceof E\BinaryOp\SmallerOrEqual && $cond->left instanceof E\Variable &&
            $cond->left->name===$init->var->name && $step instanceof E\PostInc && $step->var instanceof E\Variable &&
            $step->var->name===$init->var->name && count($loop->stmts)===4,$loop,'unsupported retry counter');
        $max=$this->literal($cond->right,$class,$params);
        must($max instanceof S\Int_ && $max->value>0 && $max->value<=100,$loop,'invalid retry limit');
        [$open,$guard,$close,$wait]=$loop->stmts;
        $return=$guard->stmts[array_key_last($guard->stmts ?? []) ?? 0] ?? null;
        must($initial instanceof T\Expression && $initial->expr instanceof E\MethodCall &&
            $initial->expr->var instanceof E\Variable && $initial->expr->var->name==='this' &&
            $open instanceof T\Expression && $this->onField($open->expr,$field,'click') &&
            $guard instanceof T\If_ && !$guard->else && !$guard->elseifs && $return instanceof T\Return_ &&
            $return->expr instanceof E\Variable && $return->expr->name==='this' &&
            $close instanceof T\Expression && $this->onField($close->expr,$field,'script') &&
            $wait instanceof T\Expression && $this->onField($wait->expr,$field,'wait'),$loop,'invalid retry body');
        $both=$guard->cond instanceof E\BinaryOp\BooleanAnd;
        $test=$both ? $guard->cond->left : $guard->cond;
        $direct=!$both && count($guard->stmts)===1;
        must($test instanceof E\MethodCall && $test->var instanceof E\Variable && $test->var->name==='this' &&
            count($guard->stmts)===($both || $direct ? 1 : 2),$guard,'unexpected retry branch');
        $read=$this->read($object,$this->boundCall($test,$class,$params),$class);
        if ($direct) {
            must($read->hasAttribute('scriptLoop'),$test,'expected direct option script retry');
        } else {
            $poll=$read->getAttribute('optionalVisibility');
            must($poll,$guard,'expected visibility retry');
            $choose=$both ? $guard->cond->right : ($guard->stmts[0]->expr ?? null);
            must(($both || $guard->stmts[0] instanceof T\Expression) && $choose instanceof E\MethodCall &&
                $choose->var instanceof E\Variable && $choose->var->name==='this',$guard,'expected option action');
            $choose=$this->boundCall($choose,$class,$params);
        }
        $actions=$this->expand($object,[$this->boundCall($initial->expr,$class,$params)],false,$depth+1,$class);
        $marker=static function(string $kind,mixed $data=true) use($test): E\MethodCall {
            $op=clone $test;
            $op->setAttribute('menuRetry',[$kind,$data]);
            return $op;
        };
        $actions[]=$marker('begin',$max->value);
        $actions[]=$this->boundCall($open->expr,$class,$params);
        if (!$direct) $actions[]=$marker('visible',$poll);
        if ($direct) {
            $actions[]=$marker('directProbe',$read->getAttribute('scriptLoop'));
        } elseif ($both) {
            $probe=$this->read($object,$choose,$class);
            must($probe->hasAttribute('scriptLoop'),$choose,'expected option script retry');
            $actions[]=$marker('probe',$probe->getAttribute('scriptLoop'));
        } else {
            array_push($actions,...$this->expand($object,[$choose],false,$depth+1,$class));
            $actions[]=$marker('chosen');
        }
        $actions[]=$this->boundCall($close->expr,$class,$params);
        $actions[]=$this->boundCall($wait->expr,$class,$params);
        $actions[]=$marker('end',$this->waitFailure($failure,$class,$params));
        return $actions;
    }
}
