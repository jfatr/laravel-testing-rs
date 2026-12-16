<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// Bind immutable row arguments without executing the source or modifying
// the AST shared by other rows. Hook locals never leak into the test.
final class BrowserScope extends PhpParser\NodeVisitorAbstract
{
    public function __construct(private array $values, private string $scope, private array $properties) {}

    public function enterNode(PhpParser\Node $node)
    {
        if ($node instanceof E\Assign && $node->var instanceof E\Variable && is_string($node->var->name)) {
            must(!isset($this->values[$node->var->name]),$node,'reassigned dataset argument');
        }
        if ($node instanceof E\PropertyFetch && $node->var instanceof E\Variable &&
            $node->var->name==='this' && $node->name instanceof Identifier && isset($this->properties[(string)$node->name])) {
            return new E\Variable('@property:'.$node->name,$node->getAttributes());
        }
        if ($node instanceof E\Variable && is_string($node->name) && $node->name!=='this') {
            if (isset($this->values[$node->name])) return clone $this->values[$node->name];
            if ($this->scope!=='') $node->name = $this->scope.':'.$node->name;
        }
        return null;
    }
}

final class BrowserCases
{
    use PestCasePlanning;
    private array $constants = [], $helpers = [];

    private function name(Name $name): string { return (string)$name->getAttribute('resolvedName',$name); }
    private function constantValue(E $value): bool { return $this->literalValue($value); }
    private function datasetBuilder(E $value): bool { return $this->literalValue($value); }
    private function exceptionSpec(E\MethodCall $call): never { throw new DomainException('browser exception modifier'); }

    public function register(E\FuncCall $call): void
    {
        $this->registerDataset($call);
        [, $table] = argsOf($call,2);
        // Reject unrecognized calls even for unused registrations.
        $this->datasetRows($table);
    }

    private function bind(array $statements, array $values, string $scope, array $properties, string $phase): array
    {
        $visitor = new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor(),
            new BrowserScope($values,$scope,$properties));
        $bound = $visitor->traverse($statements);
        foreach ($bound as $statement) $statement->setAttribute('phase',$phase);
        return $bound;
    }

    public function compile($case, array $parents, array $hooks, array $cleanup, bool $legacy, ?BrowserPages $pages, int $number): array
    {
        if ($case instanceof E\MethodCall && $case->name instanceof Identifier && (string)$case->name==='repeat') {
            global $repeat;
            [$times] = argsOf($case,1);
            must(($times instanceof S\Int_ && $times->value===1) ||
                ($legacy && fingerprint($times)===$repeat && (getenv('BENCH_COPIES')?:'1')==='1'),$case,'dataset or repetition');
            $case=$case->var;
        }
        must(!$case->hasAttribute('registrationLoop'),$case,'browser registration loop');
        $properties = [];
        foreach ($hooks as $hook) foreach ($hook as $stmt) {
            $target = $stmt instanceof T\Expression && $stmt->expr instanceof E\Assign ? $stmt->expr->var : null;
            if ($target instanceof E\PropertyFetch && $target->var instanceof E\Variable &&
                $target->var->name==='this' && $target->name instanceof Identifier) {
                $properties[(string)$target->name] = true;
            }
        }
        $result = [];
        foreach ($this->variants($case) as $j=>[$node,$dataset,$params,$exception]) {
            must($exception===null,$node,'browser exception modifier');
            [$title,$closure] = argsOf($node,2);
            must($closure instanceof E\Closure && count($closure->params)===count($params) &&
                !$closure->uses && !$closure->byRef && !$closure->attrGroups && pestVoid($closure),
                $node,'nontrivial closure or dataset arity');
            $values = [];
            foreach ($closure->params as $k=>$param) {
                $value = $params[$k];
                must(!$param->byRef && !$param->variadic && !$param->attrGroups &&
                    $this->literalValue($value) && $this->literalParameter($param->type,$value) &&
                    !isset($values[$param->var->name]),$param,'browser dataset parameter');
                $values[$param->var->name] = $value;
            }
            $statements = [];
            foreach ($hooks as $index=>$hook) {
                array_push($statements,...$this->bind($hook,[],'@setup'.$index,$properties,'setup'));
            }
            array_push($statements,...$this->bind($closure->stmts,$values,'',$properties,'body'));
            if ($cleanup) array_push($statements,...$this->bind($cleanup[0],[],'@cleanup',$properties,'cleanup'));
            [$body,$checks] = scenario($node,$legacy,$pages,$statements);
            $name = $this->testTitle($title);
            $label = $this->caseLabel($node,$parents,$dataset);
            $id = 'pest_'.$number.'_'.trim(substr(preg_replace('/[^a-z0-9]+/','_',strtolower($name)),0,64),'_');
            if ($dataset!==null) $id .= '_row_'.($j+1);
            $entry = ['line'=>$node->getStartLine(),'source'=>$name,'pest_name'=>$label,'rust'=>$id,'assertions'=>$checks,'status'=>'generated'];
            $result[] = [$entry,"#[laravel_test]\nasync fn ".$id."(app: TestApp) {\n    ".implode("\n    ",$body)."\n}"];
        }
        return $result;
    }
}
