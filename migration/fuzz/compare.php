<?php
declare(strict_types=1);

// Runs the Pest files of a project with Pest and translated, and compares case by case.
// php compare.php PROJECT [--refused] [FILE ...]
// PROJECT holds laravel-testing.toml and app/. CARGO_LARAVEL_TEST is the runner. Exit 1: a difference.

/** @return array<string,array{status:string,line:?int,message:string}> by file and case */
function pestResults(string $xml): array
{
    $results = [];
    $document = new DOMDocument;
    $document->loadXML(mb_scrub(file_get_contents($xml),'UTF-8'),LIBXML_PARSEHUGE);
    foreach ($document->getElementsByTagName('testcase') as $case) {
        [$file] = explode('::',$case->getAttribute('file'));
        // Pest calls a test without checks risky, and the runner fails it.
        $row = ['status'=>$case->getAttribute('assertions')==='0' ? 'risky' : 'pass','line'=>null,'message'=>''];
        foreach ($case->childNodes as $node) {
            if (!$node instanceof DOMElement) continue;
            if ($node->tagName==='skipped') $row['status'] = 'skip';
            elseif (in_array($node->tagName,['failure','error'],true)) {
                preg_match('~^at '.preg_quote($file).':(\d+)~m',$node->textContent,$line);
                $message = str_starts_with($node->textContent,$case->getAttribute('name')) ? substr($node->textContent,strlen($case->getAttribute('name'))) : $node->textContent;
                $row = ['status'=>'fail','line'=>isset($line[1]) ? (int)$line[1] : null,
                    'message'=>$node->getAttribute('type').': '.trim(preg_replace('~^at .*~ms','',$message))];
            }
        }
        $results[$file.': '.$case->getAttribute('name')] = $row;
    }
    return $results;
}

/** @return array{0:array<string,array{status:string,line:?int,message:string}>,1:list<string>} */
function rustResults(string $log, string $report): array
{
    $results = [];
    $last = null;
    foreach (explode("\n",$log) as $line) {
        if (preg_match('~^(PASS|FAIL|SKIP)\w*\s+[\d.]+ s\s+(tests/.*)$~',$line,$m)) {
            $results[$last=$m[2]] = ['status'=>strtolower($m[1]),'line'=>null,'message'=>''];
        } elseif ($last!==null && (str_starts_with($line,'  ') ||
            (str_starts_with($results[$last]['message'],'ServiceException at `') && substr_count($results[$last]['message'],'`')===1))) {
            if (preg_match('~^  at (tests/\S+?):(\d+): ~',$line,$m)) $results[$last]['line'] ??= (int)$m[2];
            else $results[$last]['message'] = trim($results[$last]['message'].' '.trim($line));
        } else $last = null;
    }
    $data = is_file($report) ? json_decode(file_get_contents($report),true) : [];
    return [$results,$data['untranslated'] ?? []];
}

// PHPUnit describes the assertion in prose. Compare only details present in
// both reports, including the two values when both sides print scalar operands.
function anotherAssertion(string $pest,string $rust): bool
{
    // Unary expectations have no expected operand. Reject the old placeholder
    // even if the matcher name and source line happen to agree.
    if (preg_match('~^(?:not )?toBe[A-Z]\w*: got .*?, expected ~s',$rust)) return true;
    if (preg_match('~^Expecting (.*) not to be (\w+) \.$~s',$rust,$got)) {
        return !preg_match('~Expecting (.*) not to be (\w+) \.~s',$pest,$want) || $got[2]!==$want[2];
    }
    if (str_starts_with($rust,'Failed asserting that ')) {
        if (!preg_match('~^Failed asserting that (.*) is ((?:of type )?\w+)\.$~s',$rust,$got) ||
            !preg_match('~Failed asserting that (.*?) is ((?:of type )?\w+)\.~s',$pest,$want)) return true;
        if ($got[2]!==$want[2]) return true;
        // Array and object exporters differ. Scalars with a common spelling must agree.
        return preg_match("~^(?:-?\d+|true|false|null|'[a-zA-Z0-9 _-]*')$~D",$want[1]) && $got[1]!==$want[1];
    }
    if (!preg_match('~^(not )?(to\w+): got (.*), expected (?:anything but )?(.*)$~s',$rust,$got)) return false;
    if (!str_contains($pest,'Failed asserting that ')) return false;
    $value = static function(string $value): ?string {
        if (preg_match('~^(?:Int|Bool)\((-?\d+|true|false)\)$~D',$value,$m)) return $m[1];
        if ($value==='Null') return 'null';
        if (preg_match('~^"([a-zA-Z0-9 _-]*)"$~D',$value,$m)) return "'$m[1]'";
        return null;
    };
    if (preg_match("~Failed asserting that (-?\d+|true|false|null|'[^'\\n]*') is (not )?identical to (-?\d+|true|false|null|'[^'\\n]*')\.~",$pest,$want)) {
        if ($got[2]!=='toBe' || $got[1]!==$want[2]) return true;
        return (($actual=$value($got[3]))!==null && $actual!==$want[1]) ||
            (($expected=$value($got[4]))!==null && $expected!==$want[3]);
    }
    // Pest's format predicates add a second, generic "false is true" failure.
    if (substr_count($pest,'Failed asserting that ')===1 &&
        preg_match('~Failed asserting that .*? is (not )?(true|false|null)\.~i',$pest,$want)) {
        $methods=match (strtolower($want[2])) {
            'true'=>['toBeTrue','toBeTruthy'], 'false'=>['toBeFalse','toBeFalsy'], default=>['toBeNull'],
        };
        return $got[1]!==$want[1] || !in_array($got[2],$methods,true);
    }
    if (str_contains($pest,'two arrays are identical')) return $got[2]!=='toBe' || $got[1]!=='';
    return false;
}

