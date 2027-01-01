<?php
declare(strict_types=1);

use PhpParser\Node;

// Makes a generated case readable without changing what it runs: PHP variable
// names instead of numbered temporaries, the PHP line above each statement,
// no blank lines and no copies that only rename a value.
trait UnitReadable
{
    private array $rustNames = [];
    private array $resultHints = [];
    private array $sourceText = [];
    private ?string $sourcePath = null;

    private const RUST_KEYWORDS = ['as','async','await','break','const','continue','crate','dyn','else','enum','extern',
        'false','fn','for','gen','if','impl','in','let','loop','match','mod','move','mut','pub','ref','return','self',
        'static','struct','super','trait','true','try','type','unsafe','use','where','while','yield','abstract','become',
        'box','do','final','macro','override','priv','typeof','unsized','virtual','union','app','outcome'];

    private function rememberName(string $value, string $name): void
    {
        if ($name!=='this' && preg_match('/^_[a-z]+(?:_[0-9]+)+$/D',$value)) $this->rustNames[$value] ??= $name;
    }

    private function rememberNames(): void
    {
        foreach ($this->variables as $name=>$value) {
            if (is_string($name) && is_string($value)) $this->rememberName($value,$name);
        }
    }

    private function rememberResult(string $temp, string $symbol): void
    {
        // The last method or function the PHP expression calls names its value.
        if (preg_match_all('/(?:->|::|\\\\|^|\()([A-Za-z_]\w*)\(/',$symbol,$calls) && $calls[1]) {
            $name = end($calls[1]);
            $name = preg_replace('/^(?:get|assert)(?=[A-Z])/','',$name);
            if (!in_array(strtolower($name),['new','static','fn','function','array','isset','empty','asclosure','context'],true))
                $this->resultHints[$temp] = $name;
        }
    }

    private function sourceMarker(Node $stmt): ?string
    {
        if ($this->browser || !$this->sourceText) return null;
        $start = $stmt->getStartLine();
        $end = min($stmt->getEndLine(),$start+6);
        if ($start<1 || !isset($this->sourceText[$start-1])) return null;
        $text = implode(' ',array_map('trim',array_slice($this->sourceText,$start-1,$end-$start+1)));
        $text = preg_replace('/\s+/',' ',trim($text));
        if ($stmt->getEndLine()>$end) $text .= ' …';
        if (mb_strlen($text)>160) $text = mb_substr($text,0,157).'…';
        if ($text==='') return null;
        return '/* php:'.$start.' '.str_replace('*/','* /',$text).' */';
    }

    // A chain can fail on any assertion, after evaluating the subject.
    private function markAssertion(Node\Expr\MethodCall $call): void
    {
        if ($call->name->getStartLine()>$call->getStartLine() && ($marker=$this->sourceMarker($call->name))!==null)
            $this->lines[] = $marker;
    }

    // A computed field (e.g. an uploaded file) can fail before the request.
    // Annotate only a separate step, and restore the location of its caller.
    private function arrayEntry(Node\Expr $expr): string
    {
        $start = count($this->lines);
        $value = $this->value($expr);
        $at = count($this->lines)-1;
        if (!$expr instanceof Node\Expr\MethodCall || $at<$start) return $value;
        // A response entry emits both a request and its assertions. Attribute
        // the whole entry to its own line, keeping any more precise markers.
        $chain = $expr->name instanceof Node\Identifier && str_starts_with((string)$expr->name,'assert');
        if (!$chain && !str_starts_with($this->lines[$at],"let $value = ")) return $value;
        $node = $chain ? $expr : $expr->name;
        if (!($marker=$this->sourceMarker($node))) return $value;
        if ($chain) $at=$start;
        for ($i=$at-1;$i>=0;--$i) {
            if (!self::isSourceMarker($this->lines[$i])) continue;
            if (str_starts_with($this->lines[$i],'/* php:'.$node->getStartLine().' ')) break;
            $this->lines[] = $this->lines[$i];
            array_splice($this->lines,$at,0,[$marker]);
            break;
        }
        return $value;
    }

    private static function isSourceMarker(string $line): bool
    {
        return str_starts_with($line,'/* php:');
    }

    private function caseHeader(string $label, int $line): string
    {
        $where = $this->sourcePath===null ? "line $line" : basename($this->sourcePath).":$line";
        return '// '.preg_replace('/\s+/',' ',$label).' ('.$where.')';
    }

    private static function snakeName(string $name): string
    {
        $name = preg_replace('/(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])/','_',$name);
        $name = strtolower(trim(preg_replace('/[^A-Za-z0-9]+/','_',$name),'_'));
        if ($name==='') return 'value';
        if (ctype_digit($name[0])) $name = 'v_'.$name;
        return $name;
    }

