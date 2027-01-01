<?php
declare(strict_types=1);

require_once __DIR__.'/browser-audit.php';

$chainedSource=<<<'SOURCE'
<?php
it('checks two labels', function () {
    $screen=visit('/');
    expect($screen->text('button'))->toContain('Save')
        ->and($screen->text('label'))
        ->not->toContain('Draft');
});
SOURCE;
[$report,$code]=translatePest($chainedSource);
check(!$report['review'] && str_contains($code,'toContain at PHP line 4') &&
    str_contains($code,'toContain at PHP line 6'),'report the actual failing method in a multiline expectation');

$helperSample=<<<'SOURCE'
<?php
it('uses a shared extension', function () {
    $screen=visit('/');
    $flag=$screen->script('true');
    expect(panelRecord($flag))->toBeRemoved();
    expect(panelRecord(false))->not->toBeRemoved();
});
SOURCE;
$helperSource=file_get_contents(__DIR__.'/fixtures/BrowserHelpers.php');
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

$panel=file_get_contents(__DIR__.'/fixtures/BrowserPanel.php');
$operations=file_get_contents(__DIR__.'/fixtures/BrowserOperations.php');
$pages=[new BrowserPages([$panel]),[hash('sha256',$panel)]];
[$report,$rust]=translatePest($operations,null,$pages);
check(!$report['review'] && $report['generated_declarations']===8 &&
    str_contains($rust,'browser wait failed at PHP line') && str_contains($rust,'browser_script(') && str_contains($rust,'press_sequentially') &&
    str_contains($rust,'first_document_signals(') && str_contains($rust,'browser_capture('),'browser operation fixture');
[$timed,$probes]=translatePest(<<<'SOURCE'
<?php
it('samples alternatives and requires confirmed disappearance',function(){
    $screen=visit('/');
    $panel=new \Tests\Pages\BrowserPanel($screen);
    $panel->awaitAnyGroup()->awaitClosed(2.0)->waitForLines(1,10.0);
    expect($panel->maybeVisible('#toast',2.0))->toBeFalse();
});
SOURCE,null,$pages);
check(!$timed['review'] && !str_contains($probes,'browser.first_visible(') &&
    str_contains($probes,'unwrap_or(false) || browser.sample_visible(') &&
    str_contains($probes,'!browser.sample_visible(&page, "#popup").await.expect("checking visibility").unwrap_or(true)') &&
    str_contains($probes,'browser.sample_count(&page, ".label")') &&
    str_contains($probes,'from_millis(10000)'), 'pending reads cannot satisfy negative or zero-count waits');
$nextPanel=$panel.<<<'SOURCE'
final class NextPanel extends BrowserPanel {
    public function advance(): static {
        $until=microtime(true)+2.0;
        while (microtime(true)<$until && $this->visibleNow('#next')) {
            $this->page->click('#next');
            $this->page->wait(0.1);
        }
        return $this;
    }
}
SOURCE;
[$soft,$loop]=translatePest(<<<'SOURCE'
<?php
it('clicks only while the next button is visible',function(){
    $screen=visit('/');
    $panel=new \Tests\Pages\NextPanel($screen);
    $panel->advance();
    $screen->assertSee('Done');
});
SOURCE,null,[new BrowserPages([$nextPanel]),[]]);
check(!$soft['review'] && str_contains($loop,'while std::time::Instant::now()<deadline && (browser.first_visible(&page, "#next").await)') &&
    str_contains($loop,'page.click("#next").await') && !str_contains($loop,'unwrap_or(true)'),
    'an interrupted soft wait must not authorize a click');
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
$forward='<?php '.substr($operations,strpos($operations,'$readLabel = static function'));
[$valid,$code]=translatePest($forward);
check(!$valid['review'] && $valid['cases'][0]['assertions']===2 &&
    substr_count($code,'document.querySelector(\"b\").innerText')>=2,'forward live tab with original lexical binding');
foreach ([
    str_replace('use ($labelFor)','use (&$labelFor)',$forward),
    str_replace('$labelFor($screen,',' $labelFor("other",',$forward),
    str_replace('$screen=visit',' $labelFor=unknown(); $screen=visit',$forward),
    str_replace('$screen=visit',' $other=fn()=> $labelFor($screen,"test"); $screen=visit',$forward),
    str_replace('PendingAwaitablePage','OtherType',$forward),
    str_replace('return $label.', 'return $this->value().',$forward),
] as $mutant) {
    [$failed,$code]=translatePest($mutant);
    check($failed['review']===1 && $code==='','reject unsafe forwarding or invalid page type');
}
$mutant=str_replace('$expected,$selector,$seconds,$this->titleOf($selector)', '$expected,$selector,$seconds,logAccess()', $panel);
[$failed,$code]=translatePest($operations,null,[new BrowserPages([$mutant]),[]]);
check($failed['review'] && !str_contains($code,'fn pest_1_browser_operations'),'reject side effects in timeout reads');
$mutant=str_replace('Missing exact option %s for %s','Missing exact option %s for %f',$panel);
[$failed,$code]=translatePest($operations,null,[new BrowserPages([$mutant]),[]]);
check($failed['review']===1 && !str_contains($code,'fn pest_1_browser_operations'),
    'reject unsupported conversion in a menu retry diagnostic');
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
[$shots,$generated]=translatePest('<?php test("a photo",function(){visit("/")->assertScreenshotMatches();});',
    filename:'/project/tests/Browser/Group/PhotoTest.php');
check(!$shots['review'] && str_contains($generated,'ScreenshotSnapshots::new("Browser/Group/PhotoTest", "a_photo")'),
    'preserve nested Pest screenshot paths');
