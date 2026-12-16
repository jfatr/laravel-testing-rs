<?php
declare(strict_types=1);

function check(bool $value,string $message) { if (!$value) throw new RuntimeException($message); }
$dir=sys_get_temp_dir().'/pest-browser-'.bin2hex(random_bytes(6));
mkdir($dir,0700);
try {
require_once __DIR__.'/browser-audit.php';
require_once __DIR__.'/../junit.php';
$xml=$dir.'/pest.xml';

$helperSample=<<<'SOURCE'
<?php
it('uses a shared extension', function () {
    $screen=visit('/');
    $flag=$screen->script('true');
    expect(panelRecord($flag))->toBeRemoved();
    expect(panelRecord(false))->not->toBeRemoved();
});
SOURCE;
$helperSource=file_get_contents(__DIR__.'/../fixtures/BrowserHelpers.php');
file_put_contents("$dir/Shared.php",$helperSource."\nthrow new RuntimeException('must not execute');");
putenv("LARAVEL_TEST_BROWSER_HELPERS=$dir/Shared.php");
try {
    $inputs=browserPageInputs();
    [$compiled,$generated]=translatePest($helperSample,null,$inputs);
    check(!$compiled['review'] && $compiled['cases'][0]['assertions']===2 &&
        translatePest($helperSample,null,$inputs)===[$compiled,$generated],'shared browser expectations and independent compilation');
    check(browserSourceHashes(browserPageSources())===$compiled['page_sources'],'shared helper digest');
    file_put_contents("$dir/Shared.php",str_replace('toBeTrue(', 'toBeFalse(', $helperSource));
    try {
        pestResults($compiled,$xml,$dir);
        throw new RuntimeException('accepted changed expectation');
    } catch (RuntimeException $error) {
        check($error->getMessage()==='Page object source changed','stale browser expectation detection');
    }
} finally {
    putenv('LARAVEL_TEST_BROWSER_HELPERS');
}
[$missing,$empty]=translatePest($helperSample);
check($missing['review']===1 && $empty==='','browser extension must be explicitly provided');

$panel=file_get_contents(__DIR__.'/../fixtures/BrowserPanel.php');
$operations=file_get_contents(__DIR__.'/../fixtures/BrowserOperations.php');
$pages=[new BrowserPages([$panel]),[hash('sha256',$panel)]];
[$report,$rust]=translatePest($operations,null,$pages);
check(!$report['review'] && $report['generated_declarations']===3 &&
    str_contains($rust,'browser wait failed at PHP line') && str_contains($rust,'browser_script(') && str_contains($rust,'press_sequentially') &&
    str_contains($rust,'page_errors()') && str_contains($rust,'browser_capture('),'browser operation fixture');
foreach ([
    str_replace("return trim(\$this->titleOf('#description'));","return trim(unknownText());",$panel),
    str_replace('if (!$on)', 'if (!$otherSwitch)', $panel),
    str_replace("=> \$h !== ''","=> \$h === ''",$panel),
    str_replace('preg_quote($label, \'/\')','preg_quote($label, delimiter())',$panel),
    str_replace('$this->ready($selector);','$this->clickControl($selector);',$panel),
] as $mutant) {
    [$failed,$code]=translatePest($operations,null,[new BrowserPages([$mutant]),[]]);
    check($failed['review']===1 && !str_contains($code,'fn pest_3_reuses_live_arguments'),
        'reject dynamic regex delimiters and unexpected actions before text reads');
}
$mutant=str_replace("'Still visible '.\$selector","logAccess()",$panel);
[$failed,$code]=translatePest($operations,null,[new BrowserPages([$mutant]),[]]);
check($failed['review']===1 && !str_contains($code,'fn pest_3_reuses_live_arguments'),
    'reject side effects in the final visibility exception');
$fallback=str_replace("return '/start';","return '/exception';",$panel);
$fallback=str_replace("? '/start' : \$path","? '/empty' : \$path",$fallback);
[$result,$routes]=translatePest($operations,null,[new BrowserPages([$fallback]),[]]);
check(!$result['review'] && str_contains($routes,'Ok("")=>"/empty"') &&
    str_contains($routes,'Err(_)=>"/exception"') && str_contains($routes,'path=="/start" || path.starts_with("/loading/")'),
    'preserve distinct error and empty pathname fallbacks');
foreach ([
    str_replace('if (!$present)', 'if (!$different)', $panel),
    str_replace('$this->page->click($close);', 'unknown(); $this->page->click($close);', $panel),
    str_replace('!==$before','===$before',$panel),
    str_replace('!==$before','!==$other',$panel),
    str_replace('return $this->waitForChange($unchanged,0.06);','return $this->waitForChange("fake",0.06);',$panel),
    str_replace("return '/start';", "return unknown();", $panel),
    str_replace("str_starts_with(\$route,", "str_starts_with(\$other,", $panel),
    str_replace("window.location.pathname", "window.location.href", $panel),
    str_replace("catch (\\Throwable)", "catch (\\RuntimeException)", $panel),
] as $mutant) {
    [$failed,$code]=translatePest($operations,null,[new BrowserPages([$mutant]),[]]);
    check($failed['review']===1 && !str_contains($code,'fn pest_3_reuses_live_arguments'),
        'reject unrelated pathname predicates');
}
[$dataset,$generated]=translatePest(<<<'SOURCE'
<?php
test('dataset panel',function(string $selector) {
    $screen=visit('/');
    $panel=new \Tests\Pages\BrowserPanel($screen);
    $panel->clickControl($selector);
    expect($panel->occurrences(selector: $selector))->toBe(1);
})->with([['#live-button']]);
SOURCE,null,$pages);
check(!$dataset['review'] && substr_count($generated,'#live-button')>=3,'dataset arguments in page actions and trait reads');
foreach ([
    '$p->screenshot(filename: "../outside")',
    '$p->screenshot(filename: "one", filename: "two")',
    '$p->screenshotElement()',
    '$p->resize(0, 10)',
    '$p->typeSlowly("#field", "a", -10)',
    '$p->script("true")->assertSee("bad")',
    '$p->script("true", "extra")',
    '$p->page()->locator("#field")->click(["unknown"=>true])',
    '$p->page()->unstrict(fn () => unexpected())',
    '$p->assertAttribute("#one", "class")',
    '$p->assertNoJavaScriptErrors(1)',
    '$p->assertQueryStringHas()',
    '$p->press("#field", unknown())',
    '$p->attach("#file", $unknown)',
    '$p->waitForEvent("unknown")',
    '$this->waitForBrowserText($other,"needle")',
    '$this->waitForBrowserText($p,"needle",-1)',
    '$p->select("#one", ["key"=>"value"])',
    '$p->keys("#one", [...$keys])',
    '$p->page()->goto("https://example.test/")',
] as $operation) {
    [$failed,$code]=translatePest('<?php test("bad",function(){ $p=visit("/"); $p->assertSee("start"); '.$operation.'; });');
    check($failed['review']===1 && $code==='', 'atomic browser rejection '.$operation);
}
foreach ([
    str_replace('if ($this->tryChoose($label,exact:true,seconds:0.1))',
        'if ($this->maybeVisible($label))',$panel),
    str_replace('if ($remaining===0) return;', 'if ($remaining===1) return;', $panel),
    str_replace('if ($seen===$expected)', 'if ($different===$expected)', $panel),
    str_replace('if (str_contains($text,$expected))', 'if (str_contains($expected,$text))', $panel),
    str_replace('if ($this->visibleNow(\'#menu\')) {', 'if ($this->visibleNow(\'#other\')) {', $panel),
    str_replace('return self::LABEL;', 'logAccess(); return self::LABEL;', $panel),
    str_replace('foreach ($labels as $label) {','foreach ($labels as $label) { recordVisit();',$panel),
    str_replace('array_map(trim(...)','array_map(strtoupper(...)',$panel),
    str_replace('if ($this->visibleNow($selector)) return true;', 'if ($this->visibleNow($selector)) return false;', $panel),
    str_replace('if ($found) return true;', 'if ($found) return false;', $panel),
    str_replace('$i=0;$i<$attempts','$i=1;$i<$attempts',$panel),
    str_replace('if ($option!==null)', 'if ($option===null)', $panel),
    str_replace('&& !$this->visibleNow($other)', '|| !$this->visibleNow($other)', $panel),
    str_replace('return $this->ready($first);', 'return $this->unknown($first);', $panel),
    str_replace('$i<=$attempts','$i<$attempts',$panel),
    str_replace('$matches[2]','$matches[1]',$panel),
    str_replace('if ($value!==null && $value!==false)', 'if ($value)', $panel),
    str_replace('return (string) $driver->unstrict', 'unknown(); return (string) $driver->unstrict', $panel),
    str_replace('->click([\'force\'=>true])','->click([\'force\'=>false])',$panel),
] as $mutant) {
    [$failed,$code]=translatePest($operations,null,[new BrowserPages([$mutant]),[]]);
    $shared=str_contains($mutant,"->click(['force'=>false])") || str_contains($mutant,'array_map(strtoupper(...)') || str_contains($mutant,'|| !$this->visibleNow($other)') || str_contains($mutant,'return $this->unknown($first)') ||
        str_contains($mutant,'unknown(); return (string) $driver->unstrict');
    check($failed['review']===($shared ? 2 : 1) && !str_contains($code,'fn pest_1_browser_operations') &&
        str_contains($code,'fn pest_3_reuses_live_arguments')!==$shared,'preserve unsupported Page Object logic');
}
foreach ([
    'visit("/"); Feature::define(Flag::class, fn (): bool => true);',
    'Feature::define(Flag::class, fn (): bool => dynamicValue()); visit("/");',
    'Feature::define(Flag::class, fn ($user): bool => true); visit("/");',
] as $body) {
    [$failed,$code]=translatePest('<?php use Laravel\Pennant\Feature; use App\Flag; test("bad",function(){ '.$body.' });');
    check($failed['review']===1 && $code==='', 'reject late or nonconstant feature resolver');
}
$routeSource='<?php test("route", function(){ visit($this->frontendUrl(RoutePage::PATH))->assertSee("Hi"); });';
[$routes]=translatePest($routeSource,null,[new BrowserPages(["<?php class RoutePage { public const PATH='/route'; }"]),[]]);
check(($routes['cases'][0]['frontend_routes'] ?? null)===['/route'],'record static frontend routes for warmup');
foreach (["private const PATH='/route';","public const PATH='//example.test';","public const PATH='https://example.test/';"] as $member) {
    [$failed,$code]=translatePest($routeSource,null,[new BrowserPages(["<?php class RoutePage { $member }"]),[]]);
    check($failed['review']===1 && $code==='','reject non-public or external frontend paths');
}
$numbers=file_get_contents(__DIR__.'/../fixtures/BrowserEnumTest.php');
[$withChecks]=translatePest($numbers,null,[new BrowserPages([$panel]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
check(!$withChecks['review'] && $withChecks['cases'][4]['assertions']===4,'count embedded page expectations once');
foreach ([
    str_replace("sprintf('-%d'", "sprintf('-%s'", $panel),
    str_replace('private string $activeSelector', 'public string $activeSelector', $panel),
    str_replace('$this->missingRowDetail()', '$this->missingRowDetail(unexpected())', $panel),
    str_replace('public static function item(', 'private static function item(', $panel),
    str_replace('parent::checkLast($count)', 'parent::checkLast(unexpected())', $panel),
    str_replace('if ($shown !== $expected)', 'if ($shown === $expected)', $panel),
    str_replace("'Unexpected title '.\$shown", "unexpected()", $panel),
    str_replace('static::PREFIX', 'static::UNKNOWN_PREFIX', $panel),
    str_replace("protected const PREFIX='#item'", "private const PREFIX='#item'", $panel),
    str_replace('return $this->occurrences(\'.card\');', 'return $this->titleOf(\'.card\');', $panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_1_uses_a_page_enum'),
        'reject invalid late-bound selectors or non-count reads after tab setup');
}
foreach ([
    str_replace('BrowserPanel $view', 'AbstractOther $view',$helperSource),
    str_replace('$screen->script', '$page->script',$helperSource),
    str_replace('$tab->wait', '$screen->wait',$helperSource),
    str_replace('microtime(true)<$deadline','microtime(true)>$deadline',$helperSource),
    str_replace('$tab->wait(0.02)', '$tab->wait(0)',$helperSource),
] as $mutant) {
    file_put_contents("$dir/BrowserMutant.php",$mutant);
    [$failed]=translatePest($numbers,null,[new BrowserPages([$panel]),[],new PestCompiler(["$dir/BrowserMutant.php"])]);
    check($failed['review']===1,'reject incorrect page types, implicit caller captures and malformed helper polls');
}
unlink("$dir/BrowserMutant.php");
foreach ([
    str_replace('private readonly string $branch', 'private string $branch', $panel),
    str_replace('parent::__construct($page);', 'parent::__construct($other);', $panel),
    str_replace('parent::__construct($page);', 'unknown(); parent::__construct($page);', $panel),
] as $mutant) {
    [$failed]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1,'reject mutable, misdirected or side-effecting constructors');
}
foreach ([
    str_replace('return $reason;', 'return $selector;', $panel),
    str_replace('if ($this->visibleNow($selector)) return $reason;', 'if ($this->otherProbe($selector)) return $reason;', $panel),
    str_replace("return 'Loading';", 'return unknown();', $panel),
] as $mutant) {
    [$failed]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1,'reject unexpected message lookup and diagnostic side effects');
}
foreach ([
    str_replace('if ($enabled) throw', 'if (!$enabled) throw', $panel),
    str_replace('if ($this->readField($selector) !== \'\')', 'if ($this->readField($selector) !== unexpected())', $panel),
    str_replace('$this->maybeVisible($selector,0.12)', '$this->maybeVisible($selector,-1)', $panel),
    str_replace('if ($value===null)', 'if (!$value)', $panel),
    str_replace("'/[^\\d-]/u'", "'/[^0-9]/u'", $panel),
    str_replace('return (int)$digits;', 'return (int)$raw;', $panel),
    str_replace('$this->ready($selector);'.PHP_EOL.'        $driver=', '$this->unknown($selector);'.PHP_EOL.'        $driver=', $panel),
] as $index=>$mutant) {
    [$failed]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1,'reject changed read guards, filters or unknown waits '.($index+1).' ('.$failed['review'].')');
}
foreach ([
    str_replace('foreach ($selectors as $selector)', 'foreach ($selectors as &$selector)', $panel),
    str_replace('foreach ($selectors as $selector)', 'foreach ($selectors as $name)', $panel),
    str_replace('$this->page->click(\'#reveal\')', '$this->other->click(\'#reveal\')', $panel),
] as $mutant) {
    [$failed]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1,'reject aliased loop variables or unrelated conditional receivers');
}
foreach ([
    str_replace('return $this->visibleNow(self::statusQuery($label));','return $this->unknownStatus($label);',$panel),
    str_replace("script('document.body.innerText')","script('mutate()')",$panel),
    str_replace("filename:'missing-status'", "filename:'../unsafe'", $panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_8_uses_a_bound'),
        'reject changes to delegated visibility or timeout diagnostics');
}
foreach ([
    str_replace('<0.005','<0.05',$panel),
    str_replace('catch (RuntimeException) {}','catch (RuntimeException) { recordFailure(); }',$panel),
    str_replace('$decimales===2','$decimales===3',$panel),
    str_replace('self::toAmount((string)$raw)','self::toAmount("999")',$panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    $both=str_contains($mutant,'$decimales===3');
    check($failed['review']===($both ? 2 : 1) && !str_contains($code,'fn pest_7_polls_the_displayed') &&
        str_contains($code,'fn pest_17_compares_live')!==$both,
        'reject changes to amount normalization, input or tolerance');
}
foreach ([
    str_replace('$status===PanelStatus::Issued;', '$status===Unknown::Issued;', $panel),
    str_replace("'Details required'", 'recordDetails()', $panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_6_waits_for_visibility'),
        'reject unrelated enum cases and dynamic argument diagnostics');
}
foreach ([
    str_replace('!is_numeric($number)','is_numeric($number)',$panel),
    str_replace("['.',',']","[',','.']",$panel),
    str_replace('$capture[1]','$capture[0]',$panel),
    str_replace('return (float)$number;', 'recordRead(); return (float)$number;', $panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_2_reads_decimal'),'preserve numeric validation');
}
foreach ([
    str_replace("if (\$alert!=='')", "if (\$alert)",$panel),
    str_replace('return $alert;', 'return $deadline;',$panel),
    str_replace('PendingJobs::advance();','PendingJobs::advance(1);',$panel),
    str_replace('PendingJobs::advance();','PendingJobs::advance(); unknown();',$panel),
    str_replace('PendingJobs::advance();','\App\Jobs::advance();',$panel),
    str_replace('return $check();','return $check(1);',$panel),
    str_replace('use ($check)','use (&$check)',$panel),
    str_replace('},$description,$budget);','},$description,0.01);',$panel),
    str_replace('parent::waitForBackend(', 'parent::other(', $panel),
    str_replace("filename:'missing-label'", "filename:'../invalid'",$panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_4_runs_fixture_steps'),
        'reject changes to the observed value, fixture step or screenshot');
}
foreach ([
    str_replace('explode("\n",$joined)','explode("\n",$unknown)',$panel),
    str_replace('implode(\', \', $this->entries())','unknown()',$panel),
    str_replace("return \$joined==='' ? []", "return \$joined==='' ? ['']",$panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_5_runs_page_expectations'),
        'reject changes to list reads and expectation diagnostics');
}
$paused= <<<'SOURCE'
<?php
const PAUSED = 'Pending';
$reason = 'not '.'available';
test('disabled',function(){ unsupported(); })->skip(PAUSED);
test('paused',function(){ unsupported(); })->skip($reason);
todo('future');
test('active',function(){ visit('/')->assertSee('OK'); });
SOURCE;
[$report,$code]=translatePest($paused,preserveInactive:true);
check(!$report['review'] && $report['generated_declarations']===1 &&
    array_column($report['inactive'],'reason')===['Pending','not available',''] &&
    substr_count($code,'#[ignore = ')===3 && !str_contains($code,'unsupported()'),'browser inactive declarations');
[$report]=translatePest($paused);
check($report['review']===3 && !isset($report['inactive']),'default browser inactive review');
[$report]=translatePest('<?php test("dynamic",function(){visit("/");})->skip(fn () => true);',preserveInactive:true);
check($report['review']===1 && !isset($report['inactive']),'dynamic browser skip requires review');
$unbound=str_replace('$panel->selectRow($row)->assertSelectedRow();',
    '$panel->selectRow($row); $panel->assertSelectedRow();',$numbers);
[$failed]=translatePest($unbound,null,[new BrowserPages([$panel]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
check($failed['review']===1,'mutable page properties must stay in the same fluent chain');
foreach ([
    str_replace('foreach ($labels as $label)', 'foreach ($labels as &$label)', $panel),
    str_replace('$this->hasGroup()', '$this->hasGroup(unknown())', $panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/../fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_22_waits_for_one'),'reject non-literal visibility loops');
}
$oldRoleSource=getenv('LARAVEL_TEST_BROWSER_ROLES');
$oldRoleMode=getenv('LARAVEL_TEST_ROLE_MODELS');
putenv('LARAVEL_TEST_BROWSER_ROLES='.__DIR__.'/../fixtures/browser_roles.rs');
putenv('LARAVEL_TEST_ROLE_MODELS=before');
$diskSource=<<<'SOURCE'
<?php
use Illuminate\Support\Facades\Storage;
test('direct report',function(){
    $screen=visit($this->frontendSignInEntrypoint());
    $owner=$this->browsingAsCompanyUser($screen);
    $screen->click('#report');
    Storage::fake('s3');
    $this->actingAs($owner)->get('/report')->assertRedirect();
    expect(Storage::disk('s3')->allFiles())->not->toBeEmpty();
    $this->parkBrowserPage($screen);
});
SOURCE;
[$report,$code]=translatePest($diskSource);
check(!$report['review'] && str_contains($code,'Storage::fake') &&
    !str_contains($code,'browser_fake_plan('),'keep the late report disk in the direct Laravel request');
foreach (['$screen->click("#other");','expect($screen->text("#status"))->toBe("ok");'] as $late) {
    [$failed,$code]=translatePest(str_replace('$this->parkBrowserPage($screen);',$late,$diskSource));
    check($failed['review']===1 && $code==='','reject a later browser action after a local report fake');
}
$staffSource=<<<'SOURCE'
<?php
use App\Enums\Permission\PlatformRoleEnum;
test('staff fixture',function(){
    $screen=visit($this->frontendSignInEntrypoint());
    $this->browsingAsPlatformStaff($screen,PlatformRoleEnum::COMMERCIAL,'member@example.test');
    $screen->navigate($this->platformFrontendUrl('/desk'))->assertDontSee('Team');
});
SOURCE;
[$report,$code]=translatePest($staffSource);
check(!$report['review'] && ($report['cases'][0]['platform_host'] ?? false) &&
    str_contains($code,'browserPlatformModel') && str_contains($code,'/desk'),'provision an isolated platform role');
foreach (['PlatformRoleEnum::OTHER','dynamicRole()','OtherEnum::COMMERCIAL'] as $invalid) {
    [$failed,$code]=translatePest(str_replace('PlatformRoleEnum::COMMERCIAL',$invalid,$staffSource));
    check($failed['review']===1 && $code==='','reject unknown platform fixtures');
}
putenv('LARAVEL_TEST_BROWSER_ROLES'.($oldRoleSource===false ? '' : '='.$oldRoleSource));
putenv('LARAVEL_TEST_ROLE_MODELS'.($oldRoleMode===false ? '' : '='.$oldRoleMode));
$inventory=new BrowserInventory();
(new PhpParser\NodeTraverser($inventory))->traverse($parser->parse(<<<'SOURCE'
<?php
test('scan',function(){
    $screen=visit('/');
    $this->browsingAsAdmin(page:$screen);
    $screen->notSupported('private-value');
    $screen->script('true');
    $screen->resize(0,0);
    $screen->screenshot(filename:'private-value');
});
SOURCE));
check(array_column($inventory->rows,'status')===['project','review','emitted','needs_context','emitted'] &&
    !str_contains(json_encode($inventory->rows),'private-value'),'independent browser audit');
echo "Verified browser operations, atomic rejection and inventory after unknown calls\n";

} finally {
    foreach (glob("$dir/*") as $item) if (is_file($item)) unlink($item);
    rmdir($dir);
}
