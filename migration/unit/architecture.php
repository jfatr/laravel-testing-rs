<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S, Name, Identifier};

trait UnitArchitecture
{
    private function archValues(E $expr): array
    {
        if ($expr instanceof E\Array_) {
            $out = [];
            foreach ($expr->items as $item) {
                must($item && !$item->key && !$item->byRef && !$item->unpack && !$item->value instanceof E\Array_,
                    $expr,'architecture list');
                array_push($out,...$this->archValues($item->value));
            }
            return $out;
        }
        if ($expr instanceof E\ClassConstFetch && $expr->class instanceof Name &&
            $expr->name instanceof Identifier && (string)$expr->name==='class')
            return [ltrim($this->name($expr->class,true),'\\')];
        return [lit($expr)];
    }

    private function architectureCase(E $expr,array $parents,string $index,array $hooks): array
    {
        $chain = [];
        for ($root=$expr;$root instanceof E\MethodCall || $root instanceof E\PropertyFetch;$root=$root->var)
            array_unshift($chain,$root);
        [$title] = argsOf($root,1);
        $label = $this->testTitle($title);
        foreach (array_reverse($parents) as $p) $label = "$p → ".$label;
        $targets = $ignore = $rules = [];
        $classes = $not = false;
        $parent = null;
        foreach ($chain as $step) {
            must($step->name instanceof Identifier,$step,'dynamic architecture operation');
            $method = (string)$step->name;
            if ($step instanceof E\PropertyFetch) {
                must($method==='not' && !$not,$step,'architecture modifier');
                $not = true;
                continue;
            }
            if ($method==='group') {
                foreach (argsOf($step,count($step->args)) as $group) lit($group);
                continue;
            }
            $values = in_array($method,['classes','toBeClasses','toBeEnums'],true)
                ? argsOf($step,0) : $this->archValues(argsOf($step,1)[0]);
            if (in_array($method,['toBeClasses','toBeEnums','toHaveSuffix','toHaveMethod','toImplement','toUse'],true)) {
                must($targets && ($method!=='toUse' || $not) && ($method!=='toHaveSuffix' || count($values)===1),
                    $step,'unsupported architecture rule');
                foreach ($values ?: [''] as $value) $rules[] = [$method,$value,$not];
                $not = false;
                continue;
            }
            must(!$not,$step,'negated architecture filter');
            if ($method==='expect' && !$targets) $targets = $values;
            elseif ($method==='classes' && !$rules) $classes = true;
            elseif ($method==='ignoring') array_push($ignore,...$values);
            elseif ($method==='extending' && !$parent && !$rules && count($values)===1) $parent = $values[0];
            else throw new DomainException('unsupported architecture operation '.$method);
        }
        must(!$not && $targets && $rules,$expr,'incomplete architecture rule');
        foreach ($targets as $target) must(preg_match('/^App(?:\\\\[A-Za-z_][A-Za-z_0-9]*)+$/D',$target)===1,
            $expr,'architecture application namespace');
        $this->references = $this->variables = [];
        $this->calls = $this->checks = $this->subjects = 0;
        $this->context = $this->privateTemp = $this->hasTemporaryFile = $this->fakeDisk = false;
        $this->lines = ['let mut app = Application::start()?;'];
        foreach ($hooks as $hook) {
            $this->prepareReferences($hook);
            foreach ($hook as $stmt) $this->statement($stmt);
            $this->variables = [];
        }
        must(!$this->checks && !$this->privateTemp && !$this->fakeDisk,$expr,'complex architecture setup');
        $flags = [$targets,$ignore,$classes,$parent,array_column($rules,0)];
        $rows = $this->invoke('architectureFacts('.var_export($flags,true).')',[]);
        foreach ($rules as [$method,$value,$negative]) {
            $this->lines[] = 'check_architecture(&'.$rows.', '.quoteRs($method).', '.quoteRs($value).', '.
                ($negative?'true':'false').')?;';
        }
        $id = 'case_'.$index;
        $checks = count($rules);
        $this->lines[] = 'if std::env::var_os("UNIT_REPORT_CHECKS").is_some() { eprintln!("'.$id.': '.$checks.' checks"); }';
        $this->lines[] = 'app.finish()';
        $attr = str_starts_with($index,'f') ? '#[cfg_attr(test, test)]' : '#[test]';
        $code = "$attr\nfn $id() -> Result<()> {\n    ".implode("\n    ",$this->lines)."\n}";
        return [['name'=>$label,'rust'=>$id,'checks'=>$checks,'calls'=>$this->calls,'context'=>$this->context,'line'=>$root->getStartLine()],$code];
    }
}
