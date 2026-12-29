<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S, Stmt as T, Identifier, Name};

// libtest can run a consumer alone, concurrently, or before its producer.
// Keep the two declarations selectable. Replay the prerequisite inside the
// consumer process and carry only its Playwright handle across runner calls.
trait BrowserContextPair
{
    private bool $contextPair=false;
    private bool $pairAsks=false;

    private function contextPair(array $tree): array
    {
        $offset=($tree[0] ?? null) instanceof T\Declare_ ? 1 : 0;
        if (count($tree)!==$offset+4) return $tree;
        [$init,$reset,$first,$second]=array_slice($tree,$offset);
        if (!$init instanceof T\Expression || !$reset instanceof T\Expression) return $tree;
        $new=$init->expr ?? null;
        if (!$new instanceof E\Assign || !$new->expr instanceof E\New_ ||
            !$new->expr->class instanceof Name || (string)$new->expr->class!=='stdClass' ||
            $new->expr->args || !$new->var instanceof E\Variable || !is_string($new->var->name)) return $tree;
        $holder=$new->var->name;
        $assign=$reset->expr ?? null;
        if (!$assign instanceof E\Assign || !$assign->expr instanceof E\ConstFetch ||
            (string)$assign->expr->name!=='null' || !$assign->var instanceof E\PropertyFetch ||
            !$assign->var->var instanceof E\Variable || $assign->var->var->name!==$holder ||
            !$assign->var->name instanceof Identifier || $holder==='this') return $tree;
        $field=(string)$assign->var->name;
        $closures=[];
        foreach ([$first,$second] as $stmt) {
            if (!$stmt instanceof T\Expression || !called($stmt->expr,['it','test'])) return $tree;
            [, $fn]=argsOf($stmt->expr,2);
            if (!$fn instanceof E\Closure || count($fn->uses)!==1 || $fn->uses[0]->byRef ||
                $fn->uses[0]->var->name!==$holder || $fn->params) return $tree;
            $closures[]=clone $fn;
        }
        [$producer,$consumer]=$closures;
        $setup=$producer->stmts;
        $check=array_pop($setup);
        $save=array_pop($setup);
        $capture=$save->expr ?? null;
        if (!$save instanceof T\Expression || !$capture instanceof E\Assign || !$capture->expr instanceof E\MethodCall ||
            !$capture->expr->name instanceof Identifier || (string)$capture->expr->name!=='page' ||
            $capture->expr->args || !called($capture->expr->var,['visit']) ||
            !$check instanceof T\Expression) return $tree;
        if ((new PhpParser\NodeFinder)->findFirst($setup,static fn($n)=>$n instanceof E\Variable &&
            ($n->name===$holder || !is_string($n->name)))) return $tree;
        $steps=$consumer->stmts;
        $final=array_pop($steps);
        $next=array_pop($steps);
        if (!$next instanceof T\Expression || !called($next->expr,['visit']) ||
            !$final instanceof T\Expression || !in_array(count($steps),[3,6],true)) return $tree;
        $verbose=count($steps)===6;
        $flag=$steps[1]->expr->var ?? null;
        $caught=$steps[$verbose ? 3 : 2]->catches[0]->var ?? null;
        $detail=$verbose ? ($steps[2]->expr->var ?? null) : new E\Variable('detail');
        foreach ([$flag,$caught,$detail] as $var) {
            if (!$var instanceof E\Variable || !is_string($var->name)) return $tree;
        }
        $names=[$holder,$flag->name,$caught->name];
        if ($verbose) $names[]=$detail->name;
        if (count(array_unique($names))!==count($names) || in_array('this',$names,true)) return $tree;

        // Only accept the exact control flow of a closed-page probe. In
        // particular a different catch type or an extra side effect matters.
        $slot='$'.$holder.'->'.$field;
        $ok='$'.$flag->name;
        $err='$'.$detail->name;
        $ex='$'.$caught->name;
        $pattern=$slot.'=visit("path")->page(); expect('.$slot.'->url())->toContain("fragment");'.
            'expect('.$slot.')->not->toBeNull("missing");'.$ok.'=true;'.
            ($verbose ? $err.'=null;' : '').
            'try {'.$slot.'->goto("about:blank");} catch(Throwable '.$ex.'){'.$ok.'=false;'.
            ($verbose ? $err.'=mb_substr('.$ex.'->getMessage(),0,90);' : '').'}'.
            ($verbose ? 'fwrite(STDERR,"prefix".('.$ok.'?"yes":"no")."suffix");'.
                'if('.$err.'!==null){fwrite(STDERR,"prefix'.$err.'\\n");}' : '').
            'expect('.$ok.')->toBeFalse("usable");';
        global $parser;
        $actual=[$save,$check,...$steps,$final];
        $template=$parser->parse('<?php '.$pattern);
        $strings=[];
        if (!self::contextShape($template,$actual,$strings)) return $tree;

        // For a lifecycle probe, the role is a prerequisite. Never substitute
        // a form login in tests that exercise the auth helper itself.
        if ($setup && (count($setup)!==1 || !$setup[0] instanceof T\Expression ||
            !browserContextCall($setup[0]->expr) || (string)$setup[0]->expr->name!=='browsingAs')) return $tree;
        $producer->uses=$consumer->uses=[];
        $page=new E\Variable('@captured');
        $read=new E\MethodCall(new E\MethodCall($page,'page'),'url');
        $assert=new E\MethodCall(new E\FuncCall(new Name('expect'),[new PhpParser\Node\Arg($read)]),
            'toContain',$check->expr->args,$check->expr->getAttributes());
        $producer->stmts=[...$setup,new T\Expression(new E\Assign($page,$capture->expr->var)),new T\Expression($assert)];
        $probe=clone $steps[0]->expr;
        $probe->setAttribute('contextProbe',$strings);
        $result=clone $final->expr;
        $result->setAttribute('contextResult',$strings['usable']);
        $consumer->stmts=[new T\Expression($probe),$next,new T\Expression($result)];
        $out=array_slice($tree,0,$offset);
        foreach ([$first,$second] as $index=>$stmt) {
            $copy=clone $stmt;
            $copy->expr=clone $stmt->expr;
            $copy->expr->args[1]=clone $stmt->expr->args[1];
            $copy->expr->args[1]->value=$closures[$index];
            $out[]=$copy;
        }
        $this->contextPair=true;
        $this->pairAsks=self::commentAsks($producer) || self::commentAsks($consumer);
        return $out;
    }

