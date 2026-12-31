<?php
declare(strict_types=1);

use PhpParser\Node\{Arg, Expr as E, Scalar as S, Identifier};

// A translated file that says neither which application it runs against nor which engine drives the page:
// `cargo laravel-test browser` compiles the same bytes for each. The crate has the runtime, and the data steps are
// the Rust of `suite` (Project::factory()->create() is Project::factory().create()), which the evaluator of
// unit/backend.rs answers.
trait BrowserPortable
{
    public bool $portable=false;
    // Given a step's PHP, why it has no Rust form, or null.
    public ?Closure $needsPhp=null;
    public array $enumItems=[];
    public ?Closure $enumName=null;
    public ?Closure $isEnumCase=null;
    private int $lateIndex=0;

    // A file that the older translation reads, without the project's code: its arguments are late texts.
    private function late(): bool
    {
        return $this->portable && !$this->served;
    }

    private static function isLate(string $text): bool
    {
        return preg_match('/^late~\d+~$/D',$text)===1;
    }

    // An argument that the test computes, as a selector or an expected text with the key of a model, takes the place
    // of a literal: it is read once, before the step waits for the page.
    private function lateArguments(E\MethodCall $call, callable $value): array
    {
        $method=(string)$call->name;
        // The last argument of these is computed already.
        $own=in_array($method,['type','typeSlowly','fill','append','attach','setInputFiles'],true);
        if (!$own && !str_starts_with($method,'assert') && !in_array($method,['click','check','uncheck','select','selectOption','clear','hover','focus','press','doubleClick','rightClick'],true)) return [$call,''];
        $lets='';
        $copy=clone $call;
        $locator=$call->hasAttribute('locatorChain');
        foreach ($copy->args as $i=>$arg) {
            if (!$arg instanceof Arg || $arg->unpack || $own && $i>=($locator ? 0 : 1)) continue;
            $x=$this->argument($arg->value);
            if ($x instanceof S\String_ || $x instanceof S\Int_ || $x instanceof S\Float_ || $x instanceof E\Array_ || $x instanceof E\ConstFetch || $x instanceof E\Closure || $x instanceof E\ArrowFunction || $x instanceof E\UnaryMinus) continue;
            if (in_array($method,['assertScript','assertCount'],true) && $i>0) continue;
            $n=$this->lateIndex++;
            $lets.="let late_$n = late_text(".$this->joinedText($x,$value).")?; ";
            $copy->args[$i]=clone $arg;
            $copy->args[$i]->value=new S\String_("late~$n~",$x->getAttributes());
        }
        return [$copy,$lets];
    }

    // "#task-{$task->id} .due" joins its parts in Rust: the direct engine knows then the shape of the selector.
    private function joinedText(E $x, callable $value): string
    {
        $parts=[];
        $add=static function ($part) use (&$add,&$parts,$value): void {
            if ($part instanceof E\BinaryOp\Concat) { $add($part->left); $add($part->right); return; }
            if ($part instanceof S\InterpolatedString) { array_map($add,$part->parts); return; }
            $parts[]=match (true) {
                $part instanceof PhpParser\Node\InterpolatedStringPart, $part instanceof S\String_ => quoteRs($part->value).'.to_owned()',
                default => 'late_part('.$value($part).')?',
            };
        };
        if (!$x instanceof E\BinaryOp\Concat && !$x instanceof S\InterpolatedString) return $value($x);
        $add($x);
        return 'text(&['.implode(', ',$parts).'].concat())';
    }

    private function withLate(string $step, E\MethodCall $call): string
    {
        $step=preg_replace('/"late~(\d+)~"/','late_$1',$step);
        // A check that writes its text inside another, such as a script.
        must(!str_contains($step,'late~'),$call,'a computed text in this check');
        return $step;
    }

    // The code runs on either engine: only the names that it imports change, when the crate is built.
    private function bothEngines(string &$code): array
    {
        // To the engine a late text is a text: only its lifetime is another.
        $direct=preg_replace('/\blet (late_\d+) = late_text\(/','let $1 = browser_string(',$code);
        if ($gap=$this->directGap($direct)) return ['engine'=>'playwright','engine_reason'=>$gap];
        $this->direct=true;
        // Checked against what the direct engine reads, on both: the test is the same one.
        $code=preg_replace('/\blet (late_\d+) = browser_string\(/','let $1 = late_text(',str_replace('laravel_testing::direct::checked(','checked(',$direct));
        $used=array_filter(self::DIRECT_FUNCTIONS,static fn($name)=>str_contains($code,"$name("));
        $names=implode(', ',['laravel_browser','pw','TestApp',...$used]);
        $code=preg_replace('/^(pub\(super\) async fn \w+\(browser: TestApp\) -> Result<\(\)> \{\n)    let _ = &browser;\n/',
            "$1    #[cfg(direct_engine)]\n    #[allow(unused_imports)]\n    use on_direct::{".$names."};\n    #[cfg(direct_engine)]\n    let browser = TestApp::new(browser);\n",$code,1,$count);
        if (!$count) throw new DomainException('unexpected test function');
        return ['engine'=>'both'];
    }

