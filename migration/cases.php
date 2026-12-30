<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// Shared Pest discovery. The target compiler decides which values it can
// materialize and how to emit the body. Neither target executes PHP here.
trait PestCasePlanning
{
    private array $datasets = [];

    private function caseLabel(E\FuncCall $case, array $parents, ?string $dataset): string
    {
        [$title] = argsOf($case,2);
        $label = ((string)$case->name==='it'?'it ':'').$this->testTitle($title);
        foreach (array_reverse($parents) as $parent) $label = "`$parent` → ".$label;
        // PHPUnit writes "name" or #0, and Pest, "dataset "name"".
        if ($dataset!==null && $case->getAttribute('phpunit')) $label .= ' with data set '.preg_replace('~^"(#\d+)"$~D','$1',substr($dataset,strlen('dataset ')));
        elseif ($dataset!==null) $label .= ' with data set "'.$dataset.'"';
        return $label;
    }

    private function literalValue($x, bool $allowClass = false): bool
    {
        if ($allowClass && $x instanceof E\ClassConstFetch) return $x->class instanceof Name && $x->name instanceof Identifier;
        if ($allowClass && $x instanceof E\PropertyFetch && $x->var instanceof E\ClassConstFetch &&
            $x->name instanceof Identifier && in_array((string)$x->name,['value','name'],true)) {
            return $this->literalValue($x->var,true);
        }
        if ($x instanceof S\String_ || $x instanceof S\Int_ || $x instanceof S\Float_) return true;
        if ($x instanceof E\UnaryMinus) return $x->expr instanceof S\Int_ || $x->expr instanceof S\Float_;
        if ($x instanceof E\ConstFetch) return in_array(strtolower((string)$x->name),['true','false','null'],true);
        if (!$x instanceof E\Array_) return false;
        foreach ($x->items as $item) {
            if (!$item || $item->byRef || $item->unpack || ($item->key && !$this->literalValue($item->key,$allowClass))
                || !$this->literalValue($item->value,$allowClass)) return false;
        }
        return true;
    }

    // The values that an array has once PHP builds it: a later entry of the same key takes the place of the first one.
    private static function entries(E\Array_ $array): array
    {
        $entries = [];
        foreach ($array->items as $item) {
            if ($item->unpack) {
                must($item->value instanceof E\Array_,$item,'complex dataset label');
                foreach (self::entries($item->value) as $key=>$value) {
                    if (is_int($key)) $entries[] = $value;
                    else $entries[$key] = $value;
                }
            } elseif ($item->key===null) {
                $entries[] = $item->value;
            } else {
                // A missing key appends. Explicit false, null and numeric
                // strings are keys, even when they collide with earlier ones.
                $key=$item->key;
                $index=match (true) {
                    $key instanceof S\String_, $key instanceof S\Int_ => $key->value,
                    $key instanceof E\UnaryMinus && $key->expr instanceof S\Int_ => -$key->expr->value,
                    $key instanceof E\ConstFetch => match (strtolower((string)$key->name)) {
                        'false'=>0, 'true'=>1, 'null'=>'',
                        default=>throw new DomainException('complex dataset key'),
                    },
                    $key instanceof S\Float_ => self::floatKey($key->value),
                    $key instanceof E\UnaryMinus && $key->expr instanceof S\Float_ => self::floatKey(-$key->expr->value),
                    default=>throw new DomainException('complex dataset key'),
                };
                $entries[$index]=$item->value;
            }
        }
        return $entries;
    }

    // A lossy conversion can raise a deprecation while Pest loads the file.
    private static function floatKey(float $key): int
    {
        if ((float)(int)$key!==$key) throw new DomainException('lossy dataset key');
        return (int)$key;
    }

