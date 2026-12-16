<?php
declare(strict_types=1);
// Only parse source. Never load a tested file or execute its closures.
use PhpParser\Node\{Expr as E,Scalar as S,Stmt as T,Name,Identifier};
require (getenv('LARAVEL_TEST_PARSER_AUTOLOAD') ?: __DIR__.'/../tenancy/vendor/autoload.php');
require_once __DIR__.'/groups.php';
require_once __DIR__.'/cases.php';
require_once __DIR__.'/browser-cases.php';
require_once __DIR__.'/pages.php';
require_once __DIR__.'/browser-setup.php';
require_once __DIR__.'/expectations.php';
$parser=(new PhpParser\ParserFactory)->createForNewestSupportedVersion();
$pp=new PhpParser\PrettyPrinter\Standard;
[$before,$after,$repeat,$checker]=file(__DIR__.'/known.txt',FILE_IGNORE_NEW_LINES);
function fingerprint($e){global $pp;return hash('sha256',$pp->prettyPrintExpr($e));}
function must($condition,$node,$message){
    if (!$condition) throw new DomainException("line ".$node->getStartLine()." ".$message);
}
function called($e,$names){
    return $e instanceof E\FuncCall && $e->name instanceof Name && $e->name->isUnqualified() && in_array((string)$e->name,$names,true);
}
function argsOf($expr,$n){
    must(count($expr->args)===$n,$expr,"argument count");
    $args=[];
    foreach($expr->args as $arg){
        must($arg instanceof PhpParser\Node\Arg && !$arg->name && !$arg->unpack && !$arg->byRef,$arg,"argument modifier");
        $args[]=$arg->value;
    }
    return $args;
}
function lit($s){
    must($s instanceof S\String_ && !preg_match('/[\\x00-\\x1f]/',$s->value) && preg_match('//u',$s->value),$s,"expected literal");
    return $s->value;
}
function quoteRs($s){
    $quoted = json_encode($s,JSON_THROW_ON_ERROR|JSON_UNESCAPED_UNICODE|JSON_UNESCAPED_SLASHES|JSON_UNESCAPED_LINE_TERMINATORS);
    // Keep directional formatting characters in the input, never in Rust source.
    return preg_replace_callback('/[\x{202A}-\x{202E}\x{2066}-\x{2069}]/u',
        static fn($m) => '\\u{'.substr(json_encode($m[0]),3,4).'}',$quoted);
}
function baseUrl($s){
    return $s instanceof E\PropertyFetch && $s->var instanceof E\Variable && $s->var->name==='this' && $s->name instanceof Identifier && (string)$s->name==='base';
}
function pathOf($s,$hook){
    if ($hook && baseUrl($s)) return '/';
    if ($hook && $s instanceof E\BinaryOp\Concat && baseUrl($s->left)) $s=$s->right;
    $path=lit($s);
    must(str_starts_with($path,'/') && !str_starts_with($path,'//') && !str_contains($path,chr(92)),$s,"relative path required");
    return $path;
}
function explicitBrowserSelector(string $selector): bool
{
    if (str_starts_with($selector,'[')) return true;
    return !str_ends_with($selector,'[]') &&
        (strpbrk($selector,'[#]>+~:*|^,=()')!==false || preg_match('/^\.|\.[A-Za-z_-]/',$selector)===1);
}

