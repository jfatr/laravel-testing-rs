<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S, Name, Identifier};

trait UnitArchitecture
{
    private array $presetSources = [];

    // Decode the indexed preset's expectation chains without loading Pest.
    private function presetRules(string $preset,array $excluded,E $at): array
    {
        must(isset($this->presetSources[$preset]),$at,'missing indexed architecture preset');
        [$hash,$fn] = $this->presetSources[$preset];
        $this->sourceHashes['preset:'.$preset] = $hash;
        $rules = [];
        foreach ($fn->stmts as $stmt) {
            must($stmt instanceof PhpParser\Node\Stmt\Expression && ($write=$stmt->expr) instanceof E\Assign &&
                $write->var instanceof E\ArrayDimFetch && !$write->var->dim &&
                $write->var->var instanceof E\PropertyFetch && $write->var->var->var instanceof E\Variable &&
                $write->var->var->var->name==='this' && (string)$write->var->var->name==='expectations',
                $stmt,'preset registration');
            $chain = [];
            for ($root=$write->expr;$root instanceof E\MethodCall || $root instanceof E\PropertyFetch;$root=$root->var)
                array_unshift($chain,$root);
            must(called($root,['expect']),$stmt,'preset target');
            $targets = $this->archValues(argsOf($root,1)[0]);
            $not = $classes = false;
            $ignore = $excluded;
            $assertions = [];
            foreach ($chain as $step) {
                must($step->name instanceof Identifier,$step,'preset operation');
                $op = (string)$step->name;
                if ($step instanceof E\PropertyFetch) {
                    must($op==='not' && !$not,$step,'preset modifier');
                    $not = true;
                    continue;
                }
                $values = in_array($op,['toBeUsed','toBeClasses','toBeEnums','toBeTraits','classes'],true)
                    ? argsOf($step,0) : $this->archValues(argsOf($step,1)[0]);
                if ($op==='classes') $classes = true;
                elseif ($op==='ignoring') array_push($ignore,...$values);
                else {
                    must(in_array($op,['toBeUsed','toOnlyBeUsedIn','toBeClasses','toBeEnums','toBeTraits',
                        'toHaveSuffix','toHaveMethod','toHavePublicMethodsBesides','toExtend','toImplement',
                        'toHaveAttribute'],true),$step,'unsupported preset rule '.$op);
                    $assertions[] = [$op,$values,$not];
                    $not = false;
                }
            }
            must(!$not && $assertions && $targets,$stmt,'empty preset');
            foreach ($assertions as [$op,$values,$negative]) {
                $scope = $targets;
                $skip = $ignore;
                if ($op==='toBeUsed' || $op==='toOnlyBeUsedIn') {
                    must($negative===($op==='toBeUsed'),$stmt,'unexpected preset dependency');
                    array_push($skip,...$values);
                    $values = $targets;
                    $scope = ['App'];
                    $negative = true;
                    $op = 'toUse';
                }
                $rules[] = [$scope,$skip,$classes,$op,$values,$negative];
            }
        }
        must($rules!==[],$at,'empty preset source');
        return $rules;
    }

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

    // What Pest looks at in each symbol alone. The second list has the ones whose `not` is only the opposite.
    private const SYMBOL_RULES = ['toUseStrictTypes','toBeFinal','toBeAbstract','toBeReadonly','toExtendNothing','toImplementNothing',
        'toBeInterface','toBeInterfaces','toBeTrait','toBeTraits','toHaveConstructor','toHaveDestructor','toHavePropertiesDocumented','toHaveMethodsDocumented'];
    private const OPPOSITE_RULES = ['toUseStrictTypes','toBeAbstract','toExtendNothing','toImplementNothing','toBeInterface','toBeInterfaces','toBeTrait','toBeTraits'];