    private function rowLabel(array $values): string
    {
        $parts = [];
        foreach ($values as $v) {
            if (count($parts)===3) {
                $parts[] = '…';
                break;
            }
            if ($v->hasAttribute('enumLabel')) {
                $parts[] = $v->getAttribute('enumLabel');
            } elseif ($v instanceof S\String_) {
                must(preg_match('//u',$v->value) && !preg_match('/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/',$v->value),$v,'complex dataset label');
                $label = "'".strtr($v->value,["\n"=>'\n',"\r"=>'\r'])."'";
                // Exporter inserts three dots before Pest folds runs of dots, including at the cut.
                if (mb_strlen($label)>40) $label = mb_substr($label,0,30).'...'.mb_substr($label,-7);
                // Pest removes the exported newline and indentation after shortening.
                $parts[] = preg_replace('/\\\\n\s*/','',str_replace('...','…',$label));
            } elseif ($v instanceof S\Int_) $parts[] = (string)$v->value;
            elseif ($v instanceof E\UnaryMinus && $v->expr instanceof S\Int_) $parts[] = (string)(-$v->expr->value);
            elseif ($v instanceof S\Float_ || ($v instanceof E\UnaryMinus && $v->expr instanceof S\Float_)) {
                $n = $v instanceof S\Float_ ? $v->value : -$v->expr->value;
                must(is_finite($n) && ini_get('serialize_precision')==='-1',$v,'complex float label');
                $parts[] = strtoupper(json_encode($n,JSON_PRESERVE_ZERO_FRACTION|JSON_THROW_ON_ERROR));
            }
            elseif ($v instanceof E\ConstFetch) $parts[] = strtolower((string)$v->name);
            elseif ($v instanceof E\Array_) $parts[] = '['.$this->rowLabel(array_values(self::entries($v))).']';
            else throw new DomainException('complex dataset label');
        }
        return implode(', ',$parts);
    }

    // Keep one inventoried declaration per test in a group loop. Expand
    // all tuple rows transactionally when the test itself is compiled.
    private function registrationGroups(array $tree): array
    {
        $tables = $result = [];
        foreach ($tree as $statement) {
            if ($statement instanceof T\Expression && $statement->expr instanceof E\Assign &&
                $statement->expr->var instanceof E\Variable && is_string($statement->expr->var->name)) {
                $tables[$statement->expr->var->name] = $statement->expr->expr;
            }
            if (!$statement instanceof T\Foreach_ || $statement->byRef ||
                !$statement->expr instanceof E\Variable || !is_string($statement->expr->name) ||
                !(($table=$tables[$statement->expr->name] ?? null) instanceof E\Array_) ||
                !$statement->keyVar instanceof E\Variable || !is_string($statement->keyVar->name) ||
                !$statement->valueVar instanceof E\List_ || count($statement->stmts)!==1 ||
                !$statement->stmts[0] instanceof T\Expression || !called($statement->stmts[0]->expr,['describe'])) {
                $result[] = $statement;
                continue;
            }
            [$title,$group] = argsOf($statement->stmts[0]->expr,2);
            must($title instanceof S\InterpolatedString && $group instanceof E\Closure && !$group->params &&
                !$group->byRef && !$group->attrGroups && pestVoid($group) && $table->items &&
                $this->constantValue($table),$statement,'dynamic registration group');
            $key = $statement->keyVar->name;
            $names = [];
            foreach ($statement->valueVar->items as $item) {
                must($item && !$item->byRef && !$item->key && $item->value instanceof E\Variable &&
                    is_string($item->value->name) && !in_array($item->value->name,[$key,'this',...$names],true),
                    $statement,'registration tuple');
                $names[] = $item->value->name;
            }
            $captures = [];
            foreach ($group->uses as $use) {
                must(!$use->byRef,$use,'shared group capture');
                $captures[] = $use->var->name;
            }
            $rows = $labels = [];
            foreach ($table->items as $item) {
                must($item->key instanceof S\String_ && !is_numeric($item->key->value) &&
                    $item->value instanceof E\Array_ && count($item->value->items)===count($names),
                    $statement,'registration row');
                $label = '';
                foreach ($title->parts as $part) {
                    if ($part instanceof PhpParser\Node\InterpolatedStringPart) $label .= $part->value;
                    else {
                        must($part instanceof E\Variable && $part->name===$key,$title,'registration group title');
                        $label .= $item->key->value;
                    }
                }
                must(!isset($labels[$label]),$title,'duplicate group');
                $labels[$label] = true;
                $values = [$key=>$item->key];
                foreach ($item->value->items as $i=>$cell) {
                    must(!$cell->key,$statement,'keyed registration tuple');
                    $values[$names[$i]] = $cell->value;
                }
                $rows[] = [$label,$values];
            }
            foreach ($group->stmts as $child) {
                if ($child instanceof T\Nop) continue;
                must($child instanceof T\Expression && called($child->expr,['it','test']),$child,'registration group child');
                [, $body] = argsOf($child->expr,2);
                must($body instanceof E\Closure,$child,'registration group body');
                foreach ($body->uses as $use) must(in_array($use->var->name,$captures,true),$use,'missing group capture');
                $copy = clone $child;
                $copy->expr = clone $child->expr;
                $copy->expr->setAttribute('groupRows',$rows);
                $result[] = $copy;
            }
        }
        return $result;
    }