function scenario($node,bool $hook,?BrowserPages $pages,array $statements): array {
    global $checker;
    $out=[];$page=null;$checks=0;$canCheck=false;
    $fakes = ['mail'=>false,'http'=>false,'storage'=>[]];
    $setup = true;
    $frontend = null;
    $roles = false;
    $bodyStart = $cleanupStart = null;
    $bodyChecks = $setupChecks = 0;
    $objects = [];
    foreach($statements as $stmt){
        $phase = $stmt->getAttribute('phase');
        if ($phase==='body' && $bodyStart===null) {
            $bodyStart = count($out);
            $setupChecks = $checks;
        }
        if ($phase==='cleanup' && $cleanupStart===null) {
            $cleanupStart = count($out);
            $bodyChecks = $checks-$setupChecks;
        }
        must($stmt instanceof T\Expression,$stmt,"unsupported statement");
        $x=$stmt->expr;
        if ($phase==='cleanup') $setup=false;
        if ($setup && browserFake($x,$fakes)) continue;
        if ($setup && ($fakes['mail'] || $fakes['http'] || $fakes['storage'])) {
            $out[]='app.browser_fakes('.($fakes['mail']?'true':'false').', '.($fakes['http']?'true':'false').
                ', &['.implode(', ',array_map('quoteRs',$fakes['storage'])).']);';
        }
        $setup = false;
        if ($hook && $x instanceof E\Assign && fingerprint($x)===$checker){
            $canCheck=true;continue;
        }
        if ($canCheck && $x instanceof E\FuncCall && $x->name instanceof E\Variable && $x->name->name==='check'){
            [$num]=argsOf($x,1);
            must($num instanceof S\Int_ && $num->value>=0,$x,"expected literal count");
            $n=$num->value;
            $out[]='app.assert_sent::<Message>("Receipt", '.$n.');';
            $out[]='app.assert_queued::<Message>("Receipt", '.$n.');';
            $out[]='app.assert_pushed::<GeneratePdf>("GeneratePdf", '.$n.');';
            $checks+=3;continue;
        }
        $dest=null;
        if ($x instanceof E\Assign){
            must($x->var instanceof E\Variable && is_string($x->var->name) && !in_array($x->var->name,['check','this'],true),$x,"unsupported assignment");
            $dest=$x->var->name;$x=$x->expr;
        }
        if (browserContextCall($x) && str_starts_with((string)$x->name,'browsingAs')) {
            must($frontend && ($dest===null || ($dest!==$page && !isset($objects[$dest]))),$x,'expected frontend role assignment');
            if (!$roles) {
                $out[]='mod browser_roles { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/browser_roles.rs")); }';
                $roles = true;
            }
            $out[]=browserRole($x,$page);
            continue;
        }
        $chain=[];
        while($x instanceof E\MethodCall || $x instanceof E\PropertyFetch){
            must($x->name instanceof Identifier,$x,"dynamic method");
            array_unshift($chain,$x);$x=$x->var;
        }
        if ($pages && ($x instanceof E\New_ || ($x instanceof E\Variable &&
            is_string($x->name) && isset($objects[$x->name])))) {
            must($dest!==$page && ($chain || $dest!==null),$x,'invalid page object assignment');
            $object = $x instanceof E\New_ ? $pages->construct($x,$page) : $objects[$x->name];
            $chain = $pages->expand($object,$chain,$dest!==null);
            if ($dest!==null) $objects[$dest]=$object;
        }elseif(called($x,['visit'])){
            must($phase!=='cleanup',$x,'cleanup cannot replace browser page');
            $objects=[];
            [$url]=argsOf($x,1);
            $path = frontendVisit($url);
            must($frontend===null || $frontend===($path!==null),$url,'mixed browser origins');
            $frontend = $path!==null;
            $out[]='let page = app.'.($frontend?'visit_frontend':'visit').'('.quoteRs($path ?? pathOf($url,$hook)).').await;';
            $page=$dest;
        }elseif(called($x,['expect'])){
            [$text]=argsOf($x,1);
            must($dest === null,$x,"assigned expectation");
            $assertions = rustChecks($text, $chain, $page);
            array_push($out, ...$assertions);
            $checks += count($assertions);
            continue;
        }else{
            must(!$dest && $page!==null && $x instanceof E\Variable && $x->name===$page && $chain,$x,"unsupported expression");
        }
        foreach($chain as $call){
            must($call instanceof E\MethodCall,$call,'unsupported page property');
            $method=(string)$call->name;
            if ($guard = $call->getAttribute('guardedWait')) {
                [$condition,$timeout,$interval,$immediate] = $guard;
                $deadline = 'assert!(std::time::Instant::now() < deadline, "browser wait timed out after '.$timeout.' ms at PHP line '.$call->getStartLine().'");';
                $out[]='{';
                $out[]='    let deadline = std::time::Instant::now() + std::time::Duration::from_millis('.$timeout.');';
                $out[]='    loop {';
                if (!$immediate) $out[]='        '.$deadline;
                $out[]='        if '.$condition.' { break; }';
                $out[]='        tokio::time::sleep(std::time::Duration::from_millis('.$interval.')).await;';
                if ($immediate) $out[]='        '.$deadline;
                $out[]='    }';
                $out[]='}';
                continue;
            }
            if ($call->hasAttribute('frontendPath')) {
                $out[]='app.goto_frontend(&page, '.quoteRs($call->getAttribute('frontendPath')).').await;';
                continue;
            }
            if ($method==='navigate') {
                [$url]=argsOf($call,1);
                $out[]='page.visit('.quoteRs(pathOf($url,$hook)).').await;';
                continue;
            }
            if ($method==='wait') {
                [$seconds]=argsOf($call,1);
                must(($seconds instanceof S\Int_ || $seconds instanceof S\Float_) &&
                    is_finite($seconds->value) && $seconds->value>=0 && $seconds->value<=3600,
                    $call,'expected bounded literal browser wait');
                $millis=(int)round($seconds->value*1000);
                $out[]='tokio::time::sleep(std::time::Duration::from_millis('.$millis.')).await;';
                continue;
            }
            if (in_array($method,['assertVisible','assertMissing','assertEnabled','assertDisabled'],true)) {
                [$selector]=argsOf($call,1);
                $target=lit($selector);
                must(explicitBrowserSelector($target),$call,'expected explicit state selector');
                if ($poll=$call->getAttribute('visibilityPoll')) {
                    if ($method==='assertMissing') {
                        $out[]='app.wait_until_gone(&page, '.quoteRs($target).', '.$poll[0].', '.$poll[1].').await;';
                        continue;
                    }
                    $out[]='app.poll_visibility(&page, '.quoteRs($target).', '.$poll[0].', '.$poll[1].').await;';
                }
                $check=in_array($method,['assertVisible','assertMissing'],true) ? 'assert_visibility' : 'assert_enabled';
                $positive=in_array($method,['assertVisible','assertEnabled'],true) ? 'true' : 'false';
                $out[]='app.'.$check.'(&page, '.quoteRs($target).', '.$positive.').await;';
                ++$checks;
                continue;
            }
            $mapping=['press'=>'press','click'=>'click','fill'=>'fill','assertSee'=>'assert_see','assertDontSee'=>'assert_dont_see','assertPathIs'=>'assert_path','assertUrlIs'=>'url'];
            must(isset($mapping[$method]),$call,"unsupported method ".$method);
            $args=argsOf($call,$method==='fill'?2:1);
            if(str_starts_with($method,'assert'))$checks++;
            if($method==='assertUrlIs'){
                must(!$frontend,$call,'frontend URL needs an explicit origin');
                $out[]='assert_eq!(page.url(), format!("{}{}", app.url(), '.quoteRs(pathOf($args[0],$hook)).'));';continue;
            }
            $values=array_map('lit',$args);
            if($method==='click' && !explicitBrowserSelector($values[0])){
                must(preg_match('/^[a-zA-Z0-9 ]+$/D',$values[0]),$call,"ambiguous click selector");
                $values[0]='text='.$values[0];
            }
            $out[]='page.'.$mapping[$method].'('.implode(', ',array_map('quoteRs',$values)).').await;';
        }
    }
    must($bodyStart!==null && ($cleanupStart===null ? $checks>$setupChecks : $bodyChecks>0),
        $node,"no translatable assertions in test body");
    if ($cleanupStart!==null) {
        // Catch unwinding from each poll, including polls after an await.
        // Leave the setup page in scope and drop the body before cleanup.
        $out = [
            ...array_slice($out,0,$bodyStart),
            'let outcome = {',
            '    let mut body = std::pin::pin!(async {',
            ...array_slice($out,$bodyStart,$cleanupStart-$bodyStart),
            '    });',
            '    std::future::poll_fn(|cx| match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| std::future::Future::poll(body.as_mut(), cx))) {',
            '        Ok(poll) => poll.map(Ok),',
            '        Err(error) => std::task::Poll::Ready(Err(error)),',
            '    }).await',
            '};',
            ...array_slice($out,$cleanupStart),
            'if let Err(error) = outcome { std::panic::resume_unwind(error); }',
        ];
    }
    return [$out,$checks];
}
function translatePest(string $source, ?array $tree = null, ?array $pageInputs = null): array
{
    global $parser, $before, $after;
    $code = [];
    $rows=[];$cases=[];$hook=false;$block=false;
    try{
        $ast=$tree ?? $parser->parse($source);
        [$pages,$hashes] = $pageInputs ?? browserPageInputs();
        $ast = ($pages ?? new BrowserPages([]))->resolve($ast);
        // Preserve the benchmark's exact paired lifecycle contract.
        foreach ($ast as $i=>$stmt) {
            if ($stmt instanceof T\Expression && fingerprint($stmt->expr)===$before &&
                ($ast[$i+1]??null) instanceof T\Expression && fingerprint($ast[$i+1]->expr)===$after) {
                must(!$hook,$stmt,'duplicate benchmark lifecycle');
                $hook=true;
                unset($ast[$i],$ast[$i+1]);
            }
        }
        $planner = new BrowserCases();
        foreach (pestDeclarations(array_values($ast),[],true) as [$stmt,$parents,$locals,$hooks,$cleanup]) {
            if($stmt instanceof T\Declare_ && !$stmt->stmts && count($stmt->declares)===1 && (string)$stmt->declares[0]->key==='strict_types' && $stmt->declares[0]->value instanceof S\Int_)continue;
            $x=$stmt instanceof T\Expression?$stmt->expr:$stmt;
            if (called($x,['dataset'])) {
                $planner->register($x);
                continue;
            }
            $base=$x;
            while($base instanceof E\MethodCall)$base=$base->var;
            if(!called($base,['it','test']))$block=true;
            $cases[]=[$x,$parents,$hooks,$cleanup];
        }
        foreach($cases as $i=>[$node,$parents,$hooks,$cleanup]){
            try {
                must(!$block,$node,"file contains unrecognized setup or top-level statements");
                // Commit only after every row compiled successfully.
                $generated = $planner->compile($node,$parents,$hooks,$cleanup,$hook,$pages,$i+1);
                foreach ($generated as [$entry,$rust]) {
                    if (count($generated)>1) $entry['declaration']=$i;
                    $rows[]=$entry;
                    $code[]=$rust;
                }
            }catch(DomainException $e){$rows[]=['status'=>'review','line'=>$node->getStartLine(),'reason'=>$e->getMessage()];}
        }
    }catch(PhpParser\Error|DomainException $e){$rows[]=['status'=>'review','reason'=>$e->getMessage()];}
    if(!$rows)$rows[]=['status'=>'review','reason'=>'no Pest tests'];
    $pending=count($rows)-count($code);
    $report=['sha256'=>hash('sha256',$source),'known_lifecycle'=>$hook,'review'=>$pending,'cases'=>$rows];
    if (!empty($hashes)) $report['page_sources']=$hashes;
    return [$report, implode("\n", $code)];
}