    private static function runtimeItems(): array
    {
        static $items = null;
        if ($items===null) {
            preg_match_all('/\b(?:fn|struct|enum|const|static|type|mod|trait|macro_rules!)\s+([A-Za-z_]\w*)/',
                file_get_contents(__DIR__.'/runtime.rs').file_get_contents(__DIR__.'/batch.rs'),$m);
            $items = array_fill_keys($m[1],true);
        }
        return $items;
    }

    private const SEGMENT = '/("(?:[^"\\\\]|\\\\.)*"|\/\/[^\n]*)/';

    // Splits Rust source into code and literal segments (strings and line comments); only code is rewritten.
    private static function codeSegments(string $code): array
    {
        return preg_split(self::SEGMENT,$code,-1,PREG_SPLIT_DELIM_CAPTURE);
    }

    private static function rewriteCode(string $code, callable $rewrite): string
    {
        $parts = self::codeSegments($code);
        foreach ($parts as $i=>$part) if ($i%2===0) $parts[$i] = $rewrite($part);
        return implode('',$parts);
    }

    // The same text with literals blanked, so offsets still match.
    private static function masked(string $code): string
    {
        return preg_replace_callback(self::SEGMENT,static fn($m)=>str_contains($m[0],"\n")
            ? preg_replace('/[^\n]/',' ',$m[0]) : str_repeat(' ',strlen($m[0])),$code);
    }

    // How many times the name is bound: let, assignment, closure or match pattern, loop variable.
    private static function bindings(string $masked, string $id): int
    {
        return preg_match_all('/\blet (?:mut )?'.$id.'\b|(?<!let )(?<!let mut )\b'.$id.'\s*(?:[-+*\/%|&^]|<<|>>)?=(?![=>])|\|[^|\n]*\b'.$id.'\b[^|\n]*\||\b(?:Some|Ok|Err)\('.$id.'\)|\bfor (?:mut )?'.$id.'\b|\blet \([^)]*\b'.$id.'\b/',$masked);
    }

    private static function readableChecks(string $code): string
    {
        $code = preg_replace('/_checks\.set\(_checks\.get\(\) \+ (.+?)\);/','checks.record($1);',$code);
        $code = str_replace(['let _checks = std::rc::Rc::new(std::cell::Cell::new(0usize));','std::rc::Rc<std::cell::Cell<usize>>'],
            ['let checks = Checks::default();','Checks'],$code);
        $code = preg_replace('/if _checks\.get\(\) == _setup_checks \{ without_checks\(\)\?; \}\n(\s*)if std::env::var_os\("UNIT_REPORT_CHECKS"\)\.is_some\(\) \{ eprintln!\("(case_\w+): \{\} checks", _checks\.get\(\) \+ ASSERTED\.get\(\)\); \}/',
            'finish_checks("$2", &checks, setup_checks)?;',$code);
        $code = preg_replace('/if std::env::var_os\("UNIT_REPORT_CHECKS"\)\.is_some\(\) \{ eprintln!\("(case_\w+): \{\} checks", _checks\.get\(\) \+ ASSERTED\.get\(\)\); \}/',
            'report_checks("$1", &checks);',$code);
        return self::rewriteCode($code,static fn($part)=>preg_replace(['/\b_setup_checks\b/','/\b_checks\b/'],['setup_checks','checks'],$part));
    }