    private function registeredRows(E\FuncCall $case, T\Foreach_ $loop): array
    {
        [$title,$body] = argsOf($case,2);
        $key = $loop->keyVar?->name;
        $value = $loop->valueVar->name;
        must($key!==$value && $key!=='this' && $value!=='this' && $title instanceof S\InterpolatedString &&
            $body instanceof E\Closure && !$body->params && $loop->expr->items,$loop,'registration loop shape');
        $rows = $keys = $labels = [];
        foreach ($loop->expr->items as $item) {
            if ($key===null) {
                must($item && !$item->key && !$item->byRef && !$item->unpack && $item->value instanceof S\String_,
                    $loop,'registration string list');
                $keyNode = $item->value;
            } else {
                must($item && !$item->byRef && !$item->unpack && $item->key instanceof S\String_ &&
                    !is_numeric($item->key->value) && !isset($keys[$item->key->value]) &&
                    $this->literalValue($item->value),$loop,'registration loop row');
                $keys[$item->key->value] = true;
                $keyNode = $item->key;
            }
            $label = '';
            foreach ($title->parts as $part) {
                if ($part instanceof PhpParser\Node\InterpolatedStringPart) $label .= $part->value;
                else {
                    must($part instanceof E\Variable && $part->name===($key ?? $value),$part,'registration loop label');
                    $label .= $keyNode->value;
                }
            }
            must(!isset($labels[$label]),$loop,'duplicate registration label');
            $labels[$label] = true;
            $node = clone $case;
            $node->args[0] = new PhpParser\Node\Arg(new S\String_($label));
            $node->setAttribute('rowLocals',$key===null ? [$value=>$item->value] : [$key=>$item->key,$value=>$item->value]);
            $rows[] = [$node,null,[],null];
        }
        return $rows;
    }

