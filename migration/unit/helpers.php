<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Name, Identifier, NullableType, Scalar as S};

// Index declarations only. Never include a test suite or execute its registration code.
trait UnitHelpers
{
    private array $fixtures = [];
    private array $fixtureConstants = [];
    private array $helpers = [];
    private array $expanding = [];
    private array $fixtureHashes = [];

    public function __construct(array $paths = [])
    {
        global $parser;
        foreach ($paths as $path) {
            if (!is_file($path)) throw new InvalidArgumentException('Missing helper source');
            $source = file_get_contents($path);
            $this->fixtureHashes[] = hash('sha256',$source);
            $tree = $parser->parse($source) ?? [];
            $imports = [];
            $strict = false;
            foreach ($tree as $stmt) {
                if ($stmt instanceof T\Namespace_) throw new DomainException('Expected global helper file');
                if ($stmt instanceof T\Declare_ && (string)$stmt->declares[0]->key==='strict_types') {
                    $strict = $stmt->declares[0]->value->value===1;
                }
                if ($stmt instanceof T\Use_ || $stmt instanceof T\GroupUse) {
                    foreach ($stmt->uses as $use) {
                        if (($use->type ?: $stmt->type)!==T\Use_::TYPE_NORMAL) continue;
                        $imports[strtolower((string)$use->getAlias())] = ($stmt instanceof T\GroupUse ? $stmt->prefix.'\\':'').$use->name;
                    }
                }
            }
            foreach ($tree as $stmt) {
                if ($stmt instanceof T\Const_) {
                    foreach ($stmt->consts as $constant) {
                        $name = (string)$constant->name;
                        if (isset($this->fixtureConstants[$name])) throw new DomainException("Duplicate shared constant $name");
                        // Only values independent of imports and caller context.
                        if ($this->literalValue($constant->value)) $this->fixtureConstants[$name] = $constant->value;
                    }
                }
                if ($stmt instanceof T\If_ && !$stmt->else && !$stmt->elseifs && count($stmt->stmts)===1 &&
                    $stmt->stmts[0] instanceof T\Function_ && $stmt->cond instanceof E\BooleanNot &&
                    called($stmt->cond->expr,['function_exists']) && count($stmt->cond->expr->args)===1 &&
                    ($stmt->cond->expr->args[0]->value ?? null) instanceof S\String_ &&
                    $stmt->cond->expr->args[0]->value->value===(string)$stmt->stmts[0]->name) {
                    $stmt = $stmt->stmts[0];
                }
                if (!$stmt instanceof T\Function_) continue;
                $name = (string)$stmt->name;
                if (isset($this->fixtures[$name])) throw new DomainException("Duplicate helper $name");
                $this->fixtures[$name] = [$stmt,$imports,$strict];
            }
        }
    }

    private function typeSignature($type): string
    {
        if ($type instanceof NullableType) return '?'.$this->typeSignature($type->type);
        if ($type instanceof PhpParser\Node\UnionType || $type instanceof PhpParser\Node\IntersectionType) {
            $union = $type instanceof PhpParser\Node\UnionType;
            $members = [];
            foreach ($type->types as $member) {
                $part = $this->typeSignature($member);
                $members[] = $member instanceof PhpParser\Node\IntersectionType ? '('.$part.')' : $part;
            }
            return implode($union?'|':'&',$members);
        }
        must($type instanceof Name || $type instanceof Identifier,$type,'unsupported helper type');
        $name = $type instanceof Name ? $this->name($type,true) : (string)$type;
        must(!in_array($name,['void','never'],true),$type,'unsupported helper type');
        return $name;
    }

    private function checkedType($type, string $value): string
    {
        if (!$type) return $value;
        $signature = $this->typeSignature($type);
        return $this->invoke('(static fn('.$signature.' $v) => $v)($args[0])',[$value]);
    }