    // The name that Pest gives to arch()->preset()->php().
    private function presetTitle(array $chain): string
    {
        $title = 'preset ';
        foreach (array_slice($chain,1) as $step) {
            $args = [];
            foreach (argsOf($step,count($step->args)) as $arg) {
                $values = $this->archValues($arg);
                must(!$arg instanceof E\Array_ && count($values)===1 && !preg_match('/[^\x20-\x7e]/',$values[0]),$arg,'name of an architecture preset');
                $text = "'".$values[0]."'";
                $args[] = strlen($text)>40 ? substr($text,0,30).'…'.substr($text,-7) : $text;
            }
            $title .= ' → '.$step->name.' '.implode(', ',$args);
        }
        return $title;
    }

    private function architectureCase(E $expr,array $parents,string $index,array $hooks,array $locals): array
    {
        $chain = [];
        for ($root=$expr;$root instanceof E\MethodCall || $root instanceof E\PropertyFetch;$root=$root->var)
            array_unshift($chain,$root);
        if ($root->args) {
            [$title] = argsOf($root,1);
            $label = $this->testTitle($title);
        } else {
            must($chain && $chain[0] instanceof E\MethodCall && (string)$chain[0]->name==='preset',$root,'architecture rule without a name');
            $label = $this->presetTitle($chain);
        }
        foreach (array_reverse($parents) as $p) $label = "$p → ".$label;
        // A filter is of the rule that follows it, and what is ignored, of the rule before it.
        $targets = $ignore = $rules = $dynamic = $own = [];
        $classes = $enums = $not = false;
        $parent = $preset = null;
        $rule = static function (string $method,array $values,bool $not) use (&$rules,&$own,&$classes,&$enums,&$parent): void {
            foreach ($values ?: [''] as $value) {
                $rules[] = [$method,$value,$not];
                $own[] = [[],$classes,$parent,$enums,count($own)];
            }
            $first = count($own)-max(1,count($values));
            for ($i=$first; $i<count($own); ++$i) $own[$i][4] = $first;
            $classes = $enums = false;
            $parent = null;
        };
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
            if ($method==='preset' && !$targets && $preset===null) {
                argsOf($step,0);
                $preset = '';
                continue;
            }
            if ($preset==='' && in_array($method,['php','security','laravel'],true)) {
                argsOf($step,0);
                $preset = $method;
                continue;
            }
            must($preset===null || $method==='ignoring',$step,'preset modifier');
            if ($method==='ignoring' && !$not && $preset===null && ($list=argsOf($step,1)[0]) instanceof E\Array_ &&
                ($list->items[0]->unpack ?? false)) {
                foreach ($list->items as $item) {
                    must($item && $item->unpack && $item->value instanceof E\Variable && is_string($key=$item->value->name) &&
                        isset($locals[$key]),$list,'architecture exclusion list');
                    $source=$locals[$key]->expr->expr;
                    $parentList=$source->getAttribute('modelRegistration');
                    must($parentList || $source instanceof E\Array_,$source,'architecture exclusion source');
                    if ($parentList && $parentList!==true) $dynamic[$parentList]=$locals[$parentList];
                    $dynamic[$key]=$locals[$key];
                }
                continue;
            }
            if ($not && $targets && !$rules && !$classes && !$enums && !$parent &&
                in_array($method,['toBeUsed','toBeUsedIn'],true)) {
                if ($method==='toBeUsed') argsOf($step,0);
                $scope=$method==='toBeUsed' ? ['App'] : $this->archValues(argsOf($step,1)[0]);
                $rule('toUse',$targets,true);
                $targets=$scope;
                $not=false;
                continue;
            }
            if ($method==='enums' && !$not && !$rules && !$classes && !$parent) {
                argsOf($step,0);
                $enums=true;
                continue;
            }
            $values = in_array($method,['classes','toBeClasses','toBeEnums',...self::SYMBOL_RULES],true)
                ? argsOf($step,0) : $this->archValues(argsOf($step,1)[0]);
            if (in_array($method,self::SYMBOL_RULES,true)) {
                must($targets && (!$not || in_array($method,self::OPPOSITE_RULES,true)),$step,'unsupported architecture rule');
                $rule($method,[],$not);
                $not = false;
                continue;
            }
            if (in_array($method,['toBeClasses','toBeEnums','toHaveSuffix','toHaveMethod','toImplement','toUseTrait','toExtend','toUse'],true)) {
                must($targets && ($method!=='toUse' || $not) && ($method!=='toHaveSuffix' || count($values)===1),
                    $step,'unsupported architecture rule');
                $rule($method,$values,$not);
                $not = false;
                continue;
            }
            must(!$not,$step,'negated architecture filter');
            if ($method==='expect' && !$targets) $targets = $values;
            elseif ($method==='classes' && !$rules) $classes = true;
            elseif ($method==='ignoring' && $rules) {
                $last = end($own)[4];
                foreach ($own as $i=>$_) if ($own[$i][4]===$last) array_push($own[$i][0],...$values);
            } elseif ($method==='ignoring') array_push($ignore,...$values);
            elseif ($method==='extending' && !$parent && !$rules && count($values)===1) $parent = $values[0];
            else throw new DomainException('unsupported architecture operation '.$method);
        }
        must(!$not && (($targets && $rules) || $preset),$expr,'incomplete architecture rule');
        foreach ($targets as $target) must($target==='App' || preg_match('/^App(?:\\\\[A-Za-z_][A-Za-z_0-9]*)+$/D',$target)===1,
            $expr,'architecture application namespace');
        $this->references = $this->variables = [];
        $this->calls = $this->checks = $this->subjects = 0;
        $this->context = $this->privateTemp = $this->hasTemporaryFile = $this->fakeDisk = false;
        $this->lines = ['let mut app = Application::start()?;', 'app.begin_fixture()?;'];
        if ($dynamic) $this->lines[] = 'let _checks = std::rc::Rc::new(std::cell::Cell::new(0usize));';
        foreach ($hooks as $hook) {
            $this->prepareReferences($hook);
            foreach ($hook as $stmt) $this->statement($stmt);
            $this->variables = [];
        }
        $this->lines[] = 'app.before_body()?;';
        must(!$this->checks && !$this->privateTemp && !$this->fakeDisk,$expr,'complex architecture setup');
        if ($preset || $targets===['App']) {
            $specs = $preset ? $this->presetRules($preset,$ignore,$expr) :
                array_map(static fn($rule,$own)=>[$targets,[...$ignore,...$own[0]],$own[1],$rule[0],[$rule[1]],$rule[2]],$rules,$own);
            must(!$parent && !$enums && !array_filter($own,static fn($own)=>$own[2] || $own[3]) && !$dynamic,$expr,'application scope filter');
            $facts = $this->invoke('presetFacts('.var_export($specs,true).')',[]);
            $this->lines[] = 'check_preset(&'.$facts.')?;';
            $rules = $specs;
        } else {
            $extra=[];
            foreach ($dynamic as $stmt) {
                $this->statement($stmt);
                if ($stmt->expr->expr->getAttribute('modelRegistration')!==true) $extra[]=$this->value($stmt->expr->var);
            }
            $facts = [];
            foreach ($rules as $i=>[$method,$value,$negative]) {
                $key = json_encode(array_slice($own[$i],0,4));
                if (!isset($facts[$key])) {
                    $methods = [];
                    foreach ($rules as $j=>$other) if (json_encode(array_slice($own[$j],0,4))===$key) $methods[] = $other[0];
                    [$skipped,$only,$base,$cases] = $own[$i];
                    $facts[$key] = $this->invoke('architectureFacts('.var_export([$targets,[...$ignore,...$skipped],$only,$base,$methods,$cases],true).',...$args)',$extra);
                }
                $rows = $facts[$key];
                $this->lines[] = 'check_architecture(&'.$rows.', '.quoteRs($method).', '.quoteRs($value).', '.
                    ($negative?'true':'false').')?;';
            }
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