    private function variants($case): array
    {
        if ($named=$case->getAttribute('namedRows')) {
            $rows=[];
            foreach ($named as $label=>$locals) {
                $node=clone $case;
                $node->args[0]=new PhpParser\Node\Arg(new S\String_((string)$label));
                $node->setAttribute('rowLocals',$locals);
                $rows[]=[$node,null,[],null];
            }
            return $rows;
        }
        if ($groups = $case->getAttribute('groupRows')) {
            $rows = [];
            foreach ($groups as [$label,$locals]) {
                $node = clone $case;
                $node->setAttribute('rowLocals',$locals);
                $node->setAttribute('groupParents',[$label]);
                $rows[] = [$node,null,[],null];
            }
            return $rows;
        }
        if ($loop = $case->getAttribute('registrationLoop')) return $this->registeredRows($case,$loop);
        $tables = [];
        $exception = $skip = $repeat = null;
        while ($case instanceof E\MethodCall) {
            must($case->name instanceof Identifier,$case,'modifier');
            $modifier = (string)$case->name;
            if ($this->browser && $modifier==='repeat') {
                $this->browser->repetition($case);
            } elseif ($modifier==='group') {
                foreach (argsOf($case,count($case->args)) as $group) lit($group);
            } elseif ($this instanceof UnitCompiler && $modifier==='repeat' && $repeat===null) {
                [$times] = argsOf($case,1);
                must($times instanceof S\Int_ && $times->value>0 && $times->value<=1000,$case,'literal repeat');
                $repeat = $times->value;
            } elseif ($this instanceof UnitCompiler && $modifier==='skip') {
                $args = argsOf($case,count($case->args)===1 ? 1 : 2);
                $condition = $args[0];
                $reason = $args[1] ?? new S\String_('Skipped by source');
                if ($condition instanceof E\ArrowFunction) {
                    must(!$condition->params && !$condition->byRef && !$condition->attrGroups &&
                        (!$condition->returnType || ($condition->returnType instanceof Identifier &&
                            (string)$condition->returnType==='bool')),$condition,'skip predicate');
                    $condition = $condition->expr;
                } else must(!$this->literalValue($condition) && isset($args[1]),$case,'conditional skip required');
                $skip[] = [$condition,$reason];
            } elseif ($modifier==='with') {
                must(count($case->args)>0,$case,'empty dataset list');
                array_unshift($tables,...argsOf($case,count($case->args)));
            } elseif ($modifier==='throwsNoExceptions' && $exception===null) {
                argsOf($case,0);
                $exception = [];
            } elseif ($modifier==='skipOnWindows') {
                argsOf($case,0); // The runner starts PHP with a Unix shell.
            } elseif ($modifier==='fails' && $exception===null && $this instanceof UnitCompiler && $this->failsInPhp($case)) {
                $exception = $this->exceptionSpec(new E\MethodCall($case->var,'throws',[new PhpParser\Node\Arg(
                    new E\ClassConstFetch(new Name\FullyQualified('PHPUnit\\Framework\\AssertionFailedError'),'class')),...$case->args],$case->getAttributes()));
            } elseif ($modifier==='throws' && $exception===null) {
                $exception = $this->exceptionSpec($case);
            } elseif (in_array($modifier,['skip','todo'],true)) {
                throw new DomainException($modifier);
            } else must(false,$case,'modifier');
            $case = $case->var;
        }
        must(called($case,['it','test']),$case,'modifier');
        if ($skip) {
            $case = clone $case;
            $case->setAttribute('skipPredicate',$skip);
        }
        if ($repeat!==null) {
            must(!$tables,$case,'repeat with dataset');
            return array_map(static fn($n)=>[$case,"($n)",[],$exception],range(1,$repeat));
        }
        if (!$tables) return [[$case,null,[],$exception]];
        // A table that PHP computes: Pest gave the names of its rows, and each case asks for its own.
        // One that the test writes whole says its rows itself.
        if ($this instanceof UnitCompiler && !array_all($tables,fn($table)=>$table instanceof E\Array_ && $this->literalValue($table)) &&
            ($known=$this->pestRows($case,$exception))) return $known;
        $rows = [[$case,null,[],$exception]];
        foreach ($tables as $table) {
            $signature=[];
            if ($this instanceof UnitCompiler && count($tables)===1 &&
                ($fn=$case->args[1]->value ?? null) instanceof E\Closure)
                $signature=array_map(static fn($p)=>$p->var->name,$fn->params);
            $options = $this->datasetRows($table,$signature);
            $next = [];
            foreach ($rows as [, $prefix,$params]) {
                foreach ($options as [$label,$values]) {
                    $name = $prefix===null ? $label : $prefix.' / '.$label;
                    $next[] = [$case,$name,[...$params,...$values],$exception];
                }
            }
            $rows = $next;
        }
        $counts = array_count_values(array_column($rows,1));
        $seen = [];
        foreach ($rows as $i=>[, $label]) {
            if ($counts[$label]>1) {
                $seen[$label] = ($seen[$label] ?? 0)+1;
                $rows[$i][1] .= ' #'.$seen[$label];
            }
        }
        return $rows;
    }

    private function testTitle(E $expr): string
    {
        if ($expr instanceof E\BinaryOp\Concat) {
            return $this->testTitle($expr->left).$this->testTitle($expr->right);
        }
        if ($expr instanceof E\ConstFetch && $expr->name->isUnqualified() &&
            isset($this->constants[(string)$expr->name])) {
            return $this->testTitle($this->constants[(string)$expr->name]);
        }
        if ($expr instanceof S\Int_) return (string)$expr->value;
        return lit($expr);
    }

