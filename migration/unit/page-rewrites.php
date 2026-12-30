<?php
declare(strict_types=1);

use PhpParser\Node;
use PhpParser\Node\{Arg, Expr as E, Stmt as T, Identifier};

// `$page->unstrict(function () { … })` runs all of its steps without the rule of one element. Each step gets its own
// `unstrict` here, which is what Rust reads: a locator looks for its element only when a step uses it.
final class LocatorBlocks extends PhpParser\NodeVisitorAbstract
{
    // The call of unstrict() and its callback.
    private static function block(?Node $x): ?array
    {
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier || (string)$x->name!=='unstrict' || !$x->var instanceof E\Variable || $x->isFirstClassCallable() || count($x->args)!==1) return null;
        $fn = $x->args[0]->value;
        return ($fn instanceof E\Closure || $fn instanceof E\ArrowFunction) && !$fn->params && !$fn->byRef ? [$x,$fn] : null;
    }

    // Whether it is a step of the page, `$page->locator(…)->first()->click()`.
    private static function isOfPage(Node $x, string $page): bool
    {
        for ($parts=0; $x instanceof E\MethodCall && $x->name instanceof Identifier; $x=$x->var) ++$parts;
        return $parts>0 && $x instanceof E\Variable && $x->name===$page;
    }

    private static function step(E\MethodCall $block, E $step): E\MethodCall
    {
        return new E\MethodCall($block->var,$block->name,[new Arg(new E\ArrowFunction(['expr'=>$step],$step->getAttributes()))],$block->getAttributes());
    }

    // `count() > 0 ? first()->text() : null`: each read by itself. Null when something else could look at the page.
    private static function split(E\MethodCall $block, E $x): ?E
    {
        $page = $block->var->name;
        if (self::isOfPage($x,$page)) return self::step($block,$x);
        $x = clone $x;
        foreach ($x->getSubNodeNames() as $name) {
            if ($x->$name instanceof E && !($x->$name=self::split($block,$x->$name))) return null;
            if (is_array($x->$name) && $x->$name) return null;
        }
        return $x instanceof E\Ternary || $x instanceof E\BinaryOp || $x instanceof E\BooleanNot || $x instanceof E\Cast || $x instanceof E\ConstFetch || $x instanceof E\ClassConstFetch ||
            $x instanceof Node\Scalar || $x instanceof E\Variable && $x->name!==$page ? $x : null;
    }

    // The steps of a closure, and the one that it returns.
    private static function steps(E\MethodCall $block, E\Closure $fn): ?array
    {
        if (array_any($fn->uses,static fn($use)=>$use->byRef)) return null;
        [$page,$steps,$locators] = [$block->var->name,[],[]];
        $named = static function (Node $x) use (&$locators): Node {
            return (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,new class($locators) extends PhpParser\NodeVisitorAbstract {
                public function __construct(private array $locators) {}
                public function leaveNode(Node $node) { return $node instanceof E\Variable && is_string($node->name) ? $this->locators[$node->name] ?? null : null; }
            }))->traverse([$x])[0];
        };
        foreach ($fn->stmts as $at=>$stmt) {
            if ($stmt instanceof T\Return_) return $stmt->expr && $at===count($fn->stmts)-1 && ($given=self::split($block,$named($stmt->expr))) ? [$steps,$given] : null;
            if (!$stmt instanceof T\Expression) return null;
            $x = $stmt->expr;
            if ($x instanceof E\Assign) {
                // Only a locator, whose selector can be read again.
                $locator = $x->var instanceof E\Variable && is_string($x->var->name) && !isset($locators[$x->var->name]) && $x->var->name!==$page ? $named($x->expr) : null;
                if (!$locator || !self::isOfPage($locator,$page) || !in_array((string)$locator->name,['locator','first','last','nth'],true)) return null;
                $calls = (new PhpParser\NodeFinder)->find([$locator],static fn($n)=>$n instanceof E\CallLike && !($n instanceof E\MethodCall && self::isOfPage($n,$page)));
                if ($calls) return null;
                $locators[$x->var->name] = $locator;
                continue;
            }
            $x = $named($x);
            if (!self::isOfPage($x,$page)) return null;
            $steps[] = new T\Expression(self::step($block,$x),$stmt->getAttributes());
        }
        return [$steps,null];
    }

    public function leaveNode(Node $node)
    {
        if ($block=self::block($node)) {
            [$call,$fn] = $block;
            return $fn instanceof E\ArrowFunction && !self::isOfPage($fn->expr,(string)$call->var->name) ? self::split($call,$fn->expr) : null;
        }
        if (!$node instanceof T\Expression && !$node instanceof T\Return_) return null;
        $x = $node->expr;
        $block = self::block($x instanceof E\Assign ? $x->expr : $x);
        if (!$block || !$block[1] instanceof E\Closure || !($steps=self::steps(...$block))) return null;
        [$steps,$given] = $steps;
        $node = clone $node;
        if ($x instanceof E\Assign) {
            $node->expr = clone $x;
            $node->expr->expr = $given ?? new E\ConstFetch(new Node\Name('null'),$x->getAttributes());
        } elseif ($node instanceof T\Return_) $node->expr = $given ?? new E\ConstFetch(new Node\Name('null'),$x->getAttributes());
        elseif ($given) $node->expr = $given;
        else return $steps ?: null;
        return [...$steps,$node];
    }
}