/** Whether a line is in the statement of a file that starts at another one: the runner names the start of a loop. */
function within(string $path, int $line, int $start): bool
{
    static $trees = [];
    if (!isset($trees[$path])) {
        $trees[$path] = [];
        $tree = (new PhpParser\ParserFactory)->createForNewestSupportedVersion()->parse(file_get_contents($path));
        foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree,PhpParser\Node\Stmt::class) as $stmt)
            $trees[$path][$stmt->getStartLine()] = max($trees[$path][$stmt->getStartLine()] ?? 0,$stmt->getEndLine());
    }
    return $start<=$line && ($trees[$path][$start] ?? 0)>=$line;
}

/** What a step of the run printed. A loop in Rust that never ends has no limit in the runner: $late stops it. */
function step(string $directory, array $command, ?int &$status=null, ?Closure $late=null): string
{
    $log = tempnam(sys_get_temp_dir(),'fz');
    $process = proc_open($command,[['file','/dev/null','r'],['file',$log,'a'],['file',$log,'a']],$pipes,$directory);
    for ($start=time();$late && proc_get_status($process)['running'];usleep(20000)) {
        if (time()-$start<(int)(getenv('FUZZ_LIMIT') ?: 60)) continue;
        $late();
        $start = time();
    }
    $status = proc_close($process);
    $text = file_get_contents($log);
    unlink($log);
    return $text;
}

/** Ends the test binaries that still run. @return array<string,string> the cases that each one was in */
function endless(string $project): array
{
    $stuck = [];
    foreach (glob('/proc/[0-9]*/exe') as $exe) {
        $binary = @readlink($exe);
        if (!$binary || !str_starts_with($binary,"$project/.laravel-test/") || basename($binary)!=='run') continue;
        $process = dirname($exe);
        $log = @file_get_contents("$process/fd/2");
        if ($log===false) continue;
        [$path] = explode("\0",file_get_contents("$process/cmdline"));
        $report = json_decode(file_get_contents(dirname($path).'/report.json'),true);
        // Its threads take the cases in order, so those without a result before the last one with it are stuck.
        $threads = 2;
        foreach ($report['cases'] as $case) {
            if (preg_match('~^(PASS|FAIL|SKIP) '.$case['rust'].' ~m',$log)) continue;
            $stuck[$report['files'][$case['file']]['path'].': '.$case['name']] = 'does not end';
            if (!--$threads) break;
        }
        posix_kill((int)basename($process),SIGKILL);
    }
    return $stuck;
}

/** Blanks the program of a case in its file. */
function blank(string $path, int $line): void
{
    $source = file($path);
    $indent = strspn($source[$line-1],' ');
    for ($n=$line-1;isset($source[$n]);++$n) {
        // Its last line is as far in as the first one, or it is the only one.
        $next = $source[$n+1] ?? '';
        $last = str_starts_with($source[$n],str_repeat(' ',$indent).'})') || (preg_match('~^ *(?:test|it|describe)\\(~',$next) && strspn($next,' ')<=$indent) ||
            (str_starts_with(ltrim($next),'});') && strspn($next,' ')<$indent);
        $source[$n] = "\n";
        if ($last) break;
    }
    file_put_contents($path,implode('',$source));
}

