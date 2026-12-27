<?php
declare(strict_types=1);

use PhpParser\Node;
use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S};

// Match the polling method, reader and optional formatter as a unit. The reference methods
// live in fixtures/BrowserPanel.php. Ignore comments, positions, the JS
// expression (compiled separately) and the literal diagnostic format.
trait BrowserAmounts
{
    private function amountShape(mixed $node): mixed
    {
        $names=[];
        return $this->namelessShape($node,$names);
    }

    // The names of the locals and the text for an absent amount are free. The parameters
    // that the translation reads keep theirs.
    private function namelessShape(mixed $node, array &$names): mixed
    {
        if (is_array($node)) {
            foreach ($node as $key=>$item) $node[$key]=$this->namelessShape($item,$names);
            return $node;
        }
        if (!$node instanceof Node) return $node;
        if ($node instanceof E\Variable && is_string($node->name) &&
            !in_array($node->name,['this','description','label','expected','seconds','literal'],true)) {
            return [$node->getType(),$names[$node->name] ??= count($names)];
        }
        $shape=[$node->getType()];
        foreach ($node->getSubNodeNames() as $key) {
            $shape[$key]=$node instanceof E\Ternary && $key==='if' && $node->if instanceof S\String_ ? null :
                $this->namelessShape($node->$key,$names);
        }
        return $shape;
    }

    // Recognize the same locale parser as the footer, including its
    // treatment of one separator followed by three digits.
    private function inputComparison(E\BinaryOp\BooleanAnd $test, E\Variable $actual, array $classes, T\Class_ $class, array $params): array
    {
        $guard=$test->left;
        must($guard instanceof E\BinaryOp\NotIdentical && $guard->left instanceof E\Variable &&
            $guard->left->name===$actual->name && $guard->right instanceof S\String_ && $guard->right->value==='',
            $test,'expected nonempty amount');
        $owner=$class;
        while (!$owner->getMethod('toAmount') && $owner->extends && isset($classes[$this->name($owner->extends)])) {
            $owner=$classes[$this->name($owner->extends)];
        }
        must(hash('sha256',serialize($this->amountShape($owner->getMethod('toAmount'))))===
            '4545cc33655fd3e7dac0a15e5f2bf3c0998ed8e2d67bae7ececa6601379367db',$test,'unsupported input amount parser');
        $expr=$test->right;
        $pair=$expr instanceof E\StaticCall;
        if ($pair) {
            must(hash('sha256',serialize($this->amountShape($class->getMethod('sameAmount'))))===
                '0706945b956705b911b4ee4ab15c3699b45bc1376a811660e82c4269f3e18c95',$test,'unsupported amount equality');
            [$observed,$wanted]=argsOf($expr,2);
        } else {
            must($expr instanceof E\BinaryOp\Smaller && $expr->right instanceof S\Float_ &&
                $expr->right->value===0.005 && called($expr->left,['abs']),$test,'expected amount tolerance');
            [$diff]=argsOf($expr->left,1);
            must($diff instanceof E\BinaryOp\Minus && $diff->left instanceof E\StaticCall,$test,'expected amount difference');
            $wanted=$diff->right;
            $expr=$diff->left;
            [$observed]=argsOf($expr,1);
        }
        must($expr->class instanceof Node\Name && (string)$expr->class==='self' &&
            $expr->name instanceof Node\Identifier && (string)$expr->name===($pair?'sameAmount':'toAmount') &&
            $observed instanceof E\Variable && $observed->name===$actual->name,$test,'expected matching amount observation');
        return [$this->literal($wanted,$class,$params),$pair?'amountPair':'amountNumber'];
    }

    private function amountPattern(T\Class_ $class, T\ClassMethod $method, string $field): array
    {
        $reader=$class->getMethod('footerAmount');
        $parser=$class->getMethod('toAmount');
        must($reader && $field==='page',$method,'missing footer helpers');
        $script=$reader->stmts[1]->expr->expr ?? null;
        $exception=$method->stmts[2]->expr->expr ?? null;
        must($this->onField($script,$field,'script') && $exception instanceof E\New_ &&
            $exception->class instanceof Node\Name && $this->name($exception->class)==='RuntimeException',
            $method,'expected footer script and exception');
        [$source]=argsOf($script,1);
        [$message]=argsOf($exception,1);
        must(called($message,['sprintf']) && ($message->args[0]->value ?? null) instanceof S\String_,
            $method,'expected footer diagnostic');
        $shape=$this->amountShape([$method,$reader,$parser]);
        $shape[1]['stmts'][1]['expr']['expr']['args'][0]['value']=null;
        $shape[0]['stmts'][2]['expr']['expr']['args'][0]['value']['args'][0]['value']=null;
        return [hash('sha256',serialize($shape)),$source,$reader];
    }