    // Only inline a same-file provider with a single literal table. Shared
    // helpers have their own imports and must not inherit this file's scope.
    private function datasetProvider(E $expr): ?E\Array_
    {
        if (!$expr instanceof E\FuncCall || !$expr->name instanceof Name ||
            !$expr->name->isUnqualified() || $expr->args) return null;
        $entry = $this->helpers[(string)$expr->name] ?? null;
        if (!$entry || $entry[1]!==null) return null;
        $fn = $entry[0];
        if ($fn->params || $fn->byRef || $fn->attrGroups ||
            !$fn->returnType instanceof Identifier || (string)$fn->returnType!=='array' ||
            count($fn->stmts)!==1 || !$fn->stmts[0] instanceof T\Return_ ||
            !$fn->stmts[0]->expr instanceof E\Array_) return null;
        return $fn->stmts[0]->expr;
    }

    private function datasetTable(E $expr): E
    {
        if ($provider = $this->datasetProvider($expr)) return $provider;
        if ($expr instanceof E\ConstFetch && $expr->name->isUnqualified()) {
            return $this->constants[(string)$expr->name] ?? $expr;
        }
        if ($expr instanceof E\FuncCall && $expr->name instanceof Name && $expr->name->isUnqualified() && !$expr->args &&
            isset($this->helpers[(string)$expr->name])) {
            [$fn,$imports] = $this->helpers[(string)$expr->name];
            // Only a local helper in the same import scope with a literal return.
            if ($imports===null && !$fn->params && !$fn->byRef && !$fn->attrGroups &&
                count($fn->stmts)===1 && $fn->stmts[0] instanceof T\Return_ &&
                $fn->stmts[0]->expr instanceof E\Array_ &&
                (!$fn->returnType || ($fn->returnType instanceof Identifier && (string)$fn->returnType==='array')))
                return $fn->stmts[0]->expr;
        }
        if (!called($expr,['array_keys','array_values']) || count($expr->args)!==1) return $expr;
        [$input] = argsOf($expr,1);
        $table = $this->datasetTable($input);
        if (!$table instanceof E\Array_ || !$this->constantValue($table)) return $expr;
        $seen = $rows = [];
        foreach ($table->items as $item) {
            if (!$item->key instanceof S\String_ || is_numeric($item->key->value) ||
                isset($seen[$item->key->value])) return $expr;
            $seen[$item->key->value] = true;
            $rows[] = new PhpParser\Node\ArrayItem((string)$expr->name==='array_keys' ? $item->key : $item->value);
        }
        return new E\Array_($rows);
    }