    private function readableCase(string $code, array $names, array $hints): string
    {
        $lines = [];
        $pending = null;
        foreach (explode("\n",$code) as $line) {
            $trimmed = trim($line);
            if ($trimmed==='') continue;
            if (preg_match('~^(\s*)/\* php:(\d+) (.*) \*/$~D',$line,$m)) {
                // A statement that emitted nothing keeps no comment.
                $pending = $m[1].'// L'.$m[2].': '.$m[3];
                continue;
            }
            if ($pending!==null) {
                if ($trimmed!=='}' && !str_starts_with($trimmed,'Ok(())')) $lines[] = $pending;
                $pending = null;
            }
            $lines[] = $line;
        }
        $code = self::readableChecks(implode("\n",$lines));
        $id = '_[a-z]+(?:_[0-9]+)+';
        $masked = self::masked($code);
        // let _local_7 = _result_5; where _result_5 is read only there: one name for both.
        if (preg_match_all('/^[ \t]*let ('.$id.') = ('.$id.');\n/m',$code,$aliases,PREG_SET_ORDER)) {
            foreach ($aliases as [$line,$alias,$source]) {
                if (preg_match_all('/\b'.$source.'\b/',$masked)!==2 || substr_count($code,$line)!==1 ||
                    self::bindings($masked,$alias)!==1 || self::bindings($masked,$source)!==1) continue;
                $code = str_replace($line,'',$code);
                $code = self::rewriteCode($code,static fn($part)=>preg_replace('/\b'.$source.'\b/',$alias,$part));
                $masked = self::masked($code);
                if (!isset($names[$alias]) && isset($names[$source])) $names[$alias] = $names[$source];
                if (!isset($hints[$alias]) && isset($hints[$source])) $hints[$alias] = $hints[$source];
            }
        }
        // let _response_9 = _local_4.clone(); only to pass a copy on: clone where it is used.
        if (!preg_match('/\bmove\b/',$masked) &&
            preg_match_all('/^[ \t]*let ('.$id.') = ('.$id.')\.clone\(\);\n/m',$code,$copies,PREG_SET_ORDER)) {
            foreach ($copies as [$line,$copy,$source]) {
                if (substr_count($code,$line)!==1 || self::bindings($masked,$copy)!==1 || self::bindings($masked,$source)!==1) continue;
                // A loop may append to the source between the copy and its
                // use. Moving clone() past that mutation loses PHP's snapshot.
                if (preg_match('/\blet mut '.$source.'\b/',$masked)) continue;
                $code = str_replace($line,'',$code);
                $code = self::rewriteCode($code,static fn($part)=>preg_replace(['/\b'.$copy.'\.clone\(\)/','/\b'.$copy.'\b/'],
                    [$source.'.clone()',$source.'.clone()'],$part));
                $masked = self::masked($code);
            }
        }
        // A call whose value is never read needs no name.
        // Count all results in the same snapshot, before removing any declarations.
        preg_match_all('/\b_result_[0-9]+\b/',$masked,$results);
        $counts = array_count_values($results[0]);
        $before = $code;
        $code = preg_replace_callback('/^([ \t]*)let (_result_[0-9]+) = (app\.(?:call|scalar|get|post|put|patch|delete|json_api)\(|create!\(|model!\()/m',
            static fn($m)=>($counts[$m[2]] ?? 0)===1 ? $m[1].$m[3] : $m[0],$code);
        if ($before!==$code) $masked = self::masked($code);
        preg_match_all('/\b'.$id.'\b/',$masked,$all,PREG_OFFSET_CAPTURE);
        $first = $last = [];
        foreach ($all[0] as [$word,$at]) {
            $first[$word] ??= $at;
            $last[$word] = $at;
        }
        if (!$first) return $code;
        $taken = self::runtimeItems();
        preg_match_all('/\b[A-Za-z_]\w*\b/',$masked,$words);
        foreach ($words[0] as $word) if (!isset($first[$word])) $taken[$word] = true;
        foreach (self::RUST_KEYWORDS as $word) $taken[$word] = true;
        $rename = $holders = [];
        foreach (array_keys($first) as $local) {
            $kind = explode('_',$local)[1];
            $base = isset($names[$local]) ? self::snakeName($names[$local])
                : (isset($hints[$local]) ? self::snakeName($hints[$local]) : match ($kind) {
                    'result', 'local' => 'value',
                    default => $kind,
                });
            if (in_array($base,self::RUST_KEYWORDS,true)) $base .= '_';
            if ($first[$local]===$last[$local]) $base = '_'.ltrim($base,'_');
            // Rust may declare the same name again, as PHP reassigns: only when every
            // earlier holder of the name is last read on or before this declaration's line.
            $lineStart = strrpos(substr($masked,0,$first[$local]),"\n");
            $lineStart = $lineStart===false ? 0 : $lineStart+1;
            $lineEnd = strpos($masked,"\n",$first[$local]);
            $lineEnd = $lineEnd===false ? strlen($masked) : $lineEnd;
            $declared = (bool)preg_match('/^\s*let (?:mut )?'.$local.'\b/',substr($masked,$lineStart,$lineEnd-$lineStart));
            if ($declared && isset($holders[$base]) &&
                max(array_map(static fn($held)=>$last[$held],$holders[$base]))<$lineEnd) {
                $rename[$local] = $rename[$holders[$base][0]];
                $holders[$base][] = $local;
                continue;
            }
            $name = $base;
            for ($n=2; isset($taken[$name]); ++$n) $name = rtrim($base,'_').'_'.$n;
            $taken[$name] = true;
            $rename[$local] = $name;
            $holders[$base] = [$local];
        }
        return self::rewriteCode($code,static fn($part)=>preg_replace_callback('/\b'.$id.'\b/',static fn($m)=>$rename[$m[0]] ?? $m[0],$part));
    }
}