/** Blanks the programs of the errors of rustc in their files. @return array<string,string> error by case */
function uncompiled(string $project, string $log): array
{
    preg_match_all('~^(error[^\n]*)\n\s*--> (\S+tests\.rs):(\d+):~m',$log,$errors,PREG_SET_ORDER);
    $broken = [];
    foreach ($errors as [,$error,$path,$line]) {
        $rust = file($path);
        for ($i=(int)$line-1;$i>=0;--$i) if (preg_match('~^// (.+) \(\w+\.php:(\d+)\)$~',$rust[$i],$test)) break;
        if ($i<0) continue;
        for (;$i>=0;--$i) if (preg_match('~^// (tests/\S+\.php)$~',$rust[$i],$file)) break;
        $case = "$file[1]: $test[1]";
        if (isset($broken[$case])) continue;
        $broken[$case] = $error;
        blank("$project/app/$file[1]",(int)$test[2]);
    }
    return $broken;
}

/** @return array{cases:int,differences:list<array>,refused:list<string>,review:array<string,string>,pest:array,rust:array,log:string} */
function compareProject(string $project, array $files=[]): array
{
    if (!is_readable('/proc/self/cmdline') || !function_exists('posix_kill'))
        throw new RuntimeException('Fuzz comparisons require Linux /proc and PHP posix to stop runaway tests.');
    require_once "$project/app/vendor/autoload.php";
    $xml = "$project/pest.xml";
    $report = "$project/report.json";
    foreach ([$xml,$report] as $old) if (is_file($old)) unlink($old);
    $pest = step("$project/app",[PHP_BINARY,'vendor/bin/pest','--log-junit',$xml,...$files]);
    if (!is_file($xml) || !filesize($xml)) throw new RuntimeException("Pest gave no results:\n".substr($pest,-3000));
    $runner = getenv('CARGO_LARAVEL_TEST') ?: 'cargo-laravel-test';
    $expected = pestResults($xml);
    $broken = $stuck = [];
    // One program that does not compile stops the build: take it out and build the others.
    for ($try=0;$try<40;++$try) {
        $log = step($project,[$runner,'laravel-test','suite','test',...$files,'--report',$report],$status,
            static function() use ($project,&$stuck) { $stuck += endless($project); });
        if (is_file($report) || !($found=uncompiled($project,$log))) break;
        $broken += $found;
    }
    return compareResults($project,$expected,$log,$report,$status,$broken,$stuck);
}