    // The steps of the data touch no page, and the crate has them on both engines.
    private static function dataFunctions(): array
    {
        static $names;
        if ($names!==null) return $names;
        preg_match_all('/\b(?:fn|macro_rules!) ([a-z_]\w*)/',file_get_contents(__DIR__.'/unit/testing.rs'),$found);
        return $names=[...array_diff($found[1],self::DIRECT_STEPS),'arg','json_arg','app_enum','late_text','late_part','php_enum','as_php'];
    }

    // The functions of the direct engine, for the crate that holds the files.
    public static function enginesModule(): string
    {
        return (new self(null))->directModule(true);
    }

    // The tests of the file whose data has a Rust form. The rows of the others say why they need PHP.
    private function portableSuite(string $body, string $bindings, string $strict, array &$cases): string
    {
        $rust=new RustSource('',$bindings,$strict,$this->enumName,$this->isEnumCase);
        $steps=$rust->steps();
        $kept=[];
        $functions=[];
        // Those that call themselves are apart, before the tests that call them.
        preg_match_all('/^#\[allow\(unused_labels, unused_variables\)\]\nfn (project_\w+)\(.*?^\}\n/ms',$body,$found,PREG_SET_ORDER);
        $recursive=array_column($found,0,1);
        foreach (preg_split('/^(?=pub\(super\) async fn |#\[allow\(unused_labels, unused_variables\)\]\nfn project_)/m',$body,-1,PREG_SPLIT_NO_EMPTY) as $function) {
            if (preg_match('/^pub\(super\) async fn (\w+)\(/',$function,$name)) $functions[$name[1]]=$function;
        }
        foreach ($cases as &$row) {
            if ($row['status']!=='generated') continue;
            $function=$functions[$row['rust']] ?? throw new RuntimeException("Missing {$row['rust']}");
            $calls=$row['calls'];
            unset($row['calls']);
            $why=isset($row['backend']) ? 'a fake of the browser that only the PHP server has' : null;
            unset($row['backend']);
            if ($this->contextPair) $why='a page kept for the next test';
            if (str_contains($function,'browser_roles')) $why='a sign-in with the role adapter of the project';
            preg_match_all('/\bapp\.(?:call|scalar)\((?:"[^"]*", )?(\d+)/',$function.implode('',array_filter($recursive,static fn($code,$name)=>str_contains($function,$name),ARRAY_FILTER_USE_BOTH)),$used);
            foreach ($used[1] as $id) $why??=($this->needsPhp)($steps[0][(int)$id] ?? $steps[1][(int)$id] ?? '');
            // The older translation doesn't tell these apart from a step of the application.
            if (!$this->served) foreach (['app.register('=>'a closure that PHP keeps','FAKE_DISK'=>'a disk of the test process','fake_disk_guard('=>'a disk of the test process','PEST_FRONTEND'=>'a frontend of its own','_frontend('=>'a frontend of its own'] as $code=>$reason)
                if (str_contains($function,$code)) $why??=$reason;
            // assertDatabaseHas() and the like are steps of testing.rs, not calls.
            $row['data']=$why!==null ? 'php' : ($calls ? 'rust' : 'none');
            if ($why!==null) {
                $row['data_reason']=$why;
                continue;
            }
            $kept[]=$function;
        }
        unset($row);
        if (!$kept) return '';
        $code=implode("\n",$kept);
        // One can call another.
        for ($used='';$used!==($now=implode('',array_filter($recursive,static fn($name)=>str_contains($code.$used,"$name("),ARRAY_FILTER_USE_KEY)));) $used=$now;
        $code=$used.$code;
        $rust=new RustSource($code,$bindings,$strict,$this->enumName,$this->isEnumCase);
        [$source]=$rust->render([],testFileName($this->filename));
        $this->enumItems=$rust->enums;
        return SharedFunctions::portable($source);
    }
}