    private function datasetRows($table,array $signature=[]): array
    {
        if ($table instanceof S\String_) {
            $shared = $this->datasets[$table->value] ?? (method_exists($this,'folderDataset') ? $this->folderDataset($table->value) : null);
            must($shared!==null,$table,'external dataset');
            $table = $shared;
        }
        if (method_exists($this,'inlineProvider')) $table = $this->inlineProvider($table);
        if (($table instanceof E\Closure || $table instanceof E\ArrowFunction) &&
            !$table->params && !$table->byRef && !$table->attrGroups &&
            (!$table->returnType || ($table->returnType instanceof Identifier && (string)$table->returnType==='array'))) {
            if ($table instanceof E\ArrowFunction) $table = $table->expr;
            elseif (!$table->uses && count($table->stmts)===1 && $table->stmts[0] instanceof T\Return_ &&
                $table->stmts[0]->expr) $table = $table->stmts[0]->expr;
        }
        $table = $this->datasetTable($table);
        if (method_exists($this,'expandDataset')) $table = $this->expandDataset($this->enumRows($table));
        must($table instanceof E\Array_ && $table->items,$table,'dynamic dataset');
        $rows = $keys = [];
        foreach ($table->items as $item) {
            must($item && !$item->unpack && !$item->byRef,$table,'dataset spread or reference');
            $values = [];
            // ROUTES['show'] of a constant of the file.
            if ($item->value instanceof E\ArrayDimFetch && $item->value->var instanceof E\ConstFetch && $item->value->dim instanceof S\String_ &&
                ($constant=$this->constants[(string)$item->value->var->name] ?? null) instanceof E\Array_ && $this->constantValue($constant)) {
                foreach ($constant->items as $row) if ($row->key instanceof S\String_ && $row->key->value===$item->value->dim->value) {
                    $item = clone $item;
                    $item->value = $row->value;
                    break;
                }
            }
            if ($item->value instanceof E\Array_) {
                foreach ($item->value->items as $arg) {
                    must($arg && (!$arg->key || ($arg->key instanceof S\String_ &&
                        ($signature[count($values)] ?? null)===$arg->key->value)) &&
                        !$arg->unpack && !$arg->byRef,$item,'dataset argument modifier');
                    $values[] = $arg->value;
                }
            } else $values[] = $item->value;
            foreach ($values as $index=>$value) {
                if ($this instanceof UnitCompiler && $value instanceof E\ClassConstFetch &&
                    ($scalar=$this->datasetScalar($value))!==$value) {
                    $values[$index]=$scalar;
                    continue;
                }
                if (!$item->key && $this instanceof UnitCompiler && $value instanceof E\Cast\String_ &&
                    $value->expr instanceof E\PropertyFetch && $value->expr->var instanceof E\ClassConstFetch &&
                    $value->expr->var->class instanceof Name && $value->expr->name instanceof Identifier &&
                    (string)$value->expr->name==='value' && $value->expr->var->name instanceof Identifier) {
                    $rowsForEnum=$this->enumRows(new E\StaticCall($value->expr->var->class,'cases'));
                    if ($rowsForEnum instanceof E\Array_) foreach ($rowsForEnum->items as $case) {
                        if ((string)$case->value->name===(string)$value->expr->var->name &&
                            ($scalar=$case->value->getAttribute('backingScalar')))
                            $values[$index]=new S\String_((string)$scalar->value);
                    }
                }
                if (!$item->key && $this instanceof UnitCompiler && $value instanceof E\ConstFetch &&
                    $value->name->isUnqualified() && isset($this->constants[(string)$value->name])) {
                    $constant = $this->constants[(string)$value->name];
                    if ($this->literalValue($constant)) $values[$index] = $constant;
                }
                if (!$item->key && $this instanceof UnitCompiler && $this->repeatedString($value)) {
                    [$text,$times] = argsOf($value,2);
                    if ($times->value <= 65536 && strlen($text->value)*$times->value <= 65536) {
                        $values[$index] = new S\String_(str_repeat($text->value,$times->value),$value->getAttributes());
                    }
                }
                if (isset($this->enumSources) && !$item->key && $value instanceof E\ClassConstFetch && $value->class instanceof Name &&
                    $value->name instanceof Identifier && (string)$value->name!=='class' &&
                    isset($this->enumSources[ltrim($this->name($value->class,true),'\\')])) {
                    $cases = $this->enumRows(new E\StaticCall($value->class,'cases'));
                    foreach ($cases->items as $case) {
                        if ((string)$case->value->name===(string)$value->name) $values[$index] = $case->value;
                    }
                }
                if (isset($this->enumSources) && !$item->key && $value instanceof E\PropertyFetch && $value->var instanceof E\ClassConstFetch &&
                    $value->var->class instanceof Name && $value->var->name instanceof Identifier &&
                    $value->name instanceof Identifier && in_array((string)$value->name,['value','name'],true)) {
                    $class = ltrim($this->name($value->var->class,true),'\\');
                    if (isset($this->enumSources[$class])) {
                        [$hash,$enum] = $this->enumSources[$class];
                        foreach ($enum->stmts as $case) {
                            if (!$case instanceof T\EnumCase || (string)$case->name!==(string)$value->var->name) continue;
                            $scalar = (string)$value->name==='name' ? new S\String_((string)$case->name) : $case->expr;
                            if ($scalar instanceof S\String_ || $scalar instanceof S\Int_) {
                                $this->sourceHashes[$class] = $hash;
                                $values[$index] = $scalar;
                            }
                        }
                    }
                }
                if (!$item->key && $value instanceof E\ClassConstFetch && $value->class instanceof Name &&
                    $value->name instanceof Identifier && (string)$value->name!=='class' &&
                    isset($this->enumSources[ltrim($this->name($value->class,true),'\\')])) {
                    $cases = $this->enumRows(new E\StaticCall($value->class,'cases'));
                    foreach ($cases->items as $case) {
                        if ((string)$case->value->name===(string)$value->name) $values[$index] = $case->value;
                    }
                }
                if (!$item->key && $value instanceof E\PropertyFetch && $value->var instanceof E\ClassConstFetch &&
                    $value->var->class instanceof Name && $value->var->name instanceof Identifier &&
                    $value->name instanceof Identifier && in_array((string)$value->name,['value','name'],true)) {
                    $class = ltrim($this->name($value->var->class,true),'\\');
                    if (isset($this->enumSources[$class])) {
                        [$hash,$enum] = $this->enumSources[$class];
                        foreach ($enum->stmts as $case) {
                            if (!$case instanceof T\EnumCase || (string)$case->name!==(string)$value->var->name) continue;
                            $scalar = (string)$value->name==='name' ? new S\String_((string)$case->name) : $case->expr;
                            if ($scalar instanceof S\String_ || $scalar instanceof S\Int_) {
                                $this->sourceHashes[$class] = $hash;
                                $values[$index] = $scalar;
                            }
                        }
                    }
                }
                if (!$item->key && $value instanceof E\ClassConstFetch && $value->class instanceof Name &&
                    $value->name instanceof Identifier && (string)$value->name==='class') {
                    $values[$index] = new S\String_(ltrim($this->name($value->class),'\\'),$value->getAttributes());
                }
            }
            foreach ($values as $value) {
                if ($item->key && ($value instanceof E\ArrowFunction || ($value instanceof E\Closure && !$value->uses)) &&
                    !$value->byRef && !$value->attrGroups) continue;
                if ($value->hasAttribute('enumLabel') || ($item->key && $this->datasetBuilder($value))) continue;
                must($this->literalValue($value),$item,'literal dataset required');
            }
            if ($item->key) {
                must($item->key instanceof S\String_ && !is_numeric($item->key->value),$item,'dataset key');
                $key = lit($item->key);
                must(!isset($keys[$key]),$item,'duplicate row');
                $keys[$key] = true;
                $label = 'dataset "'.$key.'"';
            } else $label = '('.$this->rowLabel($values).')';
            $rows[] = [$label,$values];
        }
        return $rows;
    }

