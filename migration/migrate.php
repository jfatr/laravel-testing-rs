<?php
declare(strict_types=1);
// Only parse source. Never load a tested file or execute its closures.
use PhpParser\Node\{Expr as E,Scalar as S,Stmt as T,Name,Identifier};
require_once __DIR__.'/compiler.php';
require_once __DIR__.'/browser-compiler.php';
require_once __DIR__.'/pages.php';
require_once __DIR__.'/browser-setup.php';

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
        $ast = ($pages ?? new BrowserPages([]))->resolve($compiler->lowerVisits($tree ?? $parser->parse($source) ?? [],$filename));
        $browser = new BrowserCompiler($pages,$preserveInactive,$filename);
        $ast = $browser->lifecycle($ast);
        $report['known_lifecycle'] = $browser->known;
        [$result,$body,$bindings,$strict] = $compiler->compile($source,browser:$browser,tree:$ast);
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
    if (!$report['cases'] && empty($report['inactive'])) $report['cases'][] = ['status'=>'review','reason'=>'no Pest tests'];
    $report['review'] = count(array_filter($report['cases'],static fn($row)=>$row['status']==='review'));
    return [$report,$code];
}

function saveSuite(string $out, array $report, string $body, bool $reuse = false): void
{
    $json = json_encode($report, JSON_PRETTY_PRINT|JSON_THROW_ON_ERROR)."\n";
    // In this repository keep generated fixtures small. External crates get
    // self-contained output and do not need a checkout of the translator.
    if (realpath(dirname($out))===realpath(__DIR__.'/../tests')) {
        foreach (['unit/runtime.rs','browser-runtime.rs'] as $file) {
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
    exit($report['review'] ? 2 : 0);
}