foreach ([
    '$p->navigate("/",["timeout"=>-1])',
    '$p->navigate("/",["waitUntil"=>"unavailable"])',
    '$p->assertScreenshotMatches(fullPage:"yes")',
    '$p->assertScreenshotMatches(openDiff:42)',
    '$p->screenshot(filename: "../outside")',
    '$p->screenshot(filename: "one", filename: "two")',
    '$p->screenshotElement()',
    '$p->withKeyDown("Shift",fn ($tab)=>$other->click("Save"))',
    '$p->withKeyDown("Shift",function (&$tab){ $tab->click("Save"); })',
    '$p->withKeyDown("Shift",function ($tab){ helper(); })',
    '$p->withKeyDown("Shift",function ($tab){ $tab->click($unknown); })',
    '$p->withKeyDown("Shift",function ($tab) use (&$name){ $tab->click($name); })',
    '$p->withinFrame("#child",fn ($tab)=>$other->click("#save"))',
    '$p->withinFrame("#child",fn ($tab)=>$tab->navigate("/"))',
    '$p->withinFrame("#child",fn ($tab)=>$tab->unknownAction())',
    '$p->assertNoAccessibilityIssues(-1)',
    '$p->assertNoAccessibilityIssues(4)',
    '$p->assertNoAccessibilityIssues(1,2)',
    '$p->assertNoAccessibilityIssues(other:1)',
    '$p->page()->locator("#field")->assertNoAccessibilityIssues()',
    '$p->page()->keyUp("")',
    '$p->pressAndWaitFor("#send",-1)',
    '$p->pressAndWaitFor("#send",3601)',
    '$p->waitForText("a","b")',
    '$p->assertRoute("a", [], true)',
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
    '$p->page()->goto("about:blank#extra")',
    '$p->page()->goto(\Tests\Support\BrowserEnv::frontendUrl()."/"."/example.test")',
    '$p->page()->goto(\Tests\Support\BrowserEnv::frontendUrl()."/prefix".sideEffect())',
    '$p->page()->goto("//example.test")',
    '$p->page()->goto("about:blank",["waitUntil"=>"not-an-event"])',
    '$p->page()->goto("about:blank",["waitUntil"=>"load","timeout"=>0])',
    '$p->page()->goto("about:blank",["waitUntil"=>sideEffect()])',
    '$p->page()->goto("about:blank",["timeout"=>500,"timeout"=>100])',
    '$p->page()->goto("about:blank",["timeout"=>3600001])',
    '$p->page()->goto("about:blank",["url"=>"/elsewhere"])',
    '$p->page()->locator("#field")->goto("about:blank")',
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
    str_replace('->click([\'force\'=>true])','->click([\'position\'=>[\'x\'=>1,\'y\'=>1]])',$panel),
] as $mutant) {
    [$failed,$code]=translatePest($operations,null,[new BrowserPages([$mutant]),[]]);
    $shared=str_contains($mutant,"->click(['position'=>") || str_contains($mutant,'array_map(strtoupper(...)') || str_contains($mutant,'|| !$this->visibleNow($other)') || str_contains($mutant,'return $this->unknown($first)') ||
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
$replyCheck= <<<'SOURCE'
<?php
use Illuminate\Support\Facades\Http;
it('uses fixed replies', function () {
    Http::fake(['*'=>Http::response('ok',200)]);
    visit('/')->assertSee('OK');
});
SOURCE;
[$report,$code]=translatePest($replyCheck);
check(!$report['review'] && str_contains($code,'browserHttpResponses('),'compile an ordered response map');
foreach ([
    str_replace("'ok'",'$body',$replyCheck),
    str_replace("'ok'",'[$body]',$replyCheck),
    str_replace("['*'=>Http::response('ok',200)]",'[]',$replyCheck),
    str_replace("['*'=>", "['*'=>Http::response('first'),'*'=>",$replyCheck),
    str_replace('200','600',$replyCheck),
    str_replace('Http::response','Other::response',$replyCheck),
] as $mutant) {
    [$failed,$code]=translatePest($mutant);
    check($failed['review']===1 && $code==='','reject ambiguous or dynamic response maps');
}

$recipientCheck= <<<'SOURCE'
<?php
use Illuminate\Support\Facades\Mail;
it('tracks an exact recipient', function () {
    Mail::fake();
    visit('/')->assertSee('OK');
    Mail::assertQueued(Receipt::class, fn (Receipt $letter): bool => $letter->hasTo('demo@example.org'));
});
SOURCE;
[$report,$code]=translatePest($recipientCheck);
check(!$report['review'] && str_contains($code,'php_mail_recipient_count('),'combine local and HTTP recipient counts');
foreach ([
    str_replace('hasTo','hasCc',$recipientCheck),
    str_replace('Receipt $letter','Other $letter',$recipientCheck),
    str_replace('$letter->hasTo','$other->hasTo',$recipientCheck),
    str_replace("'demo@example.org'",'$letter->address',$recipientCheck),
    str_replace("'demo@example.org'","'demo@example.org', 'Guest'",$recipientCheck),
] as $mutant) {
    [$failed,$code]=translatePest($mutant);
    check($failed['review']===1 && $code==='','reject recipient conditions absent from recorded deliveries');
}

$recordedRequest= <<<'SOURCE'
<?php
use Illuminate\Support\Facades\Http;
it('checks a local provider', function () {
    Http::fake();
    visit('/')->assertSee('OK');
    Http::assertSent(fn ($request): bool => str_contains($request->url(), '/provider/mock'));
});
SOURCE;
[$report,$code]=translatePest($recordedRequest);
check(!$report['review'] && str_contains($code,'::recorded('),'check local HTTP fake through Laravel');
foreach (['assertNotSent','assertSentCount','assertSentInOrder'] as $name) {
    [$failed,$code]=translatePest(str_replace('assertSent(',$name.'(',$recordedRequest));
    check($failed['review']===1 && $code==='','a local HTTP fake cannot establish absence, totals or order');
}
[$failed,$code]=translatePest(str_replace('Http::fake();','',$recordedRequest));
check($failed['review']===1 && $code==='','require a fixture worker or fake for recorded HTTP assertions');

$zero=preg_replace('/Http::assertSent\(.*;/','Http::assertNothingSent();',$recordedRequest);
[$valid,$code]=translatePest($zero);
check(!$valid['review'] && str_contains($code,'browser.php_http_total()') && str_contains($code,'::recorded()->count()'),
    'HTTP absence requires both processes');
[$failed,$code]=translatePest(str_replace('Http::fake();','',$zero));
check($failed['review']===1 && $code==='','missing HTTP plan cannot establish absence');

[$helpers,$generated]=translatePest('<?php test("helpers",function(){visit("/")->pressAndWaitFor("#send")->waitForText(12)->assertRoute("show",["id"=>3]);});');
check(!$helpers['review'] && $helpers['cases'][0]['assertions']===2 &&
    str_contains($generated,'page.click("#send").await;') && str_contains($generated,'from_millis(1000)') &&
    str_contains($generated,'page.assert_path(&browser_string('),'button delay, numeric text and named route');
[$smoke,$generated]=translatePest('<?php test("smoke",function(){ $page=visit("/"); $page->assertNoSmoke(); });');
check(!$smoke['review'] && $smoke['cases'][0]['assertions']===2 &&
    str_contains($generated,'browser_check_document(&page, true, true, '), 'smoke checks both event lists');

[$conditions,$generated]=translatePest(<<<'SOURCE'
<?php
test('counts conditional webpage checks',function(){
    $screen=visit('/');
    $screen->assertQueryStringHas('mode')->assertQueryStringHas('mode','draft')
        ->assertAttributeContains('#memo','class','field')
        ->assertAttributeDoesntContain('#memo','missing','hidden')
        ->assertIndeterminate('#partial')->assertRadioNotSelected('group',null);
});
SOURCE);
check(!$conditions['review'] && $conditions['cases'][0]['assertions']===11 &&
    str_contains($generated,'if let Some(attribute)') && str_contains($generated,'TestApp::locator_count(&group).await?'),
    'count potential checks, including a conditional attribute check and a complete radio group');
[$nullable,$generated]=translatePest('<?php test("asks for a computed value of the query",function(){ $page=visit("/"); $expected=$page->script("() => null"); $page->assertQueryStringHas("tag",$expected); });');
check(!$nullable['review'] && str_contains($generated,'None => format!("() => {} !== null"') && str_contains($generated,'Some(value) => format!("() => {} === {}"'),
    'a computed null asks only whether the query has the name');

[$absence,$generated]=translatePest(<<<'SOURCE'
<?php
test('reads before accepting absence',function(){
    $screen=visit('/');
    $screen->assertDontSee('Payment failed')->assertNotPresent('#bad')
        ->assertCount('#bad',0)->assertDontSeeIn('#status','Payment failed');
});
SOURCE);
$generated=substr($generated,(int)strpos($generated,'let _needle = "Payment failed"'));
check(!$absence['review'] && str_contains($generated,'TestApp::expect_hidden(&tab.get_by_text') &&
    substr_count($generated,'TestApp::locator_count(')===3 &&
    !str_contains($generated,'.count().await') && !str_contains($generated,'.not().to_be_visible()'),
    'use same-document reads for absence and zero counts');

$gotoRoutes= <<<'SOURCE'
<?php
use Tests\Support\BrowserEnv;
test('raw routes',function(){
    $p=visit($this->frontendUrl('/home'));
    $p->page()->goto(BrowserEnv::frontendUrl().'/de'.'tails');
    $driver=$p->page();
    $driver->goto($this->frontendUrl('/reports'),[]);
    $driver->goto('about:blank');
    expect($driver->url())->toBe('about:blank');
});
SOURCE;
[$report,$code]=translatePest($gotoRoutes);
check(!$report['review'] && $report['cases'][0]['frontend_routes']===['/home','/details','/reports'] &&
    substr_count($code,'browser.goto_frontend(')===2 && str_contains($code,'tab.goto("about:blank", None)'),
    'track direct and aliased driver routes without warming blank documents');

$withOptions=str_replace("'/reports'),[]","'/reports'),['timeout'=>3500,'waitUntil'=>'networkidle']",$gotoRoutes);
[$report,$code]=translatePest($withOptions);
check(!$report['review'] && str_contains($code,'browser.goto_frontend_with_options(&page, "/reports"') &&
    str_contains($code,'from_millis(3500)') && str_contains($code,'pw::WaitUntil::NetworkIdle'),
    'preserve frontend navigation options');
[$report,$code]=translatePest(str_replace('$driver->goto($this', '$p->navigate($this', $withOptions));
check(!$report['review'] && $report['cases'][0]['frontend_routes']===['/home','/details','/reports'] &&
    str_contains($code,'browser.goto_frontend_with_options(&page, "/reports"') &&
    str_contains($code,'from_millis(3500)') && str_contains($code,'pw::WaitUntil::NetworkIdle'),
    'navigate preserves frontend route inventory and load settings');
$inlineVisit= <<<'SOURCE'
<?php
use Tests\Pages\BrowserPanel;
test('inline',function(){
    $panel=new BrowserPanel(visit($this->frontendUrl('/about')));
    expect($panel->currentPath())->toBe('/about');
});
SOURCE;
[$report,$code]=translatePest($inlineVisit,null,$pages);
check(!$report['review'] && $report['cases'][0]['frontend_routes']===['/about'] &&
    substr_count($code,'browser.visit_frontend(')===1,'preserve inline page origin and route');
foreach (['visit("/a-{$segment}")','visit(route("details",$segment))','visit($segment)'] as $computed) {
    $source=str_replace("visit(\$this->frontendUrl('/about'))",$computed,$inlineVisit);
    [$report,$code]=translatePest(str_replace('$panel=new', '$segment="/a"; $panel=new',$source),null,$pages);
    check(!$report['review'] && preg_match('~=> applicationPath\(~',$code)===1 && substr_count($code,'browser.visit(')===1,'a URL that PHP computes');
}
foreach (['visit(...$urls)','visit("//invalid")','visit("login")','visit("https://example.com/")'] as $bad) {
    $source=str_replace("visit(\$this->frontendUrl('/about'))",$bad,$inlineVisit);
    [$failed,$code]=translatePest(str_replace('$panel=new', '$segment="a"; $panel=new',$source),null,$pages);
    check($failed['review']===1 && $code==='','invalid inline visit');
}
$dynamicVisit=str_replace("frontendUrl('/about')",'frontendUrl("/details/{$record->uuid}/step1")',$inlineVisit);
$dynamicVisit=str_replace('$panel=new','$record=\App\Models\Invoice::first(); $panel=new',$dynamicVisit);
[$report,$code]=translatePest($dynamicVisit,null,$pages);
check(!$report['review'] && !isset($report['cases'][0]['frontend_routes']) &&
    str_contains($code,'browser.visit_frontend(&format!') && str_contains($code,'browser_route_segment('),
    'dynamic frontend uses the observed field without static warmup');
$routeSource='<?php test("route", function(){ visit($this->frontendUrl(RoutePage::PATH))->assertSee("Hi"); });';
[$routes]=translatePest($routeSource,null,[new BrowserPages(["<?php class RoutePage { public const PATH='/route'; }"]),[]]);
check(($routes['cases'][0]['frontend_routes'] ?? null)===['/route'],'record static frontend routes for warmup');
foreach (["private const PATH='/route';","public const PATH='//example.test';","public const PATH='https://example.test/';"] as $member) {
    [$failed,$code]=translatePest($routeSource,null,[new BrowserPages(["<?php class RoutePage { $member }"]),[]]);
    check($failed['review']===1 && $code==='','reject non-public or external frontend paths');
}
// Load the service functions without starting a CLI session.
(static function () {
    $octaneStream=$reuseSession=true;
    require_once __DIR__.'/unit/adapter.php';
})();
try {
    PestRustUnit\browserCellCounts(['name','7'],3,['pending'=>1,'issued'=>2]);
    throw new RuntimeException('accepted a short table row');
} catch (RuntimeException $error) {
    check($error->getMessage()==='Expected at least 3 table cells','validate width before indexing');
}

check(PestRustUnit\localSha256(__FILE__)===hash_file('sha256',__FILE__),'local digest');
try {
    PestRustUnit\decodeBrowserBlob('not base64!');
    throw new RuntimeException('accepted invalid browser file');
} catch (RuntimeException $error) {
    check($error->getMessage()==='Invalid recorded browser file','strict base64 decoding');
}
$numbers=file_get_contents(__DIR__.'/fixtures/BrowserEnumTest.php');
[$withChecks]=translatePest($numbers,null,[new BrowserPages([$panel]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
check(!$withChecks['review'] && $withChecks['cases'][4]['assertions']===4,'count embedded page expectations once');
$textPoll="<?php\nuse Tests\\Pages\\BrowserPanel;\n".substr($numbers,strpos($numbers,"it('polls a captured page"));
$textPoll=substr($textPoll,0,strpos($textPoll,"
});")+4);
[$valid,$code]=translatePest($textPoll,null,[new BrowserPages([$panel]),[]]);
check(!$valid['review'] && count($valid['cases'])===1 && $code!=='','translate captured page text alone');
foreach ([
    str_replace('use ($panel)', 'use (&$panel)', $textPoll),
    str_replace('$panel->sampleTitle()', '$other->sampleTitle()', $textPoll),
    str_replace('str_contains($title,','str_contains($other,',$textPoll),
    str_replace('? $title : null','? $title : false',$textPoll),
    str_replace('? $title : null','? $other : null',$textPoll),
    str_replace('): ?string {','): ?int {',$textPoll),
] as $mutant) {
    [$failed,$code]=translatePest($mutant,null,[new BrowserPages([$panel]),[]]);
    check($failed['review']===1 && $code==='','reject mismatched browser closure captures and returns');
}
foreach ([
    str_replace("return (string)\$this->page->text('#failure');","return logResult();",$panel),
    str_replace("filename:'missing-failure'","filename:unknown()",$panel),
    str_replace('Unexpected width \'.count($cells)', 'Unexpected width \'.count($other)', $panel),
    str_replace('trim($cells[2])','trim($cells[3])',$panel),
    str_replace('if (!$this->visibleNow($trigger)) return false;', 'if (!$this->visibleNow($trigger)) return true;', $panel),
    str_replace("'second'=>\$this->fieldText('#second')","'first'=>\$this->fieldText('#second')",$panel),
    str_replace("'second'=>\$this->fieldText('#second')","'second'=>unknown()",$panel),
    str_replace('$attempt=0;$attempt<3;', '$attempt=1;$attempt<3;', $panel),
    str_replace('$this->page->click($toggle);', '$this->other->click($toggle);', $panel),
    str_replace('$label=$count===1', '$count=$count===1', $panel),
    str_replace('return (new EditorPanel($this->page))->awaitEditor();'."\n    }",'return (new EditorPanel($this->other))->awaitEditor();'."\n    }",$panel),
    str_replace('function finishEdit(): BrowserPanel','function finishEdit(): EditorPanel',$panel),
    str_replace("str_contains(\$observedUrl,'/list/edit')","str_contains(\$otherUrl,'/list/edit')",$panel),
    str_replace("return \$this->ready('#done');",'return unexpected();',$panel),
    str_replace("if (\$sample!=='')","if (\$other!=='')",$panel),
    str_replace('return (int)$matches[1];','return (int)$matches[0];',$panel),
    str_replace('json_decode($measured,true','json_decode($measured,false',$panel),
    str_replace('return $this->currentHref();','return $this->loadedSource();',$panel),
    str_replace('str_replace("\\n",\' / \',','str_replace("\\n",sideEffect(),',$panel),
    str_replace('if (str_contains($label,$amount)) return $label;', 'if (str_contains($label,$amount)) return $amount;', $panel),
    str_replace('base64_decode($recordedBase64,true)','base64_decode($recordedBase64,false)',$panel),
    str_replace('FixtureBlobFiles::startRecording($this->page)','FixtureBlobFiles::startRecording($this->other)',$panel),
    str_replace('$media->getPathRelativeToRoot()', '$other->getPathRelativeToRoot()', $panel),
    str_replace('self::HEADERS,true','self::HEADERS,false',$panel),
    str_replace('$current!==0 && $current!==$previous','$current===0 && $current!==$previous',$panel),
    str_replace('use ($previous): ?int', 'use ($previous): ?string', $panel),
    str_replace('awaitPreview(int $previous,float $seconds=2.0): int', 'awaitPreview(int $previous,float $seconds=2.0): bool', $panel),
    str_replace('driver()->url(), PHP_URL_PATH', 'driver()->url(), PHP_URL_QUERY', $panel),
    str_replace('currentHref(), PHP_URL_PATH', 'currentHref(), PHP_URL_FRAGMENT', $panel),
    str_replace("return \$this->clickControl('#confirm');", "return \$other->clickControl('#confirm');", $panel),
    str_replace('$position<$matches','$position<=$matches',$panel),
    str_replace('$matches===0','$matches===1',$panel),
    str_replace('$position++)','$matches++)',$panel),
    str_replace('$inputs->count()-1','$inputs->count()+1',$panel),
    str_replace('$inputs->nth($slot)','$inputs->nth(0)',$panel),
    str_replace('$amountShown=0;', '$amountShown=1;', $panel),
    str_replace('$amountShown===$expected', '$amountShown!==$expected', $panel),
    str_replace('? $primary : $fallback;', '? $primary : unknown();', $panel),
    str_replace('$rejected!==null', '$rejected===null', $panel),
    str_replace('if (!$this->visibleNow(\'#rejection\')) return null;', 'return null;', $panel),
    str_replace('var_export($chosen,true)', 'var_export($chosen,false)', $panel),
    str_replace('var_export($locale,true)', 'var_export($other,true)', $panel),
    str_replace('var_export($countEditors,true)', 'var_export($wrong,true)', $panel),
    str_replace('$headerSelector=', '$label=', $panel),
    str_replace('!$this->rowIncludes($id,$value)', '!$this->rowIncludes($id,$missing)', $panel),
    str_replace("shift()') ===", "shift()') ==", $panel),
    str_replace('is_array($snapshot)','is_array($other)',$panel),
    str_replace('return $snapshot;', 'return $other;', $panel),
    str_replace('PendingJobs::tick();', 'PendingJobs::tick(2);', $panel),
    str_replace("preg_replace('/\\D+/', '', \$shown)", "preg_replace('/\\d+/', '', \$shown)", $panel),
    str_replace('if ($note!==null)', 'if ($note!==false)', $panel),
    str_replace('$this->itemCount()>=$before','$this->itemCount()>=$missing',$panel),
    str_replace("filename:'still-open'","filename:unknown()",$panel),
    str_replace('end($lines)','reset($lines)',$panel),
    str_replace('return $shown;', 'return $other;', $panel),
    str_replace('$shown=$this->maybeVisible', '$shown=$this->unexpected', $panel),
] as $mutant) {
    [$failed]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1,'reject changed toast reads and menu probes');
}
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
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    $alsoUsesIndex=str_contains($mutant,"sprintf('-%s'") || str_contains($mutant,'static::UNKNOWN_PREFIX') ||
        str_contains($mutant,"private const PREFIX='#item'");
    check($failed['review']===($alsoUsesIndex ? 2 : 1) && !str_contains($code,'fn pest_1_uses_a_page_enum') &&
        str_contains($code,'fn pest_36_binds_arithmetic')!==$alsoUsesIndex,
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
    $bothPolls=str_contains($mutant,'$screen->wait') || str_contains($mutant,'microtime(true)>$deadline') ||
        str_contains($mutant,'$tab->wait(0)');
    check($failed['review']===($bothPolls ? 2 : 1),'reject incorrect page types, implicit caller captures and malformed helper polls');
}
unlink("$dir/BrowserMutant.php");
foreach ([
    str_replace('private readonly string $branch', 'private string $branch', $panel),
    str_replace('parent::__construct($page);', 'parent::__construct($other);', $panel),
    str_replace('parent::__construct($page);', 'unknown(); parent::__construct($page);', $panel),
] as $mutant) {
    [$failed]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1,'reject mutable, misdirected or side-effecting constructors');
}
foreach ([
    str_replace('return $reason;', 'return $selector;', $panel),
    str_replace('if ($this->visibleNow($selector)) return $reason;', 'if ($this->otherProbe($selector)) return $reason;', $panel),
    str_replace("return 'Loading';", 'return unknown();', $panel),
] as $mutant) {
    [$failed]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    check($failed['review']===3,'reject unexpected message lookup and diagnostic side effects');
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
    [$failed]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1,'reject changed read guards, filters or unknown waits '.($index+1).' ('.$failed['review'].')');
}
foreach ([
    str_replace('foreach ($selectors as $selector)', 'foreach ($selectors as &$selector)', $panel),
    str_replace('foreach ($selectors as $selector)', 'foreach ($selectors as $name)', $panel),
    str_replace('$this->page->click(\'#reveal\')', '$this->other->click(\'#reveal\')', $panel),
] as $mutant) {
    [$failed]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1,'reject aliased loop variables or unrelated conditional receivers');
}
foreach ([
    str_replace('return $this->visibleNow(self::statusQuery($label));','return $this->unknownStatus($label);',$panel),
    str_replace("script('document.body.innerText')","script('mutate()')",$panel),
    str_replace("filename:'missing-status'", "filename:'../unsafe'", $panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_8_uses_a_bound'),
        'reject changes to delegated visibility or timeout diagnostics');
}
foreach ([
    str_replace('<0.005','<0.05',$panel),
    str_replace('catch (RuntimeException) {}','catch (RuntimeException) { recordFailure(); }',$panel),
    str_replace('$fraction===2','$fraction===3',$panel),
    str_replace('self::toAmount((string)$raw)','self::toAmount("999")',$panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    $both=str_contains($mutant,'$fraction===3');
    check($failed['review']===($both ? 3 : 2) && !str_contains($code,'fn pest_7_polls_the_displayed') &&
        !str_contains($code,'fn pest_36_binds_arithmetic') &&
        str_contains($code,'fn pest_17_compares_live')!==$both,
        'reject changes to amount normalization, input or tolerance');
}
foreach ([
    str_replace('$status===PanelStatus::Issued;', '$status===Unknown::Issued;', $panel),
    str_replace("'Details required'", 'recordDetails()', $panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_6_waits_for_visibility'),
        'reject unrelated enum cases and dynamic argument diagnostics');
}
foreach ([
    str_replace('!is_numeric($number)','is_numeric($number)',$panel),
    str_replace("['.',',']","[',','.']",$panel),
    str_replace('$capture[1]','$capture[0]',$panel),
    str_replace('return (float)$number;', 'recordRead(); return (float)$number;', $panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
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
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_4_runs_fixture_steps'),
        'reject changes to the observed value, fixture step or screenshot');
}
foreach ([
    str_replace('explode("\n",$joined)','explode("\n",$unknown)',$panel),
    str_replace('implode(\', \', $this->entries())','unknown()',$panel),
    str_replace("return \$joined==='' ? []", "return \$joined==='' ? ['']",$panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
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
$disabledPanel=str_replace('[%s] still disabled after %.0f s.', '[%s] still disabled after %d s.', $panel);
[$failed,$code]=translatePest($numbers,null,[new BrowserPages([$disabledPanel]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
check($failed['review']===1 && !str_contains($code,'reports_the_bound_disabled_button'),
    'reject invalid enabled timeout conversions instead of discarding the diagnostic');
$unbound=str_replace('$panel->selectRow($row)->assertSelectedRow();',
    '$panel->selectRow($row); $panel->assertSelectedRow();',$numbers);
[$failed]=translatePest($unbound,null,[new BrowserPages([$panel]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
check($failed['review']===1,'mutable page properties must stay in the same fluent chain');
foreach ([
    str_replace('foreach ($labels as $label)', 'foreach ($labels as &$label)', $panel),
    str_replace('$this->hasGroup()', '$this->hasGroup(unknown())', $panel),
] as $mutant) {
    [$failed,$code]=translatePest($numbers,null,[new BrowserPages([$mutant]),[],new PestCompiler([__DIR__.'/fixtures/BrowserHelpers.php'])]);
    check($failed['review']===1 && !str_contains($code,'fn pest_22_waits_for_one'),'reject non-literal visibility loops');
}
$oldRoleSource=getenv('LARAVEL_TEST_BROWSER_ROLES');
$oldRoleMode=getenv('LARAVEL_TEST_ROLE_MODELS');
putenv('LARAVEL_TEST_BROWSER_ROLES='.__DIR__.'/fixtures/role_adapter.rs');
putenv('LARAVEL_TEST_PROJECT_NAMES='.__DIR__.'/fixtures/project-names.json');
putenv('LARAVEL_TEST_ROLE_MODELS=before');
$contextSource=file_get_contents(__DIR__.'/fixtures/BrowserContext.php');
[$pair,$pairCode]=translatePest($contextSource);
check(!$pair['review'] && array_column($pair['cases'],'assertions')===[1,2] &&
    $pair['cases'][1]['prerequisite_line']===$pair['cases'][0]['line'] &&
    str_contains($pairCode,'previous.goto("about:blank", None)') &&
    !str_contains($pairCode,'previous.is_closed()'),'replay the previous browser case and try a real navigation');
foreach ([
    ['new stdClass', 'new UnknownClass'],
    ['$shared->page = null', '$shared->other = null'],
    ['use ($shared)', 'use (&$shared)'],
    ['->page->url()', '->other->url()'],
    ['Throwable $failure','Exception $failure'],
    ['about:blank','/other'],
    ['$usable = false;', '$usable = true;'],
    ['$usable = false;', '$usable = false; other();'],
    ['expect($usable)', 'expect(true)'],
    ['->toBeFalse(', '->toBeTrue('],
    ['visit(\'/\')->page()', 'visit($unknown)->page()'],
    ['    visit(\'/\');', '    visit($unknown);'],
] as [$from,$to]) {
    $mutant=str_replace($from,$to,$contextSource);
    [$failed,$code]=translatePest($mutant);
    check($contextSource!==$mutant && $failed['review'] && $code==='','reject incomplete context pair '.$to);
}
$adminPair=str_replace('$shared->page = visit', '$this->browsingAs($this->createAdmin()); $shared->page = visit',$contextSource);
[$pair,$pairCode]=translatePest($adminPair);
check(!$pair['review'] && array_column($pair['cases'],'backend')===['php','php'] &&
    str_contains($pairCode,'browser_roles::prepare_panel_admin') &&
    !str_contains($pairCode,'laravel_testing::run_rust('),'preserve PHP fixture requirements in both context rows');
[$unrelated]=translatePest('<?php it("role",function(){ $this->browsingAs($this->createAdmin()); visit("/")->assertPathIs("/"); });');
check($unrelated['review']===1,'keep authentication helper tests distinct from context setup');
$entitySource=<<<'SOURCE'
<?php
test('active company',function(){
    $screen=visit($this->frontendSignInEntrypoint());
    $this->browsingAsMember($screen);
    expect($this->frontendSession($screen)['session']['account']['kind'] ?? null)->toBe('company');
    expect($this->frontendOwnsAccount($screen))->toBeTrue();
    $entity=$this->frontendActiveAccount($screen);
    expect($entity['settings'])->toHaveKey('exports');
});
SOURCE;
[$report,$code]=translatePest($entitySource);
check(!$report['review'] && substr_count($code,'browser_roles::observe_entity(')===3,
    'translate active company assertions with the configured role adapter');
foreach ([
    str_replace("['kind']","['other']",$entitySource),
    str_replace('?? null',"?? 'company'",$entitySource),
    str_replace('frontendActiveAccount($screen)','frontendActiveAccount($other)',$entitySource),
    str_replace('$this->browsingAsMember($screen);','',$entitySource),
] as $mutant) {
    [$failed,$code]=translatePest($mutant);
    check($failed['review']===1 && $code==='','reject unsupported entity reads atomically');
}
$diskSource=<<<'SOURCE'
<?php
use Illuminate\Support\Facades\Storage;
test('direct report',function(){
    $screen=visit($this->frontendSignInEntrypoint());
    $owner=$this->browsingAsMember($screen);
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
use App\Enums\StaffRole;
test('staff fixture',function(){
    $screen=visit($this->frontendSignInEntrypoint());
    $this->browsingAsStaff($screen,StaffRole::SALES,'member@example.test');
    $screen->navigate($this->platformFrontendUrl('/desk'))->assertDontSee('Team');
});
SOURCE;
[$report,$code]=translatePest($staffSource);
check(!$report['review'] && ($report['cases'][0]['platform_host'] ?? false) &&
    str_contains($code,'browserPlatformModel') && str_contains($code,'/desk'),'provision an isolated platform role');
foreach (['StaffRole::OTHER','dynamicRole()','OtherEnum::SALES'] as $invalid) {
    [$failed,$code]=translatePest(str_replace('StaffRole::SALES',$invalid,$staffSource));
    check($failed['review']===1 && $code==='','reject unknown platform fixtures');
}
putenv('LARAVEL_TEST_BROWSER_ROLES'.($oldRoleSource===false ? '' : '='.$oldRoleSource));
putenv('LARAVEL_TEST_ROLE_MODELS'.($oldRoleMode===false ? '' : '='.$oldRoleMode));
putenv('LARAVEL_TEST_PROJECT_NAMES');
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
    $screen->withKeyDown('Shift',fn ($pressed)=>$pressed->click('#save'));
    $screen->page()->keyUp('Control');
});
SOURCE));
check(array_column($inventory->rows,'status')===['project','review','emitted','needs_context','emitted','emitted','emitted','emitted','emitted'] &&
    !str_contains(json_encode($inventory->rows),'private-value'),'independent browser audit');
$scopes=new BrowserInventory();
(new PhpParser\NodeTraverser($scopes))->traverse($parser->parse(<<<'SOURCE'
<?php
$tab=visit('/');
test('scope',function () use ($tab) {
    $tab->assertVisible('#a');
    $hidden=function () { $tab->notCaptured(); };
    $captured=function () use ($tab) { $tab->assertMissing('#b'); };
    $implicit=fn ()=>$tab->assertDisabled('#c');
    $shadow=fn ($tab)=>$tab->notAPage();
    $typed=function (?PendingAwaitablePage $other) { $other->assertEnabled('#d'); };
});
$tab->assertSee('outside');
SOURCE));
check(array_column($scopes->rows,'method')===['assertVisible','assertMissing','assertDisabled','assertEnabled','assertSee']
    && array_column($scopes->rows,'owner')===['test@3','test@3','test@3','test@3',''],
    'inventory respects closure use lists, shadowed parameters and registration scope');
echo "Verified browser operations, atomic rejection and inventory after unknown calls\n";

// The engine of each test, which only the option chooses, and never by leaving something out.
$engines=<<<'SOURCE'
<?php
it('covered',function(){ visit('/')->click('#save')->fill('name','x')->assertSee('Saved')->assertAttribute('ul > li:has-text("A")','id','a'); });
it('frame',function(){ visit('/')->withinFrame('#f',fn($page)=>$page->assertSee('X')); });
it('keys held',function(){ visit('/')->withKeyDown('Shift',fn($page)=>$page->click('#a'))->assertSee('A'); });
it('second tab',function(){ visit('/'); $page=visit('/other'); $page->assertSee('X'); });
it('selector',function(){ visit('/')->assertVisible('p:near(b)')->assertSee('role=button'); });
it('captured selector',function(){ visit('/')->screenshotElement('p:near(b)')->assertSee('A'); });
it('late selector',function(){ $page=visit('/'); $name=$page->text('#name'); $page->click($name)->assertSee('A'); });
it('role',function(){ visit('/')->click('internal:role=button[name="A"i]')->assertVisible('li:has(> b:text-is("A")) a')->assertSee('A'); });
it('value in quotes',function(){ $page=visit('/'); $name=$page->text('#name'); $page->click('internal:role=button[name="'.$name.'"i]')->assertSee('A'); });
it('value as JSON',function(){ $page=visit('/'); $name=$page->text('#name'); $page->click('internal:label='.json_encode($name).'s')->assertSee('A'); });
it('value outside quotes',function(){ $page=visit('/'); $name=$page->text('#name'); $page->click('#row-'.$name)->assertSee('A'); });
it('value in a text',function(){ $page=visit('/'); $name=$page->text('#name'); $page->click('text=Delete '.$name)->assertSee('A'); });
it('value in a button',function(){ $page=visit('/'); $name=$page->text('#name'); $page->click('Delete '.$name)->assertSee('A'); });
it('each row',function(){ $rows=array_map(strtoupper(...),['a','b']); $page=visit('/'); foreach ($rows as $row) { $page->assertSee($row); } });
it('upload',function(){ visit('/')->attach('#file','/tmp/file')->assertSee('A'); });
it('slow click',function(){ visit('/')->click('#a',['delay'=>50])->assertSee('A'); });
it('each selector',function(){ $page=visit('/'); $all=['a'=>'#a','b'=>'text=B']; foreach ($all as $selector) { $page->assertVisible($selector); } $page->click($all['b'])->click(sprintf('li:has-text("%s")',$page->text('#name'))); });
it('late selector in a frame',function(){ $page=visit('/'); $name=$page->text('#name'); $page->click('iframe >> internal:control=enter-frame >> '.$name)->assertSee('A'); });
it('late selector whose failure is expected',function(){ $page=visit('/'); $name=$page->text('#name'); try { $page->click($name); } finally { $page->assertSee('A'); } });
it('asked for',function(){
    // Not yet: browser-engine: playwright
    visit('/')->assertSee('A');
});
it('asked for in a text',function(){ visit('/')->assertSee('browser-engine: playwright'); });
SOURCE;
[$plain,$off]=translatePest($engines);
check(!$plain['review'] && !array_filter($plain['cases'],static fn($row)=>isset($row['engine'])) && !str_contains($off,'on_direct') &&
    BrowserCompiler::engineSummary($plain['cases'])===null,'the direct engine is off by default');
putenv('LARAVEL_TEST_BROWSER_ENGINE=direct');
[$chosen,$on]=translatePest($engines);
$reasons=array_column($chosen['cases'],'engine_reason','source');
$direct=array_column(array_filter($chosen['cases'],static fn($row)=>$row['engine']==='direct'),'source');
check($direct===['covered','late selector','role','value in quotes','value as JSON','value outside quotes','value in a text','value in a button','each row','upload',
        'each selector','late selector whose failure is expected','asked for in a text'] && substr_count($on,'use on_direct::{')===13 &&
    substr_count($on,'direct::checked(')===1 && str_contains($on,'direct::checked(&_selector, &["(?s)^#row-[A-Za-z0-9_-]+$"])') &&
    substr_count($on,'direct::read(')===5 && str_contains($on,'direct::read(&_selector, &[], Some(browser_explicit))') &&
    str_contains($reasons['frame'],'content_frame') && str_contains($reasons['keys held'],'keyboard') && $reasons['second tab']==='a second tab' &&
    $reasons['selector']==='the selector p:near(b)' && $reasons['captured selector']==='the selector p:near(b)' && $reasons['late selector in a frame']==='a selector such as iframe >> internal:control=enter-frame >> x' &&
    $reasons['asked for']==='a comment of the test' && $reasons['slow click']==='a click with a delay','each test has its engine and the reason: '.json_encode([$direct,$reasons]));
check(str_starts_with(BrowserCompiler::engineSummary($chosen['cases']),"Browser engines: 13 tests on the direct engine, 8 on Playwright\n"),'engine summary');
putenv('LARAVEL_TEST_BROWSER_SERVER=case');
[$served,$code]=translatePest("<?php it('opens',fn () => visit('/demo')->assertSee('Hello'));");
check($served['cases'][0]['engine']==='direct' && str_contains($code,'browser.serve_from('),'a case with its own server is for the direct engine');
// After a page of another host, a URL of the application is of that host; the one of a first visit gives its path.
[,$code]=translatePest("<?php it('hosts',function () { \$page = visit(route('a'))->withHost('acme.localhost'); \$page->navigate(route('b'))->assertSee('Hello'); });");
check(str_contains($code,'browser.address_on(') && str_contains($code,'let target=browser.address(&browser_string('),'a URL of the host that the case visited');
// The page of a case that gives it to code of the project is in PHP. Its engine depends on all that it can reach.
$project=sys_get_temp_dir().'/page-direct-'.getmypid();
mkdir("$project/tests/Browser",0700,true);
file_put_contents("$project/tests/Shop.php",<<<'SOURCE'
<?php
abstract class ShopCase {
    protected function open(string $path) { return $this->visit($path); }
    protected function framed($page) { return $this->deep($page); }
    private function deep($page) { return $page->withinFrame('#a',fn ($frame) => $frame->assertSee('A')); }
    protected function near(string $name) { return "li:near($name)"; }
    protected function unused($page) { return $page->locator('li')->evaluateAll('items => items.length'); }
}
SOURCE);
$pages=<<<'SOURCE'
<?php
beforeEach(fn () => cache(['a'=>1]));
test('plain',function () { $this->open('/')->click('Go',['button'=>'right'])->assertSee('A'); });
test('helpers',function () { $this->framed($this->open('/')->assertSee('A')); });
test('text',function () { $page = $this->open('/')->assertSee('A'); $page->assertVisible($this->near('b')); });
describe('group',function () { test('option',function () { $this->open('/')->click('Go',['position'=>['x'=>1,'y'=>1]])->assertSee('A'); }); });
SOURCE;
$file="$project/tests/Browser/ShopTest.php";
file_put_contents($file,$pages);
[$held,$code]=translatePest($pages,filename:$file);
$driven=array_map(static fn($row)=>($row['page'] ?? 'rust').' '.($row['engine_reason'] ?? $row['engine']),array_column($held['cases'],null,'source'));
check($driven===['plain'=>'php direct','helpers'=>'php withinFrame','text'=>'php the selector li:near(','`group` → option'=>'php a click with position'] &&
    substr_count($code,'laravel_testing::direct::pages::run_case("plain", super::case_0)')===1 && substr_count($code,'pages::run_case(')===1 &&
    substr_count($code,'laravel_testing::direct::pages::socket(&dir.0)')===1,'a page of PHP has an engine too: '.json_encode($driven));
$from=getcwd();
chdir($project);
[$near]=translatePest($pages,filename:'tests/Browser/ShopTest.php');
chdir($from);
check(array_column($near['cases'],'engine_reason','source')===array_column($held['cases'],'engine_reason','source'),'the project of a file is the same by its relative path');
check(BrowserCompiler::engineSummary($held['cases'])==="Browser engines: 1 tests on the direct engine, 3 on Playwright\n".
    "  1 on Playwright: withinFrame\n  1 on Playwright: the selector li:near(\n  1 on Playwright: a click with position\n",'the summary counts the pages of PHP');
// A hook of the file is of every test.
file_put_contents($file,$hooked=str_replace('cache([\'a\'=>1])','$this->unused(null)',$pages));
[$held]=translatePest($hooked,filename:$file);
check(array_unique(array_column($held['cases'],'engine'))===['playwright'],'a hook counts for every test');
putenv('LARAVEL_TEST_BROWSER_ENGINE');
[$held,$code]=translatePest($pages,filename:$file);
check(!array_filter($held['cases'],static fn($row)=>isset($row['engine'])) && !str_contains($code,'direct::pages'),'without the option a page of PHP is as before');
array_map(unlink(...),["$project/tests/Shop.php",$file]);
array_map(rmdir(...),["$project/tests/Browser","$project/tests",$project]);
putenv('LARAVEL_TEST_BROWSER_SERVER');
putenv('LARAVEL_TEST_BROWSER_ENGINE=other');
try { translatePest($engines); $refused=false; } catch (RuntimeException) { $refused=true; }
check($refused,'an unknown engine is an error');
putenv('LARAVEL_TEST_BROWSER_ENGINE');

// The selectors that the direct engine reads as Playwright does, and some that it doesn't.
foreach (['#a','.a.b > li:nth-child(2n + 1), p ~ a','[data-x="a]b" i]','.md\\:flex','li:has(> b:text-is("A")):visible a:not(:has-text("B, C"))','div:has(:scope > p)',
    ':nth-match(li a, 2)','internal:role=button[name="a >> \\"b\\""i] >> nth=-1','role=checkbox[checked=mixed][name="A"]','role=heading[level=2]',
    'internal:text="a"s','internal:label="a \\"b\\""i','internal:testid=[data-testid="a"s]','internal:attr=[placeholder="a"i]','data-testid=a',
    'li:nth-child(1 of .a, p > b:hover)','li:nth-last-child(even of :is(.a, :not([title="x"i])):first-child):visible','p:nth-child(-n + 3 of :has(> b))',
    'li >> internal:has-text="a"i >> internal:has="internal:role=link[name=\\"b\\"i]" >> visible=true','text="a"','text=it\'s here >> b','"a"','//p/..','xpath=./p'] as $selector) {
    check(BrowserSelectors::reads($selector),'the direct engine reads '.$selector);
}
foreach (['p:near(b)','P:HAS-TEXT("a")','p:contains("a")','p::before','p:has-text(a)','p:has()','p >','p[[','css:light=p','foo=bar','internal:control=enter-frame >> p','*css=p >> b','role=buton',
    'role=heading[checked]','role=button[name=a]','role=button[level=1]','role=button[name="a"][name="b"]','internal:role=button[name="a]','nth=1','visible=true','p >> nth=a',
    'p >> visible=yes','internal:text=a','p >> internal:has=b','p >> internal:has="p:near(b)"','p:has-text("a','internal:has-text="a"i','text=','li:nth-child(1 of :visible)','li:nth-child(1 of b:has-text("a"))','li:nth-child(1 of :scope)','li:nth-child(1 of)','li:nth-child(1of .a)','li:nth-of-type(1 of .a)',
    'li:nth-child(1 of :has(b:has(i)))','[a=1]','[a="b" s]','-->b','.\\-','.a\\0','text=/a/ii',"p:has-text(\"a\nb\")"] as $selector) {
    check(!BrowserSelectors::reads($selector),'the direct engine leaves '.$selector);
}
// What a selector can be, from the Rust that makes it.
$shapes=static fn(string $rust,array $texts=[]): array=>(new BrowserSelectors($rust,$texts))->all()[0][1];
[$number,$quoted,$text]=[BrowserSelectors::NUMBER,BrowserSelectors::QUOTED,BrowserSelectors::TEXT];
foreach ([
    ['page.click(@0@)',['#a'],[['#a']]],
    ['let a = text(@0@); let s = browser_string(a.clone().binary(@1@, b.clone())?)?; page.click(&s)',['#a','concat'],[['#a',$text]]],
    ['let s = if x { text(@0@) } else if y == { z } { text(@1@) } else { text(@2@) }; page.click(&s)',['a','b','c'],[['a'],['b'],['c']]],
    ['for i in 0..n { page.click([@0@, &text(&(i).to_string())].concat().as_str()) }',['#a'],[['#a',$number]]],
    ['let n = app.call(1, vec![])?; if !matches!(&n, Int(_)) { return Err(@1@) } page.click([@0@, n.clone()].concat())',['#a',''],[['#a',$number]]],
    ['let j = text(&serde_json::to_string(&browser_string(v.clone())?)?); page.click(&j)',[],[[$quoted]]],
    // The name of another block, one that changes, one that a pattern gives and one of an argument.
    ['let s = text(@0@); { let s = text(@1@); } page.click(&s)',['a','b'],[['a']]],
    ['let mut s = text(@0@); s = other(); page.click(&s)',['a'],[[$text]]],
    ['let mut s = text(@0@); change(&mut s); page.click(&s)',['a'],[[$text]]],
    ['let s = text(@0@); if let Some(s) = other() { page.click(&s) }',['a'],[[$text]]],
    ['let s = text(@0@); run(|s| page.click(&s))',['a'],[[$text]]],
    ['{ let s = text(@0@); } page.click(&s)',['a'],[[$text]]],
    ['for i in names { page.click(&i) }',[],[[$text]]],
    ['page.click(&unknown(@0@))',['a'],[[$text]]],
    // The items of a list, one by one or by their key, and a list that changes.
    ['let Array(e) = Array(vec![(Int(0), text(@0@)), (Int(1), text(@1@))]) else { return Err(@2@.into()); }; for (k, v) in e { page.click(&v.clone()) }',['#a','#b',''],[['#a'],['#b']]],
    ['let l = Array(vec![(text(@0@), text(@1@))]); let Array(e) = l.clone() else { return Err(@0@.into()); }; for (k, v) in e { page.click(&k) }',['#a','b'],[['#a']]],
    ['for (k, v) in other { page.click(&v) }',[],[[$text]]],
    ['let l = Array(vec![(text(@0@), text(@1@)), (text(@2@), text(@3@))]); page.click(&browser_string(l.get(&text(@2@))?)?)',['a','#a','b','#b'],[['#b']]],
    ['let l = Array(vec![(text(@0@), text(@1@)), (text(@2@), text(@3@))]); page.click(&browser_string(l.get(&unknown())?)?)',['a','#a','b','#b'],[['#a'],['#b']]],
    ['let l = Array(vec![(text(@0@), text(@1@))]); page.click(&browser_string(l.get(&text(@2@))?)?)',['a','#a','b'],[[$text]]],
    ['let mut l = Array(vec![(text(@0@), text(@1@))]); l.put(a, b)?; page.click(&browser_string(l.get(&text(@0@))?)?)',['a','#a'],[[$text]]],
    ['let l = Array(vec![(text(@0@), Array(vec![(Int(0), text(@1@))]))]); page.click(&browser_string(l.get(&text(@0@))?.get(&Int(0))?)?)',['a','#a'],[['#a']]],
    ['let c = match Null { Null => { text(@0@) }, found => found }; page.click(&c)',['#a'],[['#a']]],
    ['let c = match x.clone() { Null => { text(@0@) }, found => found }; page.click(&c)',['#a'],[[$text],['#a']]],
    ['let r = app.scalar(@0@, 3, vec![text(@1@), Array(vec![(Int(0), text(@2@)), (Int(1), Int(3))])])?; page.click(&r)',['implode',' ','#a'],[['#a',' ','3']]],
] as [$rust,$texts,$ways]) check($shapes($rust,$texts)===$ways,'what a selector can be: '.$rust.' '.json_encode($shapes($rust,$texts)));
foreach ([[['internal:role=button[name="',$text,'"i]'],true],[['li:has(b:text-is(\'',$text,'\')) >> nth=',$number],true],[['internal:text=',$quoted,'i'],true],[['#item-',$number],true],
    [['#',$text],true],[['[data-id="row-',$text,'"]'],true],[['li:nth-child(',$text,')'],true],[['p:not(',$text,')'],false],[['#a ',$text],false],[[$text,' b'],false],[[$text],false],[['text=it\'s ',$text],false],[['p:has-text("a") >> ',$text],false],[['p:has-text("a\\',$text,'")'],false],
    [['internal:role=button[name=/',$text,'/]'],false],[['p:near("',$text,'")'],false]] as [$way,$isRead]) {
    check((BrowserSelectors::gap($way,false)===null)===$isRead,'a value inside a selector: '.json_encode($way));
}
foreach ([[['#row-',$text],'[A-Za-z0-9_-]+'],[['#',$text],'-?[A-Za-z_][A-Za-z0-9_-]*'],[['[data-id=',$text,']'],'-?[A-Za-z_][A-Za-z0-9_-]*'],[['li:nth-child(',$text,')'],'[0-9]+']] as [$way,$allowed]) {
    [$expression,$isChecked]=BrowserSelectors::expression($way);
    check($isChecked && str_contains($expression,$allowed),'a value outside of quotes: '.json_encode($way).' '.$expression);
}
// PHP writes these ones.
$printed=static fn(string $format,string $php='\sprintf($args[0], $args[1])'): array=>(new BrowserSelectors('let r = app.call(4, vec![text(@0@), x.clone()])?; page.click(&r)',[$format],[4=>'0'.$php]))->all()[0][1][0];
check($printed('p:text("%s")')===['p:text("',$text,'")'] && $printed('#a%d')===['#a',$number] && $printed('#a%05d')===[$text] && $printed('#%s%s')===[$text] && $printed('#a%d','other($args[0], $args[1])')===[$text],
    'what sprintf writes: '.json_encode($printed('p:text("%s")')));
echo "Verified the engine of each browser test and its reason\n";

// Role adapters that only fit Playwright, and why.
$adapter=static function (string $body,string $more=''): ?string {
    $file=tempnam(sys_get_temp_dir(),'adapter');
    file_put_contents($file,$more."pub async fn sign_in(app: &crate::TestApp, page: &laravel_browser::Page, helper: &str, email: Option<&str>, modules: &[&str]) -> Result<(), String> {\n$body\nOk(())\n}\n");
    try { return RoleAdapter::at($file)->gap; } finally { unlink($file); }
};
$use='use laravel_browser::playwright_rs::protocol::';
foreach ([
    ['page.playwright().close().await.unwrap();','playwright().close'],
    ['let tab = page.playwright(); tab.keyboard().press("a").await.unwrap();','playwright().keyboard'],
    ['let c = page.playwright().context().unwrap(); c.new_page().await.unwrap();','BrowserContext.new_page'],
    ['let r = page.playwright().goto("x", None).await.unwrap().unwrap(); r.status();','Response.status'],
    ['if let Some(r) = page.playwright().goto("x", None).await.unwrap() { r.ok(); }','Response.ok'],
    ['page.playwright().goto("x", None).await.unwrap().map(|r| r.status());','Response.status'],
    ['match page.playwright().goto("x", None).await { Ok(Some(answer)) if answer.ok() => {}, _ => {} }','Response.ok'],
    ['let f = |p: &laravel_browser::playwright_rs::protocol::Page| p.keyboard();','playwright().keyboard'],
    ['page.playwright().locator("a").fill("b", Some(Default::default())).await.unwrap();','Locator.fill with options'],
    ['page.playwright().locator("a").screenshot(None).await.unwrap();','Locator.screenshot'],
    ['let o = laravel_browser::playwright_rs::protocol::FillOptions::default();','protocol::FillOptions'],
    ['',"protocol::*",$use."*;\n"],
    ['','laravel_browser::Browse',"use laravel_browser::{Browse, Page};\n"],
    ['crate::helpers::login(page).await;','crate::helpers::login'],
    ['app.visit("/x").await;','TestApp.visit'],
    ['my_support::login(page).await;','a page in the arguments of my_support::login'],
    ['login(page).await;','a page in the arguments of login',"use my_support::login;\n"],
    ['for one in vec![page.playwright().locator("a")] { one.evaluate::<(),()>("x", None).await.unwrap(); }',"evaluate, on a value whose type"],
    ['let (a, b) = (page.playwright(), 1); a.pdf(None).await.unwrap();','pdf, on a value whose type'],
    ['let h = Holder { tab: page.playwright().clone() }; h.tab.pdf(None).await.unwrap();','playwright().pdf',"struct Holder { tab: laravel_browser::playwright_rs::protocol::Page }\n"],
    ['let tab = page.playwright(); let tab = tab.clone(); { let tab = 1; } tab.mouse();','playwright().mouse'],
    ['page.playwright().on_dialog(|d| async move { d.accept(None).await }).await.unwrap();','playwright().on_dialog'],
    ['let x = include_str!("a.json");','include_str!'],
    ['super::thing();','super'],
    ['match page.playwright().title().await { Err(laravel_browser::playwright_rs::Error::ServerNotFound) => {}, _ => {} }','Error::ServerNotFound'],
    ['tokio::join!(page.playwright().close(), async {});','playwright().close'],
    ['laravel_browser::playwright_rs::expect(page.playwright().locator("a")).not().to_be_visible().await.unwrap();','Expectation.not'],
    ['page.click("*css=p >> b").await;','the selector *css=p >> b'],
    ['let shown = page.playwright().locator("nav").locator(r#"p:near("a")"#).is_visible().await.unwrap_or(false);','the selector p:near("a")'],
    ['let row = 1; page.playwright().locator(&format!("#row-{row}:near({})", "b"));','the selector #row-{}:near({})'],
    ['page.click(FORM).await;','the selector css:light=p',"const FORM: &str = \"css:light=p\";\n"],
    ['app.assert_visibility(page, "p:near(b)", true).await.unwrap();','the selector p:near(b)'],
    ['type_of(page.playwright());','playwright().keyboard',"type Screen = laravel_browser::playwright_rs::protocol::Page;\nfn type_of(tab: &Screen) { tab.keyboard(); }\n"],
    ['other(app).await;','TestApp.visit',"type Second = First;\ntype First = crate::TestApp;\nasync fn other(login: &Second) { login.visit(\"/shop\").await; }\n"],
    ['let mut all = Vec::new(); all.push(page.playwright().locator("a")); all[0].bounding_box().await.unwrap();','a page in the arguments of push'],
    ['let all: Vec<_> = modules.iter().map(|s| page.playwright().locator(s)).collect(); all[0].bounding_box().await.unwrap();','Locator.bounding_box'],
    ['let one = email.is_some().then(|| page.playwright().locator("a")); one.unwrap().bounding_box().await.unwrap();','Locator.bounding_box'],
    ['let mut last = None; if email.is_some() { last = Some(page.playwright().locator("a")); } last.unwrap().bounding_box().await.unwrap();','Locator.bounding_box'],
    ['let mut last = None; let kept = &mut last; last = Some(page.playwright().locator("a")); let own = last.clone(); own.unwrap().bounding_box().await.unwrap();','Locator.bounding_box'],
    ['let mut all = [None, None]; all[0] = Some(page.playwright().locator("a")); all[0].unwrap().bounding_box().await.unwrap();','Locator.bounding_box'],
    ['let mut kept = Kept { shown: None }; kept.shown = Some(page.playwright().locator("a")); kept.shown.unwrap().bounding_box().await.unwrap();','Locator.bounding_box',"struct Kept<T> { shown: Option<T> }\n"],
    ['let find = |name| page.playwright().locator(name); find("a").bounding_box().await.unwrap();','Locator.bounding_box'],
    ['once(|| page.playwright().locator("a")).bounding_box().await.unwrap();','Locator.bounding_box',"fn once<T>(make: impl FnOnce() -> T) -> T { make() }\n"],
    ['std::iter::from_fn(|| Some(page.playwright().locator("a"))).next().unwrap().bounding_box().await.unwrap();',"bounding_box, on a value whose type"],
    ['let mut kept = None; kept.get_or_insert_with(|| page.playwright().locator("a"));','a page from the closure of get_or_insert_with'],
    ['x(page.playwright());','playwright().keyboard',"mod panel { pub type Screen = laravel_browser::playwright_rs::protocol::Page; }\nfn x(t: &panel::Screen) { t.keyboard(); }\n"],
    ['x(page.playwright());','playwright().keyboard',"mod panel { pub type Screen = laravel_browser::playwright_rs::protocol::Page; }\nuse panel::Screen as Own;\nfn x(t: &Own) { t.keyboard(); }\n"],
    ['let mut all = vec![None]; *all.last_mut().unwrap() = Some(page.playwright().locator("a")); all.pop().unwrap().bounding_box().await.unwrap();','Locator.pop'],
    ['let kept = std::sync::Mutex::new(None); *kept.lock().unwrap() = Some(page.playwright().clone()); kept.lock().unwrap().keyboard();','playwright().keyboard'],
    ['let mut m = std::collections::HashMap::new(); *m.entry("a").or_insert(None) = Some(page.playwright().clone()); m.entry("a").or_insert(None).unwrap().keyboard();','playwright().keyboard'],
    ['let mut l = None; *l.as_mut().map(Box::as_mut).unwrap() = Some(page.playwright().locator("a"));','a page kept in l'],
    ['let mut l = None; std::mem::replace(&mut l, Some(page.playwright().locator("a"))); l.unwrap().bounding_box().await.unwrap();','a page that replace puts in l'],
    ['let mut l = None; find(page, &mut l); l.unwrap().bounding_box().await.unwrap();','a page that find puts in l',"use laravel_browser::playwright_rs::protocol::Locator;\nfn find(page: &laravel_browser::Page, to: &mut Option<Locator>) { *to = Some(page.playwright().locator(\"a\")); }\n"],
    ['modules.iter().fold(page.playwright().locator("a"), |l, s| { l.bounding_box(); l.locator(s) });','Locator.bounding_box'],
    ['page.playwright().locator(concat!("p", ":near(b)")).click(None).await.unwrap();','the selector p:near(b)'],
    ['page.click(concat!("li:nth-child(", 2, ") ", concat!("p", ":near(b)"))).await;','the selector li:nth-child(2) p:near(b)'],
    ['page.click(&("p:near(b)".to_string())).await;','the selector p:near(b)'],
    ['let c = page.playwright().context().unwrap(); c.clear_cookies(ClearCookiesOptions::default().name_regex("^cart_", "")).await.unwrap();','ClearCookiesOptions::name_regex',$use."ClearCookiesOptions;\n"],
    ['let make = Some((async || { page.playwright().locator("a") })); let loc = make.unwrap()().await; loc.bounding_box().await.unwrap();','bounding_box'],
    ['let make = Some(|| page.playwright().locator("a")); make.unwrap()().bounding_box().await.unwrap();','bounding_box'],
    ['apply(&|| page.playwright().locator("a")).bounding_box().await.unwrap();','bounding_box',"fn apply<T>(make: &dyn Fn() -> T) -> T { make() }\n"],
    ['apply(&mut (|| page.playwright().locator("a"))).bounding_box().await.unwrap();','bounding_box',"fn apply<T>(make: &mut dyn FnMut() -> T) -> T { make() }\n"],
    ['let make = &|| page.playwright().locator("a"); make().bounding_box().await.unwrap();','bounding_box'],
    ['let make = unsafe { || page.playwright().locator("a") }; make().bounding_box().await.unwrap();','bounding_box'],
    ['Fn(page.playwright().locator("a")).bounding_box().await.unwrap();','bounding_box',"fn Fn<T>(item: T) -> T { item }\n"],
    ['let make = ((|| page.playwright().locator("a"))); make().bounding_box().await.unwrap();','bounding_box'],
    ['let make = Some({ let at = "a"; move || page.playwright().locator(at) }); make.unwrap()().bounding_box().await.unwrap();','bounding_box'],
    ['page.click((concat!("p", ":near(b)")).to_string().as_str()).await;','the selector p:near(b)'],
    ['let slot = Slot { value: page.playwright().locator("a") }; slot.value.bounding_box().await.unwrap();','a page in the field value of Slot',"struct Slot<T> { value: T }\nenum Way { Cell { value: u32 } }\n"],
    ['let slot = Slot { value: Some(page.playwright().locator("a")) }; slot.value.unwrap().bounding_box().await.unwrap();','a page in the field value of Slot',"struct Slot<T> { value: Option<T> }\n"],
    ['let value = page.playwright().locator("a"); let slot = Slot::<_> { value }; slot.value.bounding_box().await.unwrap();','a page in the field value of Slot',"struct Slot<T> { value: T }\n"],
    ['let n = 1; let slot = Slot { value: Some(page.playwright().locator("a")), size: n as u32 }; slot.value.unwrap().bounding_box().await.unwrap();','a page in the field value of Slot',"struct Slot<'a, T: Clone> { value: Option<T>, size: u32 }\n"],
    ['let slot = Slot(page.playwright().locator("a")); slot.0.bounding_box().await.unwrap();','a page in the field 0 of Slot',"struct Slot<T>(T);\n"],
    ['x(page.playwright());','playwright().keyboard',"type A = B;\ntype B = C;\ntype C = laravel_browser::playwright_rs::protocol::Page;\nfn x(t: &A) { t.keyboard(); }\n"],
] as $row) {
    [$body,$reason]=$row;
    $gap=$adapter($body,$row[2] ?? '');
    check($gap!==null && str_contains($gap,"the role adapter uses ") && str_contains($gap,$reason),"an adapter with $reason: ".json_encode($gap));
}
check($adapter('page.click("#a").await;')===null,'an adapter that fits');
// A module of another file keeps its visibility, whose `crate` is not the path of anything.
$folder=sys_get_temp_dir().'/adapter-'.getmypid();
mkdir($folder,0700);
file_put_contents("$folder/other.rs","pub(crate) fn two() -> u32 { 2 }\n");
file_put_contents("$folder/roles.rs","#[path = \"other.rs\"]\npub(crate) mod other;\npub async fn sign_in(app: &crate::TestApp, page: &laravel_browser::Page, helper: &str, email: Option<&str>, modules: &[&str]) -> Result<(), String> { other::two(); Ok(()) }\n");
$from=getcwd();
chdir($folder);
$one=RoleAdapter::at("$folder/roles.rs");
chdir($from);
check($one->gap===null && preg_match('/pub\s*\(\s*crate\s*\)\s*mod other\s*\{/',$one->source)===1 && preg_match('/pub\s*\(\s*crate\s*\)\s*fn two/',$one->source)===1 &&
    !str_contains($one->source,' as crate'),'a visibility of the crate stays: '.$one->gap.$one->source);
array_map(unlink(...),glob("$folder/*"));
rmdir($folder);
check($adapter('apply(&|at| page.playwright().locator(at)).click(None).await.unwrap(); let n = twice(|n| n + 1);',"fn apply<T>(make: &dyn Fn(&str) -> T) -> T { make(\"a\") }\nfn twice(add: impl Fn(u32) -> u32) -> u32 { add(add(1)) }\n")===null,'an adapter with helpers that take closures');
check($adapter('let row = 1; page.click(&format!("#row-{row} >> text=\"{}\"", "a")).await; page.click(FORM).await; page.click(helper).await;',"const FORM: &str = \"form\";\n")===null,'an adapter with selectors that fit');
foreach ([
    ['page.playwright().locator("li").locator("nth=0").click(None).await.unwrap();'],
    ['page.playwright().locator("li").locator("visible=true").click(None).await.unwrap();'],
    ['let n = 2; page.click(&format!("tr:nth-child({n}) a")).await; page.click(&format!("li >> nth={n}")).await;'],
    ['page.click(&format!("button:has-text({helper:?})")).await; page.click(&format!("{helper} {}", "a")).await;'],
    ['go(page, "a").await;',"async fn go(page: &laravel_browser::Page, sel: &str) { page.click(sel).await; }\nfn other() { let sel = \"p:near(b)\"; }\n"],
    ['let mut sel = "p:near(b)"; sel = "a"; page.click(sel).await;'],
    ['let all: Vec<_> = modules.iter().map(|s| page.playwright().locator(s)).collect(); all[0].click(None).await.unwrap();'],
    ['let mut last = None; for s in modules { last = Some(page.playwright().locator(s)); } last.unwrap().click(None).await.unwrap();'],
    ['let c = "button"; let tab = page.playwright(); tab.locator(&format!("role={c}")); tab.locator(&format!("role={c}[name={c:?}]")); tab.locator(&format!("internal:role={c}[name=\\"A\\"i]"));'],
    ['let c = "x"; let tab = page.playwright(); tab.locator(&format!("role=checkbox[{c}]")); tab.locator(&format!("p:dir({c})")); tab.locator(&format!("role={c}[level={}]", 2)); tab.locator(&format!("role=menu{c}"));'],
    ['let mut all = vec![None]; *all.last_mut().unwrap() = Some(page.playwright().locator("a"));'],
    ['let kept = std::sync::Mutex::new(None); *kept.lock().unwrap() = Some(page.clone());'],
    ['let mut m = std::collections::HashMap::new(); *m.entry("a").or_insert(None) = Some(page.clone());'],
    ['let kept = tokio::sync::Mutex::new(None); *kept.lock().await = Some(page.clone());'],
    ['let mut t = page.playwright().locator("a"); t = if email.is_some() { t.first() } else { t.last() }; t.click(None).await.unwrap();'],
    ['tokio::select! { _ = page.click("a") => {} }'],
    ['for (at, link) in modules.iter().map(|s| page.playwright().locator(s)).enumerate() { link.click(None).await.unwrap(); at.to_string(); }'],
    ['let all: Vec<_> = modules.iter().map(|s| page.playwright().locator(s)).rev().collect(); for (at, l) in all.iter().enumerate() { at.min(1); l.first(); }'],
    ['let all: Vec<_> = modules.iter().map(|s| page.playwright().locator(s)).collect(); let names: Vec<_> = all.iter().enumerate().map(|(at, l)| { l.first(); at.to_string() }).collect(); names.join(",");'],
    ['let found = Found::Ok(page.playwright().locator("a")); found.unwrap().click(None).await.unwrap(); Found::Err(String::new()).ok();',"type Found = Result<laravel_browser::playwright_rs::protocol::Locator, String>;\n"],
    ['let last = modules.iter().fold(page.playwright().locator("a"), |l, s| l.locator(s)); last.click(None).await.unwrap();'],
    ['let mut seen = false; seen = seen || page.playwright().locator("a").is_visible().await.unwrap(); assert!(seen);'],
    ['let shown = page.playwright().url(); assert!(modules.iter().any(|name| shown.contains(name) && shown == helper));'],
    ['page.click(concat!("li:nth-child(", 2, ")")).await; page.click(concat!("p ", env!("CARGO_PKG_NAME"))).await;'],
    ['let shown = page.playwright().locator("a"); let kept = Kept { shown, name: "a" }; kept.shown.click(None).await.unwrap(); Pair(page.playwright().locator("b"), 1);',"use laravel_browser::playwright_rs::protocol::Locator;\nstruct Kept<'a> { shown: Locator, name: &'a str }\nstruct Pair(Locator, u8);\nenum Way { Row(u32), Cell { at: u32 }, None }\nfn other() { let one = Way::Cell { at: 1 }; if let Way::Cell { at } = one {} }\nfn one(shown: Locator) -> Locator { shown }\n"],
    ['let row = Row { at: page.playwright().locator("a").count().await.unwrap() as u32, name: "a".into() }; let Row { at: n, .. } = row; n.max(1); let way = Way::Cell { at: page.playwright().locator("a").count().await.unwrap() as u32 };',"struct Row { at: u32, name: String }\nenum Way { Cell { at: u32 }, None }\n"],
    ['let Pair(l, n) = pair(page); let Num(a, b) = Num(1, 2); if let Num(a, _) = Num(1, 2) {} for Row { at: n, .. } in rows() {} match Num(1, 2) { Num(a, b) => {} }',"use laravel_browser::playwright_rs::protocol::Locator;\nstruct Pair(Locator, u8);\nstruct Num(u32, u32);\nstruct Row { at: u32, name: String }\nfn rows() -> Vec<Row> { vec![] }\nfn pair(page: &laravel_browser::Page) -> Pair { Pair(page.playwright().locator(\"a\"), 1) }\n"],
    ['let once = laravel_browser::playwright_rs::protocol::FetchOptions::builder().max_retries(1).build();'],
] as $row) check(($gap=$adapter(...$row))===null,"an adapter that fits: $row[0] $gap");
// Each level is read once: 60 of them would never end.
$started=hrtime(true);
check($adapter('let n = '.str_repeat('same(',60).'1'.str_repeat(')',60).'; let m = '.str_repeat('Some(',60).'1'.str_repeat(')',60).'; let k = '.str_repeat('n.max(',60).'1'.str_repeat(')',60).'; '.str_repeat('run(async || { ',60).'1'.str_repeat(' }).await',60).';',"fn same<T>(one: T) -> T { one }\nasync fn run(work: impl AsyncFnOnce() -> u8) -> u8 { work().await }\n")===null && hrtime(true)-$started<5e9,'an adapter with nested calls');
check($adapter('page.playwright().set_default_navigation_timeout(90_000.0).await;')===null,'an adapter with a limit to navigate');
foreach (['#[allow(dead_code)]','#[expect(clippy::unused_async, reason = "one")]','#[cfg(any(unix, windows))]','#[doc = "Signs in (a role)"]','#![allow(dead_code)]'] as $attribute) {
    check($adapter('page.click("#a").await;',"$attribute\nfn other() {}\n")===null,"an adapter with $attribute");
}
// The panel's own tab: only when nothing that a test on this engine runs can open it.
$panel=static fn(string $name): string=>"pub async fn $name(app: &crate::TestApp, email: &str) -> Result<(), String> {\nlet login = app.visit(\"/login\").await;\nlogin.fill(\"#email\", email).await;\nOk(())\n}\n";
check($adapter('page.click("#a").await;',$panel('prepare_panel_admin'))===null,'an adapter that prepares a panel');
foreach ([['prepare_panel_admin(app, "a").await?;','prepare_panel_admin'],['other(app, "a").await?;','other'],['app.visit("/x").await;','prepare_panel_admin']] as [$body,$name]) {
    check(str_contains((string)$adapter($body,$panel($name)),'TestApp.visit'),"a second tab of $name: $body");
}
foreach (['browser_roles'=>true,'operations'=>false,'shapes'=>false,'served_roles'=>false] as $name=>$hasStatics) {
    $one=RoleAdapter::at(__DIR__."/fixtures/roles/$name.rs");
    check($one->gap===null && $one->hasStatics===$hasStatics && !str_contains($one->source,'laravel_browser::') && !str_contains($one->source,'crate::'),"the adapter $name fits: ".$one->gap);
}
echo "Verified which role adapters fit the direct engine\n";

// Code of the project that takes the page: which tests are Rust whole, and why the others are not.
$bodies=__DIR__.'/fixtures/bodies';
putenv('LARAVEL_TEST_BROWSER_SERVER=case');
putenv("LARAVEL_TEST_BROWSER_HELPERS=$bodies/tests/Pest.php");
$ownNames=getenv('LARAVEL_TEST_PROJECT_NAMES');
putenv("LARAVEL_TEST_PROJECT_NAMES=$bodies/names.json");
$body=static function (string $code) use ($bodies): array {
    [$report,$rust]=translatePest("<?php\nuse App\\Models\\{Order, User};\nit('one', function () {\n$code\n});\n",filename:"$bodies/tests/Browser/MethodsTest.php");
    $row=$report['cases'][0];
    return [$row['page_reason'] ?? (($row['status'] ?? null)==='generated' ? null : $row['reason']),$rust,$report['cases']];
};
foreach ([
    'visit("/wizard/1"); $this->completeWizard(visit("/wizard/1"));',
    '$p = $this->openOrders(); $q = $this->askHelp($p, false); $q->assertSee("a"); $p->assertSee("b");',
    '$page = visit($this->portalUrl("/orders/".Order::query()->value("id"))); $page->assertSee("a");',
    '$look = function ($page) { $page->assertVisible("#a"); }; $page = visit("/"); $look($page);',
    'Order::query()->exists() || $this->order("Lamp"); visit("/orders")->assertSee("Lamp");',
    // Its parent has a method of that name, which it calls.
    '$this->seesTitle(visit("/orders"))->assertPathIs("/orders");',
] as $code) check(($got=$body($code))[0]===null && str_contains($got[1],'browser.visit'),"Rust whole: $code: ".$got[0]);
// toThrow() reads the class of the exception: the try of the method stays, with Playwright's page in it.
foreach ([
    '$user = $this->member("a@example.test"); expect(fn () => $this->sendSignIn($page, $user))->toThrow(RuntimeException::class, "the shop answered");'=>['PHPUnit\\\\Framework\\\\ExpectationFailedException','nobody signed in: '],
    'expect(fn () => $this->mustBeAt($page, "/a"))->toThrow(LogicException::class);'=>['RuntimeException','the order is not at ['],
] as $code=>[$caught,$text]) {
    [$report,$rust]=translatePest("<?php\nuses(Tests\\Concerns\\TriesPages::class);\nit('one', function () {\n\$page = visit('/');\n$code\n});\n",filename:"$bodies/tests/Browser/TriesTest.php");
    $reason=$report['cases'][0]['page_reason'] ?? $report['cases'][0]['reason'] ?? null;
    check($reason===null && str_contains($rust,'error.classes.check("toContain",&text("'.$caught.'"))?') && str_contains($rust,"text(\"$text\")"),"the exception of a method in a try: $code: $reason");
}
// The page opens at the first look of the run that has one, after what PHP does until then: `w` is a write of the test, `v`
// where it opens, and `if` before them says that only some runs get there.
$is='Order::query()->exists()'; $write='Order::query()->create([]);'; $see='$page->assertSee("a");';
foreach ([
    "if ($is) { $see }"=>'if v',
    "if ($is) { $see } $write $see"=>'if vwv',
    "if ($is) { $see } else { $write $see }"=>'if vwv',
    "if ($is) { $see } if ($is) { $see }"=>'if vv',
    "\$t = $is && \$page->script('1'); expect(\$t)->toBeTrue();"=>'if v',
    "\$t = $is || \$page->script('1'); expect(\$t)->toBeTrue();"=>'if v',
    "if ($is) { $write } elseif (\$page->text('h1') === 'x') { $write } else { $see } $see"=>'if wvwvv',
    "\$t = $is ? \$page->text('h1') : 'x'; expect(\$t)->toBe('x');"=>'if v',
    "\$t = Order::query()->value('a') ?? \$page->text('h1'); expect(\$t)->toBe('x');"=>'if v',
    "\$t = match ($is) { true => 'x', default => \$page->text('h1') }; expect(\$t)->toBe('x');"=>'if v',
    "foreach (Order::query()->get() as \$order) { $see } $see"=>'if vv',
    // Every run looks at it.
    "$write $see"=>'wv',
    "if (\$page->text('h1') === 'x') { $write } $see"=>'vw',
] as $code=>$expected) {
    [$reason,$rust]=$body("\$page = visit('/record'); $code");
    preg_match('/_setup_checks = .*?without_checks/s',$rust,$test);
    preg_match_all('/app\.call\(\d+, vec!\[Array|browser\.visit\(/',$test[0] ?? '',$steps);
    $order=(str_contains($test[0] ?? '','if _open_') ? 'if ' : '').implode('',array_map(static fn($step)=>$step[0]==='a' ? 'w' : 'v',$steps[0]));
    check($reason===null && $order===$expected,"when the page opens: $code: $reason $order, not $expected");
}
// The openings of one page are one tab, also inside of a loop.
$engine=getenv('LARAVEL_TEST_BROWSER_ENGINE');
putenv('LARAVEL_TEST_BROWSER_ENGINE=direct');
foreach ([
    "\$page = visit('/record'); if ($is) { $see } $see"=>null,
    "\$page = visit('/record'); foreach (Order::query()->get() as \$order) { $see } $see"=>null,
    "foreach (Order::query()->get() as \$order) { \$page = visit('/record'); if ($is) { $see } }"=>'a second tab',
    "\$page = visit('/record'); if ($is) { $see } \$other = visit('/orders'); \$other->assertSee('a');"=>'a second tab',
] as $code=>$expected) {
    [$reason,$rust,$cases]=$body($code);
    check($reason===null && str_contains($rust,'if _open_') && ($cases[0]['engine_reason'] ?? null)===$expected,"the tabs of $code: $reason ".($cases[0]['engine_reason'] ?? 'direct').", not $expected");
}
putenv('LARAVEL_TEST_BROWSER_ENGINE'.($engine===false ? '' : "=$engine"));
[,$rust]=$body("\$page = visit('/orders/'.Order::query()->value('id')); \$t = $is && \$page->script('1'); expect(\$t)->toBeTrue();");
check(preg_match('/let _address_(\d+) = \(.*\)\.to_owned\(\);.*&& \(\{\s*if _open_\1\.is_none\(\) \{\s*let page = browser\.visit\w*\(&_address_\1\)/s',$rust)===1,'the right side of && opens the address of visit()');
$late=static fn(string ...$rows): string=>implode("\n",(new ReflectionMethod(BrowserCompiler::class,'lateVisits'))->invoke(null,
    ['let page = browser.visit("/").await;','let _pest_desktop = browser.pest_desktop(&page).await?;',...$rows],[],1));
// The first of two tests that share a page leaves it open, also when nothing of it looked.
check(substr_count($late('if (_result_1).truthy() {','browser_click(&page, "a").await?;','}','retained.set(page.playwright().clone())?;'),'if _open_0.is_none() {')===2,'the page that the next test takes');
// An arm without a block, and a condition in one row, have no place for the page.
foreach ([['let _x = match _result_1 {','Null => text(&page.url()),','found => found };'],['let _x = Bool((_result_1).truthy() && (text(&page.url())).truthy());']] as $rows) {
    try { $written=$late(...$rows); } catch (DomainException) { $written=null; }
    check($written===null,"a page without a place to open: $written");
}
foreach ([
    ['$page = visit("/"); $this->countDown($page, 1); $page->assertSee("a");','recursive'],
    ['$page = visit("/"); if ($this->order("a")->exists) { $page = visit("/orders"); } $page->assertSee("a");','a page that opens inside of a branch'],
    ['$page = visit("/"); $page->inDarkMode()->assertSee("a");','inDarkMode'],
    ['$page = visit("/"); $this->nobodyHasThis($page); $page->assertSee("a");','unknown variable'],
    ['$look = fn ($page) => $page->assertVisible("#a"); visit("/");','no assertions'],
    ['$n = 1; $page = visit("/"); $add = function () use ($page, &$n) { $page->assertSee("a"); ++$n; }; $add(); $page->assertSee("b");','changes a variable of the test'],
] as [$code,$reason]) check(str_contains((string)($got=$body($code))[0],$reason) && !str_contains($got[1],'mod pest_cases_'),"stays in PHP: $code: ".$got[0]);
[,,$rows]=$body('$page = visit("/"); $this->countDown($page, 1); $page->assertSee("a");');
check(str_starts_with(pageSummary($rows),"Browser tests: 0 are Rust whole, 1 keep their body in PHP\n  1 in PHP: recursive"),'the summary says why');
check(substr_count(pageSummary([...$rows,['status'=>'generated','line'=>1]]),"1 are Rust whole, 1 keep")===1,'the summary counts both');
// A URL of the project is asked against the hosts that the names have.
check(str_contains($body('visit($this->portalUrl())->assertSee("a");')[1],"Project::address("),'hosts of the names file');
// A host with a port is the project's own frontend: its methods go in as any other.
$own=$body('$page = visit($this->frontendUrl("/a")); $this->signInThroughFrontend($page); $page->assertSee("a");');
check($own[0]===null && str_contains($own[1],"Project::address(") && !str_contains($own[1],'browser_roles') && !str_contains($own[1],'visit_frontend('),'a frontend of the project: '.$own[0]);
putenv('LARAVEL_TEST_PROJECT_NAMES');
[,$folders]=translatePest((string)file_get_contents("$bodies/tests/Browser/FoldersTest.php"),filename:"$bodies/tests/Browser/FoldersTest.php");
check(str_contains($folders,'mod pest_pages_') && substr_count($folders,'dir.0.join("project.php")')===substr_count($folders,'dir.0.join("bindings.php"),'),'the hooks of a folder have their runtime without hosts');
putenv('LARAVEL_TEST_BROWSER_SERVER');
check(pageSummary($rows)===null,'only a server for each case holds pages in PHP');
putenv('LARAVEL_TEST_BROWSER_HELPERS');
putenv($ownNames===false ? 'LARAVEL_TEST_PROJECT_NAMES' : "LARAVEL_TEST_PROJECT_NAMES=$ownNames");
echo "Verified which browser tests Rust has whole\n";
