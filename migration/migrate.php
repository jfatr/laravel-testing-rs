<?php
declare(strict_types=1);
// Only parse source. Never load a tested file or execute its closures.
use PhpParser\Node\{Expr as E,Scalar as S,Stmt as T,Name,Identifier};
require_once __DIR__.'/compiler.php';
require_once __DIR__.'/browser-compiler.php';
require_once __DIR__.'/pages.php';
require_once __DIR__.'/project-functions.php';
require_once __DIR__.'/browser-setup.php';
require_once __DIR__.'/page-direct.php';
require_once __DIR__.'/rows.php';
require_once __DIR__.'/outline.php';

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

function translatePest(string $source, ?array $tree = null, ?array $pageInputs = null, bool $preserveInactive=false, ?string $filename=null): array
{
    global $parser;
    $report = ['sha256'=>hash('sha256',$source),'known_lifecycle'=>false,'review'=>0,'cases'=>[]];
    $code = '';
    try {
        $pageInputs ??= browserPageInputs();
        [$pages,$hashes] = $pageInputs;
        $compiler=isset($pageInputs[2]) ? clone $pageInputs[2] : new PestCompiler;
        if ($hashes) $report['page_sources'] = $hashes;
        $ast = ($pages ?? new BrowserPages([]))->resolve($compiler->lowerVisits((new PhpParser\NodeTraverser(new CaseAliases))->traverse($tree ?? $parser->parse($source) ?? []),$filename));
        $browser = new BrowserCompiler($pages,$preserveInactive,$filename);
        $ast = $browser->lifecycle($ast);
        $report['known_lifecycle'] = $browser->known;
        [$result,$body,$bindings,$strict] = $compiler->compile($source,$filename,$browser,$ast);
        if ($browser->requiresPair() && count($result['cases'])!==2) {
            foreach ($result['cases'] as $case) {
                $result['review'][]=['line'=>$case['line'],'reason'=>'incomplete browser context pair'];
            }
            $result['cases']=[];
            $result['standalone']=$result['service']=0;
            $body='';
        }
        $report['generated_declarations'] = $result['standalone'] + $result['service'];
        if (!empty($result['inactive'])) {
            $module='pest_cases_'.substr(hash('sha256',$body),0,12);
            foreach ($result['inactive'] as $entry) {
                $entry['rust']=$module.'::'.$entry['rust'];
                $report['inactive'][]=$entry;
            }
        }
        foreach ($result['cases'] as $case) $report['cases'][] = $case;
        foreach ($result['review'] as $review) $report['cases'][] = ['status'=>'review']+$review;
        usort($report['cases'],static fn($a,$b)=>($a['line']??0)<=>($b['line']??0));
        $code = $browser->suite($body,$bindings,$strict,$report['cases']);
    } catch (PhpParser\Error|DomainException $error) {
        $report['cases'][] = ['status'=>'review','reason'=>$error->getMessage()];
    }
    // A case that serves its application can also hold the page in PHP, as code of the project expects
    // it: what has no Rust for its page runs with the page of `unit --browser-page`.
    if (getenv('DBG_FIRST')) foreach ($report['cases'] as $row) if ($row['status']==='review') fwrite(STDERR,'FIRST '.$filename.':'.($row['line'] ?? 0).' | '.$row['reason']."\n");
    if (isset($browser) && $browser->served && array_any($report['cases'],static fn($row)=>$row['status']==='review'))
        $code .= pageCases($source,$filename,$pageInputs[1],$preserveInactive,$report);
    if (!$report['cases'] && empty($report['inactive'])) $report['cases'][] = ['status'=>'review','reason'=>'no Pest tests'];
    $report['review'] = count(array_filter($report['cases'],static fn($row)=>$row['status']==='review'));
    return [$report,$code];
}