// `$steps = []; foreach (['name', 'mail'] as $key) { $steps[$key] = function ($page) { … }; }` makes a table of closures
// that the test wrote with names: here it is the array itself.
final class ClosureTables extends PhpParser\NodeVisitorAbstract
{
    private static function table(T $first, T $loop): ?array
    {
        $set = $first instanceof T\Expression ? $first->expr : null;
        if (!$set instanceof E\Assign || !$set->var instanceof E\Variable || !is_string($name=$set->var->name) || !$set->expr instanceof E\Array_ || $set->expr->items) return null;
        if (!$loop instanceof T\Foreach_ || $loop->keyVar || $loop->byRef || !$loop->valueVar instanceof E\Variable || !is_string($key=$loop->valueVar->name) || $key===$name ||
            !$loop->expr instanceof E\Array_ || !$loop->expr->items || count($loop->stmts)!==1 || !$loop->stmts[0] instanceof T\Expression) return null;
        $item = $loop->stmts[0]->expr;
        if (!$item instanceof E\Assign || !$item->var instanceof E\ArrayDimFetch || !$item->var->var instanceof E\Variable || $item->var->var->name!==$name ||
            !$item->var->dim instanceof E\Variable || $item->var->dim->name!==$key || !$item->expr instanceof E\Closure && !$item->expr instanceof E\ArrowFunction) return null;
        if ((new PhpParser\NodeFinder)->findFirst([$item->expr],static fn($n)=>$n instanceof E\Variable && in_array($n->name,[$key,$name],true))) return null;
        $entries = [];
        foreach ($loop->expr->items as $value) {
            if (!$value || $value->key || $value->unpack || $value->byRef || !$value->value instanceof Node\Scalar\String_) return null;
            $entries[$value->value->value] = new Node\ArrayItem($item->expr,$value->value);
        }
        $table = clone $first;
        $table->expr = clone $set;
        $table->expr->expr = new E\Array_(array_values($entries),$loop->expr->getAttributes());
        // PHP keeps the last name.
        return [new T\Expression(new E\Assign($loop->valueVar,end($loop->expr->items)->value),$loop->getAttributes()),$table];
    }

    public function leaveNode(Node $node)
    {
        if (!in_array('stmts',$node->getSubNodeNames(),true) || !is_array($node->stmts)) return null;
        $stmts = array_values($node->stmts);
        for ($i = 0; $i<count($stmts)-1; ++$i) if ($table=self::table($stmts[$i],$stmts[$i+1])) array_splice($stmts,$i,2,$table);
        if (count($stmts)===count($node->stmts) && $stmts===array_values($node->stmts)) return null;
        $node = clone $node;
        $node->stmts = $stmts;
        return $node;
    }
}

function rewrittenForPage(Node $node): Node
{
    return (new PhpParser\NodeTraverser(new LocatorBlocks,new ClosureTables))->traverse([$node])[0];
}