    private function kpiPoll(T\Class_ $class, T\ClassMethod $method, string $field, array $params, E\MethodCall $call): E\MethodCall
    {
        $reader=$class->getMethod('kpiAmount');
        $script=$reader->stmts[1]->expr->expr ?? null;
        $exception=$method->stmts[3]->expr->expr ?? null;
        $missing=$reader->stmts[2]->stmts[0]->expr->expr ?? null;
        must($field==='page' && $this->onField($script,$field,'script') &&
            $exception instanceof E\New_ && $missing instanceof E\New_ &&
            $exception->class instanceof Node\Name && $missing->class instanceof Node\Name &&
            $this->name($missing->class)==='RuntimeException' && $this->name($exception->class)==='RuntimeException',
            $method,'expected KPI reader and timeout');
        [$source]=argsOf($script,1);
        [$message]=argsOf($exception,1);
        [$detail]=argsOf($missing,1);
        must(called($message,['sprintf']) && ($message->args[0]->value ?? null) instanceof S\String_ &&
            $detail instanceof E\BinaryOp\Concat && $detail->left instanceof E\BinaryOp\Concat &&
            $detail->left->left instanceof S\String_,$method,'expected KPI diagnostics');
        $catch=$method->stmts[2]->stmts[0]->catches[0] ?? null;
        must($catch instanceof T\Catch_ && !array_filter($catch->stmts,static fn($s)=>!$s instanceof T\Nop),
            $method,'expected empty KPI exception handler');
        $shape=$this->amountShape([$method,$reader]);
        $shape[0]['stmts'][2]['stmts'][0]['catches'][0]['stmts']=[];
        $shape[1]['stmts'][1]['expr']['expr']['args'][0]['value']=null;
        $shape[1]['stmts'][2]['stmts'][0]['expr']['expr']['args'][0]['value']['left']['left']=null;
        $shape[0]['stmts'][3]['expr']['expr']['args'][0]['value']['args'][0]['value']=null;
        $hash=hash('sha256',serialize($shape));
        must($hash==='ebc6a88415a815241ef5ac27b7635a6dd9cfe84d1e2c319d97386c6395811030',$method,'unsupported KPI amount calculation');
        $seconds=$params['seconds'];
        must(($seconds instanceof S\Int_ || $seconds instanceof S\Float_) &&
            $seconds->value>=0.001 && $seconds->value<=3600,$call,'unsupported KPI timeout');
        $encoded=$this->literal($reader->stmts[0]->expr->expr,$class,$params);
        $source=$this->literal($source,$class,['literal'=>$encoded]);
        $step=clone $call;
        $step->setAttribute('amountPoll',[$source,$params['expected'],(int)round($seconds->value*1000),'spanish']);
        $step->setAttribute('kpi',true);
        return $step;
    }

    private function amountPoll(T\Class_ $class, T\ClassMethod $method, string $field, array $params, E\MethodCall $call): E\MethodCall
    {
        [$digest,$source,$reader]=$this->amountPattern($class,$method,$field);
        $format=match ($digest) {
            'a115e37328bcac9fd779443e5cad1724777c2bcde18051a95f91f928a916fb30'=>'mixed',
            'd5e4c1fc8ace320063f032f1ac31b0a110bf9f9dd1468dd3c4f1f0d87fb9a373'=>'spanish',
            default=>throw new DomainException('line '.$method->getStartLine().' unsupported footer amount calculation'),
        };
        $seconds=$params['seconds'];
        $expected=$params['expected'];
        must(($seconds instanceof S\Int_ || $seconds instanceof S\Float_) &&
            $seconds->value>=0.001 && $seconds->value<=3600,$call,'unsupported footer timeout');
        $encoded=$this->literal($reader->stmts[0]->expr->expr,$class,['description'=>$params['description']]);
        $source=$this->literal($source,$class,['literal'=>$encoded]);
        $step=clone $call;
        $step->setAttribute('amountPoll',[$source,$expected,(int)round($seconds->value*1000),$format]);
        return $step;
    }
}
