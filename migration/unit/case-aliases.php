<?php
declare(strict_types=1);

use PhpParser\Node;
use PhpParser\Node\{Expr as E, Stmt as T};

// A method that PHP can run and Rust can't write. Only a refusal when Rust needs the body.
final class KeptInPhp extends DomainException {}

// `$test = $this;` at the start of a function, whose variable never changes, is only another name of the test case.
final class CaseAliases extends PhpParser\NodeVisitorAbstract
{
    public function leaveNode(Node $node)
    {
        if (!($node instanceof T\ClassMethod ? !$node->isStatic() : $node instanceof E\Closure && !$node->static) || !$node->stmts) return null;
        foreach ($node->stmts as $i=>$stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign || !self::is($stmt->expr->expr,'this') ||
                !$stmt->expr->var instanceof E\Variable || !is_string($name=$stmt->expr->var->name)) continue;
            $others = $node->stmts;
            unset($others[$i]);
            if (!self::onlyReads([...$node->params,...($node->uses ?? []),...$others],$name,$stmt->getEndFilePos())) continue;
            $node->stmts = (new PhpParser\NodeTraverser(new class($name) extends PhpParser\NodeVisitorAbstract {
                public function __construct(private string $name) {}
                public function enterNode(Node $node)
                {
                    // Before its variables have another name.
                    if ($node instanceof E\Closure) $node->uses = array_values(array_filter($node->uses,fn($use)=>$use->var->name!==$this->name));
                    return $node instanceof T\ClassLike ? PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN : null;
                }
                public function leaveNode(Node $node)
                {
                    return $node instanceof E\Variable && $node->name===$this->name ? new E\Variable('this',$node->getAttributes()) : null;
                }
            }))->traverse(array_values($others));
        }
        return null;
    }

    private static function is($node, string $name): bool
    {
        return $node instanceof E\Variable && $node->name===$name;
    }

    // Whether nothing after `$from` does more with the variable than ask it for something or hand it on.
    private static function onlyReads(array $nodes, string $name, int $from): bool
    {
        $visitor = new class($name,$from) extends PhpParser\NodeVisitorAbstract {
            public bool $holds = true;
            public function __construct(private string $name, private int $from) {}
            private function has($node): bool
            {
                if ($node instanceof E\Variable) return $node->name===$this->name;
                if ($node instanceof E\List_ || $node instanceof E\Array_) return array_any($node->items,fn($item)=>$item && $this->has($item->value));
                return false;
            }
            public function enterNode(Node $node)
            {
                if ($node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                $uses = $node instanceof E\Closure && array_any($node->uses,fn($use)=>$use->var->name===$this->name);
                $writes = match (true) {
                    $node instanceof E\Variable => !is_string($node->name) || $node->name===$this->name && $node->getStartFilePos()<$this->from,
                    $node instanceof E\Assign, $node instanceof E\AssignOp, $node instanceof E\PreInc, $node instanceof E\PreDec, $node instanceof E\PostInc, $node instanceof E\PostDec => $this->has($node->var),
                    $node instanceof E\AssignRef => $this->has($node->var) || $this->has($node->expr),
                    $node instanceof T\Foreach_ => $this->has($node->keyVar) || $this->has($node->valueVar) || $this->has($node->expr),
                    $node instanceof Node\Param, $node instanceof T\Catch_, $node instanceof Node\StaticVar => $this->has($node->var),
                    $node instanceof Node\ArrayItem => $node->byRef && $this->has($node->value),
                    $node instanceof Node\ClosureUse => $node->byRef && $this->has($node->var),
                    $node instanceof T\Global_, $node instanceof T\Unset_ => array_any($node->vars,$this->has(...)),
                    // One that doesn't take the variable has another with its name.
                    $node instanceof E\Closure => $uses ? $node->static : (new PhpParser\NodeFinder)->findFirst($node->stmts,fn($n)=>$this->has($n))!==null,
                    $node instanceof E\ArrowFunction => $node->static && (new PhpParser\NodeFinder)->findFirst([$node->expr],fn($n)=>$this->has($n))!==null,
                    $node instanceof E\Eval_, $node instanceof E\Include_ => true,
                    $node instanceof E\FuncCall => called($node,['compact','extract','get_defined_vars','parse_str']),
                    default => false,
                };
                if ($writes) $this->holds = false;
                return null;
            }
        };
        (new PhpParser\NodeTraverser($visitor))->traverse($nodes);
        return $visitor->holds;
    }
}