// Translate the cases under review with a page object of PHP, and replace their rows in $report.
function pageCases(string $source, ?string $filename, array $hashes, bool $preserveInactive, array &$report): string
{
    static $compilers=[];
    $helpers=browserHelperPaths();
    $root=$filename!==null && ($at=strrpos($filename,'/tests/'))!==false ? substr($filename,0,$at) : null;
    $sources=array_map(static fn($dir)=>"--sources=$root/$dir",array_filter($root===null ? [] : ['app','tests'],static fn($dir)=>is_dir("$root/$dir")));
    $options=['--browser-page',...($preserveInactive ? ['--preserve-inactive'] : []),...$sources,...$helpers];
    $compiler=clone ($compilers[json_encode($options)] ??= new PestCompiler($options));
    global $parser;
    $needs=BrowserCompiler::directRequested() ? PageNeeds::of(array_map(static fn($dir)=>substr($dir,10),$sources),$helpers,$parser->parse($source) ?? []) : null;
    $onDirect=false;
    [$result,$body,$bindings,$strict]=$compiler->compile($source,$filename);
    $known=$reviewed=$pages=[];
    foreach ($report['cases'] as $row) {
        if ($row['status']==='review') $reviewed[$row['line'] ?? 0][]=$row;
        else $known[$row['line']][]=$row['pest_name'];
    }
    // Two tests can share a line, and Rust may have only one. The page has the other when it has the names of
    // both. Otherwise nothing says which one is missing, and the line stays in review.
    foreach ($result['cases'] as $case) $pages[$case['line']][]=$case['name'];
    $unclear=array_filter(array_intersect_key($reviewed,$known),static fn($line)=>array_diff($known[$line],$pages[$line] ?? []) ||
        count(array_unique($pages[$line]))!==count($pages[$line]),ARRAY_FILTER_USE_KEY);
    $settled=static fn(int $line,?string $name=null)=>isset($known[$line]) &&
        (!isset($reviewed[$line]) || isset($unclear[$line]) || in_array($name,$known[$line],true));
    $module='pest_pages_'.substr(hash('sha256',$body.$bindings),0,12);
    $rows=array_filter($report['cases'],static fn($row)=>$row['status']!=='review');
    foreach ($unclear as $kept) array_push($rows,...$kept);
    $tests=[];
    foreach ($result['cases'] as $case) {
        if ($settled($case['line'],$case['name'])) continue;
        $id=$case['rust'];
        $gap=$needs?->gap($case['line']);
        $engine=match (true) { !$needs=>[], $gap===null=>['engine'=>'direct'], default=>['engine'=>'playwright','engine_reason'=>$gap] };
        $rows[]=['line'=>$case['line'],'source'=>$case['name'],'pest_name'=>$case['name'],'rust'=>"$module::$id",'assertions'=>$case['checks'],
            'status'=>'generated','backend'=>'php','page'=>'php','page_reason'=>pageReason($reviewed,$case)]+$engine;
        $run="super::$id()";
        if ($engine===['engine'=>'direct']) {
            $onDirect=true;
            $run='laravel_testing::direct::pages::run_case('.quoteRs($case['name']).", super::$id)";
        }
        $tests[]="mod $id {\n    #[test]\n    fn php() -> super::Result<()> { $run }\n}";
    }
    foreach ($result['review'] as $row) if (!$settled($row['line'] ?? 0)) $rows[]=['status'=>'review']+$row;
    usort($rows,static fn($a,$b)=>($a['line'] ?? 0)<=>($b['line'] ?? 0));
    $report['cases']=$rows;
    // When nothing of the file was Rust, its inactive declarations are only here.
    if (!isset($report['inactive'])) foreach ($result['inactive'] ?? [] as $row) {
        $id=$row['rust'];
        $label=quoteRs(preg_replace('/[\x00-\x1f]/',' ',$row['kind'].' '.$row['name'].' '.$row['reason']));
        $tests[]="mod $id {\n    #[test]\n    #[ignore = $label]\n    fn php() -> super::Result<()> { super::$id() }\n}";
        $report['inactive'][]=['rust'=>"$module::$id"]+$row;
    }
    foreach ($result['source_sha256'] ?? [] as $name=>$hash) $report['source_sha256'][$name]=$hash;
    if (!$tests) return '';
    // A page of PHP goes to the hosts that the project declares, as one of Rust does.
    $hosts=BrowserCompiler::declaredHosts();
    $files=array_filter(['bindings.php'=>$bindings,'project.php'=>$hosts ? file_get_contents(__DIR__.'/unit/project.php') : '','strict.php'=>$strict,'adapter.php'=>file_get_contents(__DIR__.'/unit/adapter.php'),
        'page.php'=>file_get_contents(__DIR__.'/unit/page.php'),'page-server.php'=>file_get_contents(__DIR__.'/unit/page-server.php'),
        'page.cjs'=>file_get_contents(__DIR__.'/unit/page.cjs')]+ProjectFunctions::given()->files,'strlen');
    // The wrappers above are the tests. One of an inactive declaration is in the other module.
    $body=preg_replace(['/^#\[test\]\n/m','/^#\[ignore = .*\]\n/m'],'',$body);
    $body=preg_replace('/Application::start_(?:case|isolated)\(/','start_page_case(',$body);
    $start="fn start_page_case(_name: &str) -> Result<Application> {\n    let dir = CaseDirectory::create()?;\n";
    foreach ($files as $name=>$content) $start.='    std::fs::write(dir.0.join("'.$name.'"), '.quoteRs($content).")?;\n";
    $start.='    let bindings = dir.0.join("bindings.php");'."\n    let _alone = laravel_testing::starting();\n    let mut command = Command::new(\"php\");\n".
        '    command.env("UNIT_TEST_FILE", '.quoteRs(testFileName($filename)).");\n".
        ($hosts ? '    command.env("UNIT_PAGE_HOSTS", '.quoteRs(json_encode($hosts,JSON_THROW_ON_ERROR)).");\n" : '').
        // The library, and not this module: every file of the suite has one of its own.
        "    #[cfg(unix)]\n".($onDirect ?
            // None on Playwright, for the cases that need it and for one that begins again there.
            "    match laravel_testing::direct::pages::socket(&dir.0) {\n        Some(socket) => command.env(\"UNIT_PAGE_HOST\", socket),\n".
            "        None => command.env(\"UNIT_PAGE_HOST\", laravel_testing::page_host(&dir.0.join(\"page.cjs\"), true)?),\n    };\n" :
            "    command.env(\"UNIT_PAGE_HOST\", laravel_testing::page_host(&dir.0.join(\"page.cjs\"), true)?);\n").
        "    Application::spawn(Some(dir), bindings, command)\n}\n";
    return "\nmod $module {\n#![forbid(unsafe_code)]\n#![allow(dead_code, unused_variables, unused_assignments)]\n\n".
        file_get_contents(__DIR__.'/unit/runtime.rs')."\n$start\n$body\n".implode("\n",$tests)."\n}";
}

