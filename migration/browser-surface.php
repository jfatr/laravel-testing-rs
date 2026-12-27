<?php
declare(strict_types=1);

// Compile one example per positional argument count for every public
// Webpage method in the installed plugin. This checks translation, not DOM
// semantics. Keep interactive helpers visible and out of unattended runs.
require_once __DIR__.'/../baseline/vendor/autoload.php';
require_once __DIR__.'/migrate.php';

$interactive=['dd','debug','shell','tinker','waitForKey'];
$arguments=[
    'selector'=>'"#field"', 'field'=>'"#field"', 'button'=>'"Save"', 'text'=>'"Save"',
    'key'=>'"Shift"', 'keys'=>'"Enter"', 'value'=>'"blue"', 'option'=>'"blue"',
    'url'=>'"/orders"', 'path'=>'"/orders"', 'state'=>'"load"', 'title'=>'"Home"',
    'seconds'=>'0.1', 'delay'=>'10', 'width'=>'800', 'height'=>'600', 'level'=>'2',
    'code'=>'"main"', 'content'=>'"document.title"', 'expression'=>'"true"',
    'expected'=>'1', 'attribute'=>'"label"', 'link'=>'"About"', 'route'=>'"orders"',
    'parameters'=>'["id"=>3]', 'name'=>'"sort"', 'scheme'=>'"http"', 'host'=>'"localhost"',
    'port'=>'"8000"', 'fragment'=>'"section"', 'from'=>'"#item"', 'to'=>'"#basket"',
    'filename'=>'"photo"', 'fullPage'=>'false', 'openDiff'=>'false', 'options'=>'[]',
    'callback'=>'fn($tab)=>$tab->click("#field")',
];
$surface=[];
$failed=0;
foreach ((new ReflectionClass(Pest\Browser\Api\Webpage::class))->getMethods(ReflectionMethod::IS_PUBLIC) as $method) {
    if ($method->isConstructor()) continue;
    $name=$method->name;
    $args=[];
    foreach ($method->getParameters() as $parameter) {
        $args[]=$arguments[$parameter->name] ?? throw new RuntimeException("Missing probe for $name($parameter->name)");
    }
    if ($name==='attach') $args[1]='"tests/fixtures/example.txt"';
    if ($name==='assertScript') $args[1]='true';
    $arities=range($method->getNumberOfRequiredParameters(),count($args));
    foreach ($arities as $length) {
        $manual=in_array($name,$interactive,true) || ($name==='wait' && $length===0);
        $call='$screen->'.$name.'('.implode(',',array_slice($args,0,$length)).')';
        $body=in_array($name,['content','url','script','value','text','attribute'],true)
            ? 'expect('.$call.')->toBe("example");' : $call.';';
        if (!str_starts_with($name,'assert') && !str_starts_with($body,'expect(')) $body.='$screen->assertPathIs("/");';
        [$report,$rust]=translatePest('<?php test("probe",function(){ $screen = visit("/"); '.$body.' });');
        $translated=!$report['review'] && $rust!=='' && $report['generated_declarations']===1;
        $status=$translated ? 'translated' : ($manual ? 'interactive' : 'review');
        $surface[$name][$length]=$status;
        if ($translated===$manual) {
            fwrite(STDERR,$call.' '.($report['cases'][0]['reason'] ?? 'unexpected interactive translation')."\n");
            $failed++;
        }
    }
}
ksort($surface);
$translated=count(array_filter($surface,fn($calls)=>in_array('translated',$calls,true)));
echo json_encode(['methods'=>count($surface),'translated'=>$translated,'interactive'=>$interactive,
    'probes'=>array_sum(array_map('count',$surface)),'unexpected'=>$failed,'results'=>$surface],JSON_THROW_ON_ERROR)."\n";
exit((int)($failed!==0));