/** Compare both inventories even if a failed runner printed no results at all. */
function compareResults(string $project,array $expected,string $log,string $report,int $status,array $broken=[],array $stuck=[]): array
{
    [$found,$refused] = rustResults($log,$report);
    $differences = [];
    $empty = ['status'=>'absent','line'=>null,'message'=>''];
    $run = is_file($report) ? json_decode(file_get_contents($report),true) : null;
    // A suite with failed assertions exits 1. A crash or an incomplete batch is a difference
    // even when all the lines printed up to that point agree with Pest.
    if (!isset($run['success'],$run['completed_batches'],$run['batches'],$run['expected'],$run['failed']) ||
        $status!==($run['success'] ? 0 : 1) || $run['completed_batches']!==$run['batches'] ||
        $run['expected']!==count($found) || (!$run['success'] && !$run['failed'])) {
        $differences[]=['case'=>'runner','kind'=>'incomplete run','pest'=>$empty,
            'rust'=>['status'=>'','line'=>null,'message'=>"exit $status, ".count($found).' results, expected '.($run['expected'] ?? 'unknown').(!$found ? ' '.substr($log,-1200) : '')]];
    }
    // A refused declaration can have many Pest rows. Match its name, never just the file.
    $manifest="$project/translated/manifest.json";
    $rows=is_file($manifest) ? json_decode(file_get_contents($manifest),true,flags:JSON_THROW_ON_ERROR) : [];
    $review=[];
    foreach (array_diff_key($expected,$found,$broken,$stuck) as $case=>$php) {
        [$file,$name]=explode(': ',$case,2);
        foreach ($rows[$file]['review'] ?? [] as $row) {
            if (isset($row['name']) && ($name===$row['name'] || str_starts_with($name,$row['name'].' with data set '))) {
                $review[$case]=$row['reason'];
                continue 2;
            }
        }
        $differences[]=['case'=>$case,'kind'=>'missing result','pest'=>$php,'rust'=>$empty];
    }
    foreach ($broken as $case=>$error) $differences[] = ['case'=>$case,'kind'=>'does not compile','pest'=>$expected[$case] ?? ['status'=>'','line'=>null,'message'=>''],
        'rust'=>['status'=>'','line'=>null,'message'=>$error]];
    foreach ($stuck as $case=>$error) $differences[] = ['case'=>$case,'kind'=>'does not end','pest'=>$expected[$case] ?? ['status'=>'','line'=>null,'message'=>''],
        'rust'=>['status'=>'','line'=>null,'message'=>$error]];
    foreach ($found as $case=>$rust) {
        $php = $expected[$case] ?? $empty;
        // A callback's call site can be many lines after its declaration.
        // Prefer the native matcher's own line for assertion failures.
        if (str_starts_with($rust['message'],'ServiceException at ') &&
            str_ends_with($rust['message'],'(PHPUnit\Framework\ExpectationFailedException)') &&
            preg_match('~ - (?:not )?to\w+ at PHP line (\d+)\b~',$rust['message'],$at))
            $rust['line']=$found[$case]['line']=(int)$at[1];
        $kind = match (true) {
            $rust['status']==='fail' && preg_match('~\bStopped\b|no application is running|service failed|(?:invalid|incomplete) response|broken pipe|unexpected eof|connection reset|failed to fill whole buffer|transport error~i',$rust['message'])===1 => 'runner error',
            $php['status']==='risky' => $rust['status']==='fail' ? null : 'risky in Pest, '.$rust['status'].' translated',
            $php['status']!==$rust['status'] => $php['status']==='fail' && $rust['status']==='pass' ? 'FALSE PASS' : "$php[status] in Pest, $rust[status] translated",
            $php['status']==='fail' && preg_match('~^ServiceException .+ \(([^()]+)\)$~s',$rust['message'],$exception) &&
                // Pest specializes InvalidArgumentException for an invalid expectation subject.
                !($exception[1]==='InvalidArgumentException' && str_starts_with($php['message'],'Pest\Exceptions\InvalidExpectationValue:')) &&
                !str_starts_with($php['message'],$exception[1].':') => 'another exception',
            $php['status']==='fail' && anotherAssertion($php['message'],$rust['message']) => 'another assertion',
            $php['status']==='fail' && $php['line'] && $php['line']!==$rust['line'] && !($rust['line'] &&
                within("$project/app/".strstr($case,': ',true),$php['line'],$rust['line'])) => 'another line',
            default => null,
        };
        if ($kind) $differences[] = ['case'=>$case,'kind'=>$kind,'pest'=>$php,'rust'=>$rust];
    }
    usort($differences,static fn($a,$b)=>($b['kind']==='FALSE PASS') <=> ($a['kind']==='FALSE PASS') ?: strcmp($a['kind'],$b['kind']));
    return ['cases'=>count(array_intersect_key($found,$expected)),'review'=>$review,'differences'=>$differences,'refused'=>$refused,'pest'=>$expected,'rust'=>$found,'log'=>$log];
}

if (realpath($argv[0])===__FILE__) {
    $project = realpath($argv[1]);
    $result = compareProject($project,array_values(array_filter(array_slice($argv,2),static fn($a)=>!str_starts_with($a,'--'))));
    foreach ($result['differences'] as ['case'=>$case,'kind'=>$kind,'pest'=>$pest,'rust'=>$rust]) {
        echo "$kind: $case\n    Pest: ",$pest['line'] ?? '-',' ',substr(strtr($pest['message'],"\n",' '),0,200),
            "\n    Rust: ",$rust['line'] ?? '-',' ',substr($rust['message'],0,300),"\n";
    }
    foreach ($result['review'] as $name=>$reason) echo "REFUSED $name: $reason\n";
    $reasons = [];
    foreach ($result['refused'] as $row) {
        if (!preg_match('~^(tests/\S+?):(\d+): (?:line (\d+) )?(.*)~',$row,$m)) continue;
        $reasons[$m[4]] = ($reasons[$m[4]] ?? 0)+1;
        if (in_array('--refused',$argv,true)) {
            $source = file("$project/app/$m[1]");
            echo "REFUSED $m[4]: ",trim($source[(int)($m[3] ?: $m[2])-1] ?? ''),"\n";
        }
    }
    arsort($reasons);
    $status = array_count_values(array_column($result['rust'],'status'));
    ksort($status);
    echo $result['cases'],' cases compared (',json_encode($status),'), ',count($result['differences']),' different, ',
        count($result['refused'])," programs refused\n";
    echo count($result['review']), " Pest cases in review\n";
    foreach (array_slice($reasons,0,25) as $reason=>$count) echo "  refused $count: $reason\n";
    exit($result['differences'] ? 1 : 0);
}
