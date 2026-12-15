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
$success=$manifest['review']===0;
$cases=[];
foreach($manifest['cases'] as $entry){
    if($entry['status']!=='generated') {$cases[]=$entry;continue;}
    $id=$entry['rust'];$name=$entry['source'];
    if(!preg_match('/^pest_[0-9]+_[a-z0-9_]*$/D',$id))throw new RuntimeException('Invalid case id');
    [$pest,$log]=execute([PHP_BINARY,'vendor/bin/pest',substr($source,strlen($root)+1),'--colors=never','--fail-on-empty-test-suite','--filter=/'.preg_quote($name,'/').'/u'],$root);
    $pestOk=$pest===0 && preg_match('/Tests:\s+1 passed\s*\(/',$log);
    $entry['pest']=$pestOk?'passed':'failed_or_ambiguous';
    [$code,$text]=execute(['cargo','laravel-test','--suite',$suite,'--server','octane','--backend','both','--filter',$id,'--workers','2'],getcwd());
    foreach(['php','rust'] as $side){
        $entry['backends'][$side]=str_contains($text,"test $id::$side ... ok")?'passed':'failed_or_missing';
    }
    $ok=$pestOk && !$code && $entry['backends']['php']==='passed' && $entry['backends']['rust']==='passed';
    $entry['status']=$ok?'matched':'discrepancy';
    $cases[]=$entry;
    $success=$success && $ok;
    echo $id.' '.$entry['status']."\n";
    if(!$ok) fwrite(STDERR,substr($log,-700).substr($text,-1200));
}
file_put_contents($output,json_encode(['source_hash'=>$manifest['sha256'],'success'=>$success,'cases'=>$cases],JSON_PRETTY_PRINT|JSON_THROW_ON_ERROR)."\n");
exit($success?0:1);