    // Accept a literal only when its PHP type already matches a member.
    // In particular, a nullable class permits a literal null without
    // constructing an application object or coercing any scalar.
    private function literalParameter($type, E $value): bool
    {
        if (!$type) return true;
        $null = $value instanceof E\ConstFetch && strtolower((string)$value->name)==='null';
        if ($type instanceof PhpParser\Node\NullableType) return $null || $this->literalParameter($type->type,$value);
        if ($type instanceof PhpParser\Node\UnionType) {
            foreach ($type->types as $member) if ($this->literalParameter($member,$value)) return true;
            return false;
        }
        if (!$type instanceof Identifier) return false;
        $number = $value instanceof E\UnaryMinus ? $value->expr : $value;
        return match (strtolower((string)$type)) {
            'mixed'=>true,
            'null'=>$null,
            'string'=>$value instanceof S\String_,
            'array'=>$value instanceof E\Array_,
            'bool'=>$value instanceof E\ConstFetch && !$null,
            'int'=>$number instanceof S\Int_,
            'float'=>$number instanceof S\Float_,
            default=>false,
        };
    }

    private function registerDataset(E\FuncCall $x): void
    {
        [$name,$table] = argsOf($x,2);
        $key = lit($name);
        must(!isset($this->datasets[$key]) && ($table instanceof E\Array_ || $table instanceof E\FuncCall ||
            $table instanceof E\Closure || $table instanceof E\ArrowFunction),$x,'unsupported dataset registration');
        $this->datasets[$key] = $table;
    }
}