function saveNew(string $path, string $contents): void
{
    $stream = fopen($path, 'xb');
    if (!$stream) throw new RuntimeException("Cannot create $path");
    try {
        if (fwrite($stream, $contents) !== strlen($contents)) throw new RuntimeException("Cannot write $path");
    } finally {
        fclose($stream);
    }
}

function saveSuite(string $out, array $report, string $body, bool $reuse = false): void
{
    $json = json_encode($report, JSON_PRETTY_PRINT|JSON_THROW_ON_ERROR)."\n";
    $rust = $body === '' ? '' : 'include!("support/application.rs");'."\n".$body."\n";
    if ($reuse) {
        $manifest = $out.'.json';
        if (is_link($manifest) || !is_file($manifest) || file_get_contents($manifest) !== $json ||
            is_link($out) || ($rust === '' ? file_exists($out) : (!is_file($out) || file_get_contents($out) !== $rust))) {
            throw new RuntimeException("Suite differs, choose a new prefix: $out");
        }
        return;
    }
    if (file_exists($out) || file_exists($out.'.json')) throw new RuntimeException("Suite already exists: $out");
    saveNew($out.'.json', $json);
    if ($rust !== '') saveNew($out, $rust);
}

if (realpath($argv[0]) === __FILE__) {
    if ($argc!==3 || !is_file($argv[1]) || file_exists($argv[2]) || file_exists($argv[2].'.json')) {
        fwrite(STDERR,"Usage: php migration/migrate.php source.php NEW_FILE.rs\n"); exit(1);
    }
    [$report, $body] = translatePest(file_get_contents($argv[1]));
    saveSuite($argv[2], $report, $body);
    echo json_encode($report)."\n";
    exit($report['review'] ? 2 : 0);
}