// Why Rust has no body for this test. A reason of the whole file has no line.
function pageReason(array $reviewed, array $case): string
{
    $rows=$reviewed[$case['line']] ?? $reviewed[0] ?? [];
    // Two tests of a line: the row of its own name, which a row of a data set only begins with.
    foreach ($rows as $row) if (str_starts_with($case['name'],$row['name'] ?? '-')) $rows=[$row];
    // The row has the line of the test already, and the reason that of the step.
    return $rows ? (string)$rows[0]['reason'] : 'not translated';
}

// For whoever translates: how many tests are Rust whole, and why the others keep their body in PHP.
function pageSummary(array $cases): ?string
{
    if (getenv('LARAVEL_TEST_BROWSER_SERVER')!=='case') return null;
    $cases=array_filter($cases,static fn($row)=>$row['status']==='generated');
    if (!$cases) return null;
    $kept=array_filter($cases,static fn($row)=>($row['page'] ?? null)==='php');
    $lines=['Browser tests: '.(count($cases)-count($kept)).' are Rust whole, '.count($kept).' keep their body in PHP'];
    $reasons=array_count_values(array_map(static fn($row)=>preg_replace('/^line \d+ /','',$row['page_reason']),$kept));
    arsort($reasons);
    foreach ($reasons as $reason=>$count) $lines[]="  $count in PHP: $reason";
    return implode("\n",$lines)."\n";
}

function saveSuite(string $out, array $report, string $body, bool $reuse = false): void
{
    $json = json_encode($report, JSON_PRETTY_PRINT|JSON_THROW_ON_ERROR)."\n";
    // In this repository keep generated fixtures small. External crates get
    // self-contained output and do not need a checkout of the translator.
    if (realpath(dirname($out))===realpath(__DIR__.'/../tests')) {
        foreach (['unit/runtime.rs','browser-runtime.rs','browser-try.rs','browser-ops.rs'] as $file) {
            $body = str_replace(file_get_contents(__DIR__.'/'.$file),
                'include!("../migration/'.$file.'");'."\n",$body);
        }
    }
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
    $preserveInactive=($argv[3] ?? null)==='--preserve-inactive';
    if ($argc!==($preserveInactive ? 4 : 3) || !is_file($argv[1]) || file_exists($argv[2]) || file_exists($argv[2].'.json')) {
        fwrite(STDERR,"Usage: php migration/migrate.php source.php NEW_FILE.rs [--preserve-inactive]\n"); exit(1);
    }
    [$report, $body] = translatePest(file_get_contents($argv[1]),preserveInactive:$preserveInactive,filename:$argv[1]);
    saveSuite($argv[2], $report, $body);
    echo json_encode($report)."\n";
    fwrite(STDERR,pageSummary($report['cases']).BrowserCompiler::engineSummary($report['cases']));
    exit($report['review'] ? 2 : 0);
}
