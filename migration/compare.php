<?php
declare(strict_types=1);
// Only run trusted Pest files in explicitly selected projects.
if($argc!==5) {fwrite(STDERR,"compare PEST_ROOT SOURCE SUITE NEW_REPORT.json\n"); exit(1);}
[, $root, $source,$suite,$output]=$argv;
$root=realpath($root);
$source=realpath($source);
if(!$root || !$source || !str_starts_with($source,$root.'/') || !preg_match('/^[a-zA-Z0-9_]+$/D',$suite) || file_exists($output)) exit(1);
$manifest=json_decode(file_get_contents("tests/$suite.rs.json"),true,flags:JSON_THROW_ON_ERROR);
if ($manifest['sha256']!==hash_file('sha256',$source)) throw new RuntimeException("Changed PHP source");
function execute(array $args,string $dir):array {
    $out=tmpfile();
    $proc=proc_open($args,[0=>['file','/dev/null','r'],1=>$out,2=>$out],$pipes,$dir);
    $code=proc_close($proc);
    rewind($out); $text=stream_get_contents($out);fclose($out);
    return [$code,$text];
}
putenv('APP_ENV=testing');putenv('BENCH_COPIES=1');
require __DIR__.'/junit.php';
$work = sys_get_temp_dir().'/pest-compare-'.bin2hex(random_bytes(12));
if (!mkdir($work, 0700)) throw new RuntimeException('Cannot create report directory');
try {
    $binary = getenv('PEST_BIN') ?: 'vendor/bin/pest';
    [$pest, $log] = execute([PHP_BINARY, $binary, substr($source,strlen($root)+1),
        '--colors=never', '--fail-on-empty-test-suite', '--log-junit', "$work/pest.xml"], $root);
    $results = pestResults($manifest, "$work/pest.xml", $root);
    $isolated = array_column($manifest['cases'],'backend') || getenv('PEST_COMPARE_PHP_MODE')==='isolated';
    $server = $isolated ? ['--php-mode','isolated'] : ['--server','octane'];
    [$code, $text] = execute(['cargo', 'laravel-test', '--suite', $suite, ...$server,
        '--backend', 'both', '--workers', '2', '--report', "$work/run.json"], getcwd());
    if (!is_file("$work/run.json")) throw new RuntimeException('The run left no report: '.trim(substr($text,-1200)));
    $run = json_decode(file_get_contents("$work/run.json"), true, flags: JSON_THROW_ON_ERROR);
    $passed = array_fill_keys($run['runs'][0]['passed_names'], true);
    $success = $manifest['review'] === 0 && !$pest && !$code && $run['success'] === true;
    $cases = $expected = [];
    foreach ($manifest['cases'] as $entry) {
        if ($entry['status'] !== 'generated') { $cases[] = $entry; $success = false; continue; }
        $id = $entry['rust'];
        $entry['pest'] = $results[$id] ? 'passed' : 'failed';
        $ok = $results[$id];
        foreach (isset($entry['backend']) ? [$entry['backend']] : ['php','rust'] as $side) {
            $name = $id.'::'.$side;
            $expected[] = $name;
            $entry['backends'][$side] = isset($passed[$name]) ? 'passed' : 'failed_or_missing';
            $ok = $ok && isset($passed[$name]);
        }
        $entry['status'] = $ok ? 'matched' : 'discrepancy';
        $success = $success && $ok;
        $cases[] = $entry;
        echo $id.' '.$entry['status']."\n";
    }
    sort($expected);
    sort($run['candidates']);
    $success = $success && $expected === $run['candidates'];
    if (!$success) fwrite(STDERR, substr($log,-700).substr($text,-1200));
    $json = json_encode(['source_hash'=>$manifest['sha256'],'success'=>$success,'cases'=>$cases],JSON_PRETTY_PRINT|JSON_THROW_ON_ERROR)."\n";
    if (file_put_contents($output, $json) !== strlen($json)) throw new RuntimeException('Cannot save report');
} finally {
    foreach (glob("$work/*") as $file) unlink($file);
    rmdir($work);
}
exit($success ? 0 : 1);