    private function helper(E\FuncCall $call, string $name): string
    {
        [$fn,$imports,$strict] = $this->helpers[$name];
        must(!$fn->byRef && !$fn->attrGroups && !isset($this->expanding[$name]) && count($this->expanding)<8,
            $call,'recursive or attributed helper');
        $variadic = $fn->params && $fn->params[array_key_last($fn->params)]->variadic;
        $fixed = count($fn->params)-(int)$variadic;
        must($variadic || count($call->args)<=$fixed,$call,'helper argument count');
        $actuals = [];
        $positions = [];
        foreach ($fn->params as $i=>$param) if (!$param->variadic) $positions[$param->var->name] = $i;
        $named = false;
        $spread = false;
        foreach ($call->args as $i=>$arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->byRef,$arg,'helper argument modifier');
            if ($arg->unpack) {
                must($variadic && !$named && $i===$fixed && $i===count($call->args)-1,$arg,'helper spread position');
                $spread = true;
            }
            if ($arg->name) {
                $named = true;
                $i = $positions[(string)$arg->name] ?? ($variadic ? (string)$arg->name : null);
            } else must(!$named,$arg,'positional argument after named argument');
            must($i !== null && !isset($actuals[$i]),$arg,'unknown or duplicate helper argument');
            // Evaluate in call order before binding to the declaration's parameter order.
            $value = $this->value($arg->value);
            $id = '_actual_'.count($this->lines);
            $this->lines[] = "let $id = $value;";
            $actuals[$i] = $id;
        }
        $saved = [$this->variables,$this->imports,$this->namespaced,$this->constants,$this->strict,$this->references];
        $this->expanding[$name] = true;
        try {
            $this->references = $this->variables = [];
            if ($imports !== null) {
                $this->imports = $imports;
                $this->namespaced = false;
                $this->constants = [];
            }
            foreach ($fn->params as $i=>$param) {
                must(!$param->byRef && !$param->attrGroups,$param,'helper reference or attribute');
                if ($param->variadic && $spread) {
                    // Let PHP enforce the variadic type and reject duplicate named inputs.
                    $prefix = [];
                    foreach (array_keys($positions) as $key) $prefix[] = '$'.$key;
                    $type = $param->type ? $this->typeSignature($param->type).' ' : '';
                    $rest = '$'.$param->var->name;
                    $prefix[] = $type.'...'.$rest;
                    $inputs = str_repeat('null,',$fixed).'...$args[0]';
                    $val = $this->invoke('(static fn('.implode(',',$prefix).') => '.$rest.')('.$inputs.')',[$actuals[$fixed]]);
                } elseif ($param->variadic) {
                    $items = [];
                    foreach ($actuals as $key=>$value) {
                        if (is_int($key) && $key<$fixed) continue;
                        $index = is_int($key) ? 'Int('.($key-$fixed).')' : 'text('.quoteRs($key).')';
                        $items[] = '('.$index.', '.$this->checkedType($param->type,$value).')';
                    }
                    $val = 'Array(vec!['.implode(', ',$items).'])';
                } else {
                    must(isset($actuals[$i]) || $param->default,$param,'missing helper argument');
                    $val = $actuals[$i] ?? $this->value($param->default);
                    $val = $this->checkedType($param->type,$val);
                }
                $id = '_param_'.count($this->lines);
                $this->lines[] = "let $id = $val;";
                $this->variables[$param->var->name] = $id;
            }
            $this->strict = $strict;
            $stmts = $this->functionBody($fn->stmts);
            $this->prepareReferences($stmts);
            $last = array_pop($stmts);
            if (!$last instanceof T\Return_) {
                if ($last) $stmts[] = $last;
                $last = null;
            }
            // Inlined helpers must not return from the enclosing test or its caller.
            if ((new PhpParser\NodeFinder)->findFirstInstanceOf($stmts,T\Return_::class)) {
                $local = '_helper_'.count($this->lines);
                $this->lines[] = "let $local = (|| -> Result<Value> {";
                foreach ($stmts as $stmt) $this->statement($stmt,$fn);
                $result = $this->functionResult($fn,$last?->expr);
                $this->lines[] = "Ok($result) })()?;";
                return $local;
            }
            foreach ($stmts as $stmt) $this->statement($stmt);
            if ((string)($fn->returnType instanceof Identifier ? $fn->returnType : '') === 'void') return 'Null';
            return $this->checkedType($fn->returnType,$last?->expr ? $this->value($last->expr) : 'Null');
        } finally {
            unset($this->expanding[$name]);
            [$this->variables,$this->imports,$this->namespaced,$this->constants,$this->strict,$this->references] = $saved;
        }
    }
}