    private static function contextShape(mixed $pattern, mixed $node, array &$strings): bool
    {
        if (is_array($pattern)) {
            if (!is_array($node) || array_keys($pattern)!==array_keys($node)) return false;
            foreach ($pattern as $key=>$child) if (!self::contextShape($child,$node[$key],$strings)) return false;
            return true;
        }
        if (!$pattern instanceof PhpParser\Node) return $pattern===$node;
        if (!$node instanceof PhpParser\Node || $pattern::class!==$node::class) return false;
        if ($pattern instanceof S\String_ && $pattern->value!=='about:blank') {
            $strings[$pattern->value]=$node->value;
            return true;
        }
        if ($pattern instanceof PhpParser\Node\InterpolatedStringPart) {
            $strings['error_'.$pattern->value]=$node->value;
            return true;
        }
        foreach ($pattern->getSubNodeNames() as $key) {
            if (!self::contextShape($pattern->$key,$node->$key,$strings)) return false;
        }
        return true;
    }

    private function contextProbe(array $messages): array
    {
        $lines=[
            'let previous = retained.get().ok_or('.quoteRs($messages['missing']).')?.clone();',
            'let navigation = laravel_browser::run(async move {',
            '    tokio::time::timeout(std::time::Duration::from_secs(5), previous.goto("about:blank", None)).await',
            '}).await.map_err(|_| "previous page navigation timed out")?;',
        ];
        if (isset($messages['yes'])) {
            $lines[]='eprint!("{}{}{}", '.quoteRs($messages['prefix']).', if navigation.is_ok() { '.
                quoteRs($messages['yes']).' } else { '.quoteRs($messages['no']).' }, '.quoteRs($messages['suffix']).');';
            $lines[]='if let Err(error) = &navigation { eprint!("{}{}{}", '.quoteRs($messages['error_prefix']).
                ', error.to_string().chars().take(90).collect::<String>(), '.quoteRs($messages["error_\n"]).'); }';
        }
        return [$lines,1];
    }

    private function contextWrapper(string $module, string $first, string $second, bool $phpOnly): string
    {
        $tests=[];
        foreach ($phpOnly ? ['php'] : ['php','rust'] as $side) {
            $run=$side==='php' ? 'laravel_testing::run_php(' : 'laravel_testing::run_rust(crate::application, ';
            $tests[]=<<<RS
    #[tokio::test]
    async fn $side() {
        let _timer = laravel_testing::Timer::start(module_path!(), "$side");
        let retained = std::sync::OnceLock::new();
        {$run}async |app| {
            super::{$module}::$first(app, &retained).await.expect("Pest prerequisite");
        }).await;
        {$run}async |app| {
            super::{$module}::$second(app, &retained).await.expect("Pest case");
        }).await;
    }
RS;
        }
        return "mod $second {\n".implode("\n",$tests)."\n}";
    }
}
