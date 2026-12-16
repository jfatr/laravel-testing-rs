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

    // Some menus may already be open. Check before each click and during
    // the bounded wait afterwards. A null option means only open the menu.
    private function openRetry(array $body, array $object, T\Class_ $class, array $params, int $depth): array
    {
        [$classes,$field]=$object;
        global $pp;
        [$initial,$binding,$loop,$failure]=$body;
        $set=$binding->expr ?? null;
        $init=$loop->init[0] ?? null;
        $cond=$loop->cond[0] ?? null;
        $step=$loop->loop[0] ?? null;
        must($binding instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\BinaryOp\Coalesce && $set->expr->left instanceof E\Variable &&
            is_string($set->expr->left->name) && isset($params[$set->expr->left->name]),$loop,'invalid menu target');
        $option=$params[$set->expr->left->name];
        $params[$set->var->name]=$this->literal($set->expr,$class,$params);
        must(count($loop->init)===1 && count($loop->cond)===1 && count($loop->loop)===1 &&
            $init instanceof E\Assign && $init->var instanceof E\Variable && is_string($init->var->name) &&
            !isset($params[$init->var->name]) && $init->expr instanceof S\Int_ && $init->expr->value===0 &&
            $cond instanceof E\BinaryOp\Smaller && $cond->left instanceof E\Variable &&
            $cond->left->name===$init->var->name && $step instanceof E\PostInc && $step->var instanceof E\Variable &&
            $step->var->name===$init->var->name && count($loop->stmts)===4,$loop,'unsupported menu counter');
        $max=$this->literal($cond->right,$class,$params);
        must($max instanceof S\Int_ && $max->value>0 && $max->value<=100,$loop,'invalid menu limit');
        [$guard,$open,$deadline,$poll]=$loop->stmts;
        $choose=$guard->stmts[0] ?? null;
        $return=$guard->stmts[1] ?? null;
        must($guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===2 &&
            $choose instanceof T\If_ && !$choose->else && !$choose->elseifs && count($choose->stmts)===1 &&
            $choose->cond instanceof E\BinaryOp\NotIdentical && $choose->cond->left instanceof E\Variable &&
            $choose->cond->left->name===$set->expr->left->name && $choose->cond->right instanceof E\ConstFetch &&
            strtolower((string)$choose->cond->right->name)==='null' && $return instanceof T\Return_ &&
            $return->expr instanceof E\Variable && $return->expr->name==='this' &&
            $deadline instanceof T\Expression && $poll instanceof T\While_ && count($poll->stmts)===2 &&
            $pp->prettyPrint([$poll->stmts[0]])===$pp->prettyPrint([$guard]),$loop,'unexpected menu branch');
        $expand=function(T $stmt) use($object,$class,$params,$depth): array {
            must($stmt instanceof T\Expression && $stmt->expr instanceof E\MethodCall &&
                $stmt->expr->var instanceof E\Variable && $stmt->expr->var->name==='this',$stmt,'expected menu action');
            $action=$this->boundCall($stmt->expr,$class,$params);
            return $this->expand($object,[$action],false,$depth+1,$class);
        };
        $this->scriptTimeout($failure,$params);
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
        array_push($actions,...$expand($open));
        $actions[]=$marker('poll',[$test,$timeout,$interval]);
        $actions[]=$marker('end');
        if (!$option instanceof E\ConstFetch) array_push($actions,...$expand($choose->stmts[0]));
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
        $return=$guard->stmts[array_key_last($guard->stmts ?? [])] ?? null;
        must($initial instanceof T\Expression && $initial->expr instanceof E\MethodCall &&
            $initial->expr->var instanceof E\Variable && $initial->expr->var->name==='this' &&
            $open instanceof T\Expression && $this->onField($open->expr,$field,'click') &&
            $guard instanceof T\If_ && !$guard->else && !$guard->elseifs && $return instanceof T\Return_ &&
            $return->expr instanceof E\Variable && $return->expr->name==='this' &&
            $close instanceof T\Expression && $this->onField($close->expr,$field,'script') &&
            $wait instanceof T\Expression && $this->onField($wait->expr,$field,'wait'),$loop,'invalid retry body');
        $this->scriptTimeout($failure,$params);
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
        $actions[]=$marker('end');
        return $actions;
    }
}
