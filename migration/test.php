<?php
declare(strict_types=1);
function check(bool $value,string $message) { if (!$value) throw new RuntimeException($message); }
$dir=sys_get_temp_dir().'/pest-ast-'.bin2hex(random_bytes(6));
mkdir($dir,0700);
try {
    $examples=[
        ['literal', 'it("ok",function(){visit("/")->assertSee("A")->assertDontSee("B");});',0,1],
        ['dynamic', 'it("dynamic",function(){visit("/")->assertSee($s);});',2,0],
        ['partial', 'it("partial",function(){visit("/")->assertSee("A")->unsupportedAction();});',2,0],
        ['side effect', 'file_put_contents("'.$dir.'/executed","x");it("bad",function(){visit("/")->assertSee("A");});',2,0],
        ['hooks', 'beforeEach(function(){seed();});it("bad",function(){visit("/")->assertSee("A");});',2,0],
        ['dataset', 'it("bad",function(){visit("/")->assertSee("A");})->with("data");',2,0],
        ['invalid', 'it("broken"',2,0],
        ['mixed', 'test("good",function(){visit("/")->assertSee("ok");});test("bad",function(){factory();});',2,1],
        ['foreign', 'it("bad",function(){visit("https://example.org")->assertSee("A");});',2,0],
        ['empty','it("no assert",function(){visit("/")->press("A");});',2,0],
    ];
    foreach($examples as $i=>[$label,$php,$status,$count]){
        $file="$dir/case$i.php"; $out="$dir/case$i.rs";
        file_put_contents($file,"<?php ".$php);
        $proc=proc_open([PHP_BINARY,__DIR__.'/migrate.php',$file,$out],[1=>['file','/dev/null','w']],$pipes);
        check(proc_close($proc)===$status,$label);
        check(!file_exists("$dir/executed"),'source executed');
        $json=json_decode(file_get_contents("$out.json"),true,flags:JSON_THROW_ON_ERROR);
        check(count($json['cases'])-$json['review']===$count,$label);
        check(is_file($out)===($count>0),$label);
        echo "ok $label\n";
    }
    // A function that gives a value before the first page of the file, and the page in a function and in a method of the
    // test case, by a relative path as by a whole one.
    mkdir("$dir/shop/app",0700,true);
    mkdir("$dir/shop/tests/Browser",0700,true);
    file_put_contents("$dir/shop/tests/ShopCase.php","<?php\nnamespace Tests;"."\n".'abstract class ShopCase extends \Illuminate\Foundation\Testing\TestCase { protected function seeTotal($page, string $total): void { $page->assertSee($total); } }');
    file_put_contents("$dir/shop/tests/Pest.php",'<?php uses(Tests\ShopCase::class)->in("Browser"); function openShop($page): void { $page->assertSee("Shop"); } function shopTotal(): string { return "10"; }');
    file_put_contents("$dir/shop/tests/Browser/ShopTest.php",'<?php it("sees the total",function(){$total=shopTotal();$page=visit("/");openShop($page);$this->seeTotal($page,$total);});');
    foreach (['tests/Browser/ShopTest.php',"$dir/shop/tests/Browser/ShopTest.php"] as $i=>$file) {
        $proc=proc_open([PHP_BINARY,__DIR__.'/migrate.php',$file,"$dir/shop$i.rs"],[1=>['file','/dev/null','w'],2=>['file',"$dir/errors",'w']],$pipes,"$dir/shop",
            ['LARAVEL_TEST_BROWSER_SERVER'=>'case','LARAVEL_TEST_BROWSER_HELPERS'=>'tests/Pest.php']+getenv());
        proc_close($proc);
        $row=json_decode((string)@file_get_contents("$dir/shop$i.rs.json"),true)['cases'][0] ?? [];
        check(($row['status'] ?? null)==='generated' && !isset($row['page']),"the code of the project that takes the page: $file ".json_encode($row));
    }
    // A method that calls the one of its parent with its own name doesn't call itself, and the page stays in Rust.
    mkdir("$dir/shop/tests/Sale");
    file_put_contents("$dir/shop/tests/SaleCase.php","<?php\nnamespace Tests;"."\n".'abstract class SaleCase extends ShopCase { protected function seeTotal($page, string $total): void { parent::seeTotal($page, "Sale"); $page->assertSee($total); } }');
    file_put_contents("$dir/shop/tests/Pest.php",'<?php uses(Tests\SaleCase::class)->in("Sale");');
    file_put_contents("$dir/shop/tests/Sale/SaleTest.php",'<?php it("sees the total of the sale",function(){$this->seeTotal(visit("/"),"10");});');
    $proc=proc_open([PHP_BINARY,__DIR__.'/migrate.php','tests/Sale/SaleTest.php',"$dir/sale.rs"],[1=>['file','/dev/null','w'],2=>['file',"$dir/errors",'w']],$pipes,"$dir/shop",
        ['LARAVEL_TEST_BROWSER_SERVER'=>'case','LARAVEL_TEST_BROWSER_HELPERS'=>'tests/Pest.php']+getenv());
    proc_close($proc);
    $row=json_decode((string)@file_get_contents("$dir/sale.rs.json"),true)['cases'][0] ?? [];
    check(($row['status'] ?? null)==='generated' && !isset($row['page']),'a method that calls the one of its parent: '.json_encode($row));
    $sale=(string)file_get_contents("$dir/sale.rs");
    check(str_contains($sale,'"Sale"') && str_contains($sale,'"10"'),'both methods see their total');
    require_once __DIR__.'/junit.php';
    require_once __DIR__.'/rows.php';
    require_once __DIR__.'/outline.php';
    require_once __DIR__.'/source.php';
    try { $left=rustFile('tests/../../src/ExampleTest.php'); } catch (RuntimeException) { $left=null; }
    check($left===null && rustFile('tests/Feature/UserTest.php')==='Feature/UserTest.rs','a Rust file outside of the tests');
    $name = static fn(string $name): string => $name;
    $steps = new RustSteps($name,$name);
    $lowered = $steps->apply('let ok = php!(app, "$args[0]->assertOk()", response)?;'
        .'let created = php!(app, "$args[0]->assertCreated()", response)?;');
    [$body,$declarations] = $steps->finish($lowered,$name,$name);
    check(str_contains($body,'response.as_php().assert_ok().now()') &&
        str_contains($body,'response.as_php().assert_created().now()') &&
        str_contains($declarations,'assert_ok();') && str_contains($declarations,'assert_created();'),
        'PHP status methods must use the bridge when they return a value');
    mkdir("$dir/tests");
    mkdir("$dir/src");
    $sample = '<?php it("same",function(){visit("/")->assertSee("A");});';
    file_put_contents("$dir/src/ATest.php", '<?php it(');
    file_put_contents("$dir/src/BTest.php", $sample);
    file_put_contents("$dir/src/CTest.php", $sample."\n");
    $proc = proc_open([PHP_BINARY,__DIR__.'/batch.php','src','grouped','--combined','.'], [], $pipes, $dir);
    check(proc_close($proc) === 2, 'invalid source must require review');
    $manifest = json_decode(file_get_contents("$dir/tests/grouped.rs.json"), true, flags: JSON_THROW_ON_ERROR);
    check($manifest['review'] === 1 && count($manifest['cases']) === 3, 'per-file parser state');
    check(substr_count(file_get_contents("$dir/tests/grouped.rs"),'pub struct ServiceException')===1,'one runtime for the files of a program');
    // A process without room for its answer gives none, and the file is translated here.
    require_once __DIR__.'/jobs.php';
    if (function_exists('pcntl_fork') && function_exists('posix_setrlimit')) {
        file_put_contents("$dir/one.php",'<?php');
        file_put_contents("$dir/two.php",'<?php');
        $jobs=getenv('LARAVEL_TEST_JOBS');
        putenv('LARAVEL_TEST_JOBS=2');
        $apart=doneApart(["$dir/one.php","$dir/two.php"],static function (string $path): array {
            if (str_ends_with($path,'one.php')) return ['small'];
            pcntl_signal(SIGXFSZ,SIG_IGN);
            posix_setrlimit(POSIX_RLIMIT_FSIZE,1000,1000);
            return [str_repeat('a',5000)];
        });
        putenv($jobs===false ? 'LARAVEL_TEST_JOBS' : "LARAVEL_TEST_JOBS=$jobs");
        check($apart("$dir/one.php")===['small'] && $apart("$dir/two.php")===null,'an answer that was not written whole');
        unlink("$dir/one.php");
        unlink("$dir/two.php");
    }
    // Each file is a program of its own, also when other processes translate them.
    mkdir("$dir/apart");
    foreach (['A','B','C'] as $name) file_put_contents("$dir/apart/{$name}Test.php",$sample."\n// $name\n");
    $proc=proc_open([PHP_BINARY,__DIR__.'/batch.php','apart','apart'],[],$pipes,$dir,['LARAVEL_TEST_JOBS'=>'2']+getenv());
    check(proc_close($proc)===0,'files translated apart');
    check(count($apart=glob("$dir/tests/apart_*.rs"))===3,'one program for each file');
    foreach ($apart as $file) check(str_contains($code=file_get_contents($file),'mod pest_cases_') && !str_contains($code,'use super::pest_runtime_'),'a program of one file has its runtime');
    array_map(unlink(...),[...glob("$dir/apart/*"),...glob("$dir/tests/apart_*")]);
    rmdir("$dir/apart");
    // Rows share their function when a value is all that differs, whatever is in its text.
    $row=static fn(int $n,string $value,string $rest='')=>"pub(super) async fn pest_1_a_row_$n(browser: TestApp) -> Result<()> {\n    // it's\n    let _dataset_0 = $value;\n$rest    Ok(())\n}\n";
    $folded=foldRows($row(1,'text("a; \"b\"")').$row(2,'Null').$row(3,'text("a; \"b\"")'));
    check(str_contains($folded,'let _dataset_0 = match _row { 1 | 3 => text("a; \"b\""), 2 => Null, _ =>') && substr_count($folded,'Ok(())')===1 &&
        substr_count($folded,'pest_1_a_rows(browser, ')===3,"the rows of a test share a function: $folded");
    foreach ([$row(1,'Null',"    one();\n").$row(2,'Null',"    two();\n"),$row(1,'one(); let _b = 1').$row(2,'two(); let _b = 1'),
        $row(1,'Null',"    say(r\"\nlet a = 1;\n\");\n").$row(2,'Null',"    say(r\"\nlet a = 2;\n\");\n"),$row(1,'&one()').$row(2,'&two()'),$row(1,'Null')] as $apart)
        check(foldRows($apart)===$apart,"rows that differ in more stay apart: $apart");
    // The same body of a function of the project, but for its variables, is one function.
    $helper=static fn(int $n,string $step,string $start='let _param_@ = text("a");')=>str_replace('@',(string)$n,
        "    $start\n    let _given_@_1: Value = '_given_@_1: {\n    let _result_1@ = app.call(3, vec![_param_@.clone()])?;\n    if _result_1@.truthy() { break '_given_@_1 Null; }\n    $step\n    Null };\n");
    $test=static fn(string ...$helpers)=>"pub(super) async fn pest_1(browser: TestApp) -> Result<()> {\n    let mut app = services(&browser)?;\n".implode('',$helpers)."    Ok(())\n}\n";
    $shared=SharedFunctions::of($test($helper(5,'page.click("} it\'s {").await;'),$helper(7,'page.click("} it\'s {").await;')));
    check(substr_count($shared,'app.call(3')===1 && substr_count($shared,'page.click("} it\'s {").await;')===1 && preg_match('/let _given_7_1: Value = Box::pin\((project_\w+_0)\(&mut app, _param_7\.clone\(\), &page\)\)\.await\?;/',$shared,$found)===1 &&
        str_contains($shared,"async fn $found[1](app: &mut Application, _param_2: Value, page: &laravel_browser::Page) -> Result<Value> {"),"a function of the project is written once: $shared");
    $inner='let _tried = try_page(async { return Ok(Some(Null)); }).await;';
    check(substr_count(SharedFunctions::of($test($helper(5,$inner),$helper(7,$inner))),'return Ok(Some(Null))')===1,'the end of a part is not the one of the test');
    foreach ([['one();'],['two();'],
        ['return Ok(());','return Ok(());'],["break '_other_1 Null;","break '_other_1 Null;"],['_param_@ = Null;','_param_@ = Null;'],['let page = browser.visit("/").await;','let page = browser.visit("/").await;'],
        ['_items_3.next();','_items_3.next();']] as $steps) {
        $apart=$test(...array_map(static fn($step,$i)=>$helper(5+2*$i,$step),$steps,array_keys($steps)));
        check(SharedFunctions::of($apart)===$apart,"a body that needs the test stays there: $apart");
    }
    foreach (['let mut _param_@ = text("a");','let _param_@ = Shared::new(Null);'] as $start) {
        $apart=$test($helper(5,'one();',$start),$helper(7,'one();',$start));
        check(SharedFunctions::of($apart)===$apart,"a variable that is not a value stays: $apart");
    }
    // The page of one engine is not the one of the other, and the role adapter is a module of the test.
    $two=[$helper(5,'page.click("a").await;'),$helper(7,'page.click("a").await;')];
    $direct="    #[allow(unused_imports)]\n    use on_direct::{laravel_browser, pw, TestApp};\n";
    $mixed=$test(...$two).str_replace('pest_1','pest_2',$test($direct,...$two));
    $shared=SharedFunctions::of($mixed);
    check(substr_count($shared,'page: &laravel_browser::Page')===1 && substr_count($shared,'page: &on_direct::laravel_browser::Page')===1,"each engine has its function: $shared");
    $apart=$test($helper(5,'browser_roles::sign_in(&browser, &page).await?;'),$helper(7,'browser_roles::sign_in(&browser, &page).await?;'));
    check(SharedFunctions::of($apart)===$apart,'a sign-in of the adapter stays in the test');
    $nested=static fn(int $n)=>"    let _given_{$n}_1: Value = {\n".$helper($n+100,'page.click("a").await;')."    page.click(\"b\").await;\n    _given_".($n+100)."_1 };\n";
    $shared=SharedFunctions::of($test($nested(5),$nested(7)));
    check(substr_count($shared,'page.click("a")')===1 && substr_count($shared,'page.click("b")')===1,"a function that calls a shared one is shared: $shared");
    $long=str_repeat('a \"',200_000);
    check(str_contains(foldRows($row(1,"text(\"$long\")").$row(2,'Null')),'match _row'),'a text of any length');
    $report=static fn(int $n)=>"    if std::env::var_os(\"UNIT_REPORT_CHECKS\").is_some() { eprintln!(\"case_1_$n: {} checks\", _checks.get() + ASSERTED.get()); }\n";
    check(str_contains(foldRows($row(1,'Null',$report(0)).$row(2,'one()',$report(1))),'eprintln!("case_1_{row}: {} checks", _checks.get() + ASSERTED.get(), row = _row - 1)'),'each row reports its number');
    $subset = static function (array $files) use ($dir): int {
        $cmd=[PHP_BINARY,'-d','display_errors=stderr',__DIR__.'/batch.php','src','selected','--combined','.','--only-files',json_encode($files)];
        return proc_close(proc_open($cmd,[2=>['file',"$dir/errors",'w']],$pipes,$dir));
    };
    check($subset(['src/../src/BTest.php'])!==0 && !file_exists("$dir/tests/selected.rs"),'reject paths absent from the source inventory');
    check($subset(['src/BTest.php'])===0,'compile only the requested file');
    $selected=json_decode(file_get_contents("$dir/tests/selected.rs.json"),true,flags:JSON_THROW_ON_ERROR);
    check($selected['filtered'] && array_keys($selected['sources'])===['src/BTest.php'] &&
        $selected['cases']===array_values(array_filter($manifest['cases'],fn ($r)=>$r['file']==='src/BTest.php')),
        'filtered suites keep the same names, source hashes and line numbers');
    $reuse = static function () use ($dir): int {
        $cmd = [PHP_BINARY,'-d','display_errors=stderr',__DIR__.'/batch.php','src','grouped','--combined','.','--reuse'];
        return proc_close(proc_open($cmd, [2=>['file',"$dir/errors",'w']], $pipes, $dir));
    };
    $suite = "$dir/tests/grouped.rs";
    touch($suite, 1234567890);
    check($reuse() === 2, 'reused suite must preserve review status');
    clearstatcache();
    check(filemtime($suite) === 1234567890, 'unchanged suite was rewritten');
    $xml = "$dir/report.xml";
    file_put_contents($xml, '<testsuite><testcase name="it same" file="src/CTest.php"/><testcase name="it same" file="src/BTest.php"/></testsuite>');
    $results = pestResults($manifest, $xml, $dir);
    check(count($results) === 2 && !in_array(false,$results,true), 'duplicate labels across files');
    file_put_contents("$dir/src/CTest.php", $sample);
    try {
        pestResults($manifest, $xml, $dir);
        throw new RuntimeException('accepted changed file');
    } catch (RuntimeException $error) {
        check(str_contains($error->getMessage(),'Unexpected source'), 'source hash mismatch');
    }
    check($reuse() !== 2 && str_contains(file_get_contents("$dir/errors"), 'Suite differs'), 'accepted stale manifest');
    file_put_contents("$dir/src/CTest.php", $sample."\n");
    file_put_contents($suite, '// local edit');
    check($reuse() !== 2 && file_get_contents($suite) === '// local edit' &&
        str_contains(file_get_contents("$dir/errors"), 'Suite differs'), 'overwrote a local edit');
    echo "ok grouped migration\n";
    require_once __DIR__.'/audit.php';
    $scenario = <<<'SOURCE'
<?php
test('browser flow',function(): void {
    $screen = visit('/start');
    $screen->navigate('/shop?tab=1')->assertVisible('input[type="search"]');
    $screen->assertEnabled('input[type="search"]')->fill('input[type="search"]','strawberry');
    $screen->click('internal:role=button[name="Search"i]')->assertMissing('#pending');
    expect($screen->text('#result'))->toContain('berry')
        ->and($screen->url())->toEndWith('tab=1')
        ->and($screen->text('#result'))->not->toStartWith('out');
});
SOURCE;
    [$plan,$rust] = translatePest($scenario);
    check($plan['review']===0 && $plan['cases'][0]['assertions']===6,'browser assertion count');
    check(str_contains($rust,'page.visit("/shop?tab=1").await;') &&
        str_contains($rust,'page.click("internal:role=button[name=\"Search\"i]")') &&
        str_contains($rust,'browser.assert_visibility(&page, "#pending", false)') && str_contains($rust,'.text_content().await'),'browser actions');
    // Ignore source locations and how adjacent actions batch their counters.
    $basePage = <<<'SOURCE'
<?php
namespace Tests\Pages;
use Pest\Browser\Api\PendingAwaitablePage;
abstract class Form {
    public function __construct(protected readonly PendingAwaitablePage $page) {}
    protected static function role(string $label): string {
        return 'internal:role=button[name="'.$label.'"i]';
    }
    protected static function selector(string $label): string {
        return self::role($label);
    }
    protected function enter(string $field, string $input): static {
        $this->page->assertVisible($field);
        $this->page->assertEnabled($field)->fill($field,$input);
        return $this;
    }
}
SOURCE;
    $shopPage = <<<'SOURCE'
<?php
namespace Tests\Pages;
final class Shop extends Form {
    private const FIELD = 'input[type="search"]';
    public function open(string $tab='1'): static {
        $this->page->navigate('/shop?tab='.$tab);
        return $this;
    }
    public function search(string $input): static {
        return $this->enter(self::FIELD,$input);
    }
    public function submit(): void {
        $this->page->click(self::selector('Search'))->assertMissing('#pending');
    }
    private static function cycle(): string { return self::cycle(); }
    private static function unsafeSelector(): string { seed(); return '#pending'; }
    public function recursiveSelector(): void { $this->page->click(self::cycle()); }
    public function impureSelector(): void { $this->page->click(self::unsafeSelector()); }
    public function unsupported(): static {
        $this->page->assertSee('before');
        throw new LogicException('not translatable');
    }
    public function again(): static { return $this->again(); }
}
SOURCE;
    $pageTest = <<<'SOURCE'
<?php
use Tests\Pages\Shop as Catalog;
test('browser flow',function(): void {
    $screen = visit('/start');
    $shop = (new Catalog($screen))->open();
    $shop->search('strawberry')->submit();
    expect($screen->text('#result'))->toContain('berry')
        ->and($screen->url())->toEndWith('tab=1')
        ->and($screen->text('#result'))->not->toStartWith('out');
});
SOURCE;
    file_put_contents("$dir/Form.php",$basePage);
    file_put_contents("$dir/Shop.php",$shopPage);
    putenv("LARAVEL_TEST_PAGES=$dir/Form.php".PATH_SEPARATOR."$dir/Shop.php");
    [$compiled,$pageRust] = translatePest($pageTest);
    // Compare the expanded operations independently of the async scopes
    // introduced for Page Object chains in debug builds.
    $pageRust=str_replace(["    Box::pin(async {\n","    Result::Ok(()) }).await?;\n"],'',$pageRust);
    check($compiled['review']===0 && count($compiled['page_sources'])===2 &&
        preg_replace('/at PHP line [0-9]+|pest_cases_[a-f0-9]+|    _checks\.set\(.*\n/','',$pageRust)===
        preg_replace('/at PHP line [0-9]+|pest_cases_[a-f0-9]+|    _checks\.set\(.*\n/','',$rust),'page method expansion: '.json_encode($compiled));
    foreach (['recursiveSelector()','impureSelector()','unsupported()','again()','submit()->open()','search($dynamic)','enter("a","b")'] as $invalid) {
        [$bad,$code] = translatePest(str_replace("search('strawberry')->submit()",$invalid,$pageTest));
        check($bad['review']===1 && $code==='','invalid page method: '.$invalid);
    }
    [$bad,$code] = translatePest(str_replace('new Catalog($screen)','new Catalog($unknown)',$pageTest));
    check($bad['review']===1 && $code==='','unknown page handle');
    file_put_contents("$dir/Shop.php",$shopPage."\n");
    try {
        pestResults($compiled,$xml,$dir);
        throw new RuntimeException('accepted changed page class');
    } catch (RuntimeException $error) {
        check($error->getMessage()==='Page object source changed','stale page source detection');
    }
    file_put_contents("$dir/Form.php",str_replace(' $page) {}',' $page) { seed(); }',$basePage));
    [$bad,$code] = translatePest($pageTest);
    check($bad['review']===1 && $code==='','constructor side effects');
    putenv('LARAVEL_TEST_PAGES');
    echo "ok page objects, nested calls, inheritance and source checks\n";
    // Compile the actual emitted body against a test double. This
    // tests argument escaping, selectors and negation without a server.
    if (getenv('GITHUB_ACTIONS')==='true' || getenv('VERIFY_RUST_UNITS')==='1') {
        $driver = <<<'RUST'
use std::future::Future;
struct TestApp;
pub struct Page;
#[derive(Clone)]
struct Driver;
impl TestApp {
    async fn poll_first(found:&bool, visible:bool, _:std::time::Duration, _:std::time::Duration) -> bool { *found == visible }
    async fn locator_visible(found:&bool) -> Result<bool,()> { Ok(*found) }
    async fn expect_enabled(found:&bool, enabled:bool) -> Result<(),()> { (*found == enabled).then_some(()).ok_or(()) }
    async fn expect_hidden(found:&bool) -> Result<(), &'static str> { (!*found).then_some(()).ok_or("visible") }
    async fn visit(&self, url:&str) -> Page { assert_eq!(url,"/start"); Page }
    async fn pest_desktop(&self, _: &Page) -> Result<(), &'static str> { Ok(()) }
}
impl Page {
    async fn visit(&self, url:&str) { assert_eq!(url,"/shop?tab=1"); }
    fn playwright(&self) -> &Driver { &Driver }
    async fn fill(&self, field:&str, text:&str) {
        assert_eq!((field,text),("input[type=\"search\"]","strawberry"));
    }
    async fn click(&self, target:&str) { assert_eq!(target,"internal:role=button[name=\"Search\"i]"); }
    fn url(&self) -> String { "/shop?tab=1".into() }
}
mod laravel_testing {
    pub fn starting() -> usize { 0 }
}
mod tokio {
    pub mod time { pub async fn sleep(_:std::time::Duration) { panic!("unexpected wait"); } }
}
trait Probe {
    async fn text_content(self) -> Result<Option<String>, &'static str>;
    fn first(self) -> Self;
    async fn is_enabled(self) -> Result<bool,()>;
}
impl Probe for bool {
    async fn text_content(self) -> Result<Option<String>, &'static str> { Ok(Some("blueberry".into())) }
    async fn is_enabled(self) -> Result<bool,()> { Ok(self) }
    fn first(self) -> Self { self }
}
impl Driver {
    async fn goto(&self, _: &str, _: Option<()>) -> Result<(),()> { panic!("unexpected navigation") }
    fn locator(&self, selector:&str) -> bool {
        match selector { "input[type=\"search\"]"=>true, "#pending"=>false, "#result"=>true, _=>panic!("wrong selector") }
    }
}
mod laravel_browser {
    pub(crate) use super::Page;
    pub async fn run<F: std::future::Future + Send + 'static>(future:F) -> F::Output { future.await }
    pub mod playwright_rs {
        pub mod protocol { pub type GotoOptions = (); }
        pub struct Check(bool);
        pub fn expect(visible:bool) -> Check { Check(visible) }
        impl Check {
            pub fn with_timeout(self, _:std::time::Duration) -> Self { self }
            pub fn with_poll_interval(self, _:std::time::Duration) -> Self { self }
            pub async fn to_be_visible(self) -> Result<(),&'static str> { self.0.then_some(()).ok_or("hidden") }
        }
    }
}
fn main() {
    let _ = TestApp::first_visible;
    let _ = TestApp::first_enabled;
    let _ = TestApp::poll_visibility;
    let _ = TestApp::wait_until_gone;
    let _ = TestApp::goto_frontend;
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    assert!(std::pin::pin!(pest_1_browser_flow(TestApp)).poll(&mut context).is_ready());
}
RUST;
        $driver .= "\n".file_get_contents(__DIR__.'/../src/browser.rs');
        file_put_contents("$dir/driver.rs",$driver."\n".str_replace('#[laravel_test]','',$rust));
        $compile = proc_open(['rustc','--edition','2021','-D','warnings',"$dir/driver.rs",'-o',"$dir/driver"],[],$pipes);
        check(proc_close($compile)===0,'compile browser output');
        check(proc_close(proc_open(["$dir/driver"],[],$pipes))===0,'run browser output');
    }
    $blocked = <<<'SOURCE'
<?php
test('needs application context',function(){
    $this->prepareData();
    $screen = visit($this->entryPoint());
    $form = new SearchForm($screen);
    $screen->fill('#input','private-form-value')->assertVisible('#result');
    $this->finish($screen);
});
SOURCE;
    $review = auditPest($blocked);
    $site=$review['review_sites'][0];
    check($site['declaration_line']===$review['declarations'][0]['line'] &&
        $site['diagnostic_line']>$site['declaration_line'] && isset($review['reasons'][$site['reason']]) &&
        !str_contains(json_encode($site),'private-form-value'),'review item retains location without arguments');
    $details = $review['browser'][0];
    check($review['generated']===0 && !$details['visits'][0]['literal'] &&
        $details['context_methods']===['prepareData','entryPoint','finish'] &&
        $details['constructed_types']===['SearchForm'] &&
        in_array('assertVisible',$details['page_methods'],true) &&
        !str_contains(json_encode($details),'private-form-value'),'browser dependency report');
    foreach (['//other.test','https://other.test','/bad\\path'] as $url) {
        [$bad,$code] = translatePest(str_replace('/shop?tab=1',$url,$scenario));
        check($bad['review']===1 && $code==='','invalid browser navigation');
    }
    foreach (['wait(-1)','wait($delay)','navigate($url)','unknown()'] as $action) {
        [$bad,$code] = translatePest(str_replace("assertMissing('#pending')",$action,$scenario));
        check($bad['review']===1 && $code==='','partial browser scenario');
    }
    echo "ok browser navigation, selectors, text and dependencies\n";
    require __DIR__.'/browser-test.php';
    require_once __DIR__.'/unit.php';
    $shared = <<<'SOURCE'
<?php
dataset('values', ['alpha'=>['red'],'beta'=>['blue']]);
describe('palette', function(){
    beforeEach(function(){ expect(true)->toBeTrue(); });
    afterEach(function(){ expect(false)->toBeFalse(); });
    it('matches',function(string $color, int $n){
        expect($color)->toBe($color);
        expect($n)->toBe($n);
    })->with('values')->with([1,1])->group('colors');
});
SOURCE;
    [$browser] = translatePest($shared);
    [$unit] = (new UnitCompiler())->compile($shared);
    check(count($browser['cases'])===4 && $browser['review']===0 &&
        array_column($browser['cases'],'pest_name')===array_column($unit['cases'],'name') &&
        array_column($browser['cases'],'assertions')===array_column($unit['cases'],'checks'),
        'shared dataset expansion, hook checks and display labels');
    $audit = auditPest($shared);
    check($audit['status']==='candidate' && $audit['generated']===1 && $audit['generated_rows']===4,
        'dataset declarations counted once');
    foreach ([
        str_replace("['blue']","[42]",$shared),
        str_replace('expect(false)->toBeFalse();','cleanupUnknown();',$shared),
        str_replace('expect(true)->toBeTrue();','setupUnknown();',$shared),
        str_replace('expect($color)->toBe($color);','$color = "x";',$shared),
        '<?php beforeEach(function(){expect(true)->toBeTrue();});test("empty",function(){});',
    ] as $invalid) {
        [$report,$rust] = translatePest($invalid);
        check($report['review']===1 && $rust==='', 'partial dataset or unrecognized lifecycle');
    }
    // PHP told the rows of the two tests, for the table that it computes; the one written whole says its own.
    $compiler = new UnitCompiler();
    $rows = [['dataset "one"',[]],['dataset "two"',[]]];
    $compiler->knownRows = ['written'=>$rows,'computed'=>$rows];
    [$report,$code] = $compiler->compile(<<<'SOURCE'
<?php
test('written',function(string $color){ expect($color)->toBe($color); })->with(['one'=>['red'],'two'=>['blue']]);
test('computed',function(string $color){ expect($color)->toBe($color); })->with(['one'=>[strtolower('RED')],'two'=>['blue']]);
SOURCE);
    check(array_map(static fn($case)=>$case['calls']>0,$report['cases'])===[false,false,true,true] &&
        str_contains($code,'let color = text("red")'),'a data set written whole says its own rows');
    // What no name of ours can say has the one that Pest gives it.
    $compiler = new UnitCompiler();
    $compiler->knownRows = ['codes'=>[["(404, 'Not found')",[]],["(500, 'Error')",[]]],'bytes'=>[["dataset \"a\0b\"",[]]]];
    [$report,$code] = $compiler->compile(<<<'SOURCE'
<?php
test('codes',function(string $text){ expect($text)->toBe($text); })->with([404=>['Not found'],500=>['Error']]);
test('bytes',function(string $text){ expect($text)->toBe($text); })->with(["a\0b"=>['x']]);
SOURCE);
    check(count($report['cases'])===3 && !$report['review'],'rows that only Pest can name: '.json_encode($report['review']));
    // A closure that takes another name of the test case gets the test case, and keeps what else it takes.
    $aliases = (new PhpParser\NodeTraverser(new CaseAliases))->traverse((new PhpParser\ParserFactory)->createForNewestSupportedVersion()->parse(
        '<?php test("a",function(){ $test = $this; $other = 1; $run(function () use ($test, $other) { return function () use ($test) { return $test; }; }); });'));
    check(str_contains($aliases = (new PhpParser\PrettyPrinter\Standard)->prettyPrint($aliases),'use ($other)') && !str_contains($aliases,'$test') &&
        substr_count($aliases,'use (')===1,"the other names of the test case: $aliases");
    $compiler = new UnitCompiler();
    $compiler->testingApi = true;
    [$report] = $compiler->compile('<?php test("files",function(){ expect(array_filter(["/none"],is_file(...)))->toBe([])->and(collect([])->every(\Illuminate\Support\Facades\File::exists(...)))->toBeTrue(); });');
    check(count($report['cases'])===1 && !$report['review'],'a function that reads files, given as a callable: '.json_encode($report['review']));
    // `??` guards every read of the path, and each is one call.
    foreach (['$rows["b"]->name ?? null'=>'($args[0][$args[1]]->name ?? null)','$rows["b"]?->name ?? "d"'=>'($args[0][$args[1]]?->name ?? null)',
        '$rows->data->name ?? "x"'=>'($args[0]->data->name ?? null)','$rows->b["c"] ?? 1'=>'($args[0]->b[$args[1]] ?? null)',
        '$rows?->name ?? 2'=>'($args[0]?->name ?? null)','$rows["a"]["b"] ?? 1'=>'($args[0][$args[1]][$args[2]] ?? null)',
        // A key that PHP would not evaluate stays out.
        '$rows?->b[count([1])] ?? 1'=>'($args[0][$args[1]] ?? null)'] as $read=>$guarded) {
        $compiler = new UnitCompiler();
        $compiler->testingApi = true;
        [$report,$code,$bindings] = $compiler->compile('<?php test("read",function(){ $rows=json_decode("{}"); expect('.$read.')->toBeNull(); });');
        check(!$report['review'] && str_contains($code.$bindings,$guarded) && !str_contains($code,'.at('),"a guarded read: $read ".json_encode($report['review']).$code.$bindings);
    }
    // A method of the application named dispatch() that writes in its argument gives it back.
    file_put_contents("$dir/shop/app/Sender.php",'<?php namespace App; class Sender { public static function make(): self { return new self; } public function dispatch(string &$status): void { $status="sent"; } }');
    file_put_contents("$dir/shop/app/Mailer.php",'<?php namespace App; class Mailer { public static function dispatch(string &$status): void { $status="sent"; } }');
    file_put_contents("$dir/shop/app/Ship.php",'<?php namespace App; class Ship { public static function dispatch(string $id): void {} }');
    file_put_contents("$dir/shop/tests/SendTest.php",'<?php');
    foreach (['$sender=new App\Sender; $sender->dispatch($status);'=>false,'App\Mailer::dispatch($status);'=>false,'App\Sender::make()->dispatch($status);'=>false,
        'App\Ship::dispatch($status);'=>true] as $call=>$isDiscarded) {
        $compiler = new UnitCompiler(["--sources=$dir/shop/app"]);
        $compiler->testingApi = true;
        [$report,$code,$bindings] = $compiler->compile('<?php test("sends",function(){ $status="new"; '.$call.' expect($status)->toBe("sent"); });',"$dir/shop/tests/SendTest.php");
        check(!$report['review'] && str_contains($code.$bindings,'(static function() use ($args)')===$isDiscarded,"what dispatch() writes: $call ".json_encode($report['review']).$code.$bindings);
    }
    // The root of the project can begin another path, and one of the project in the translation leaves that file to Pest.
    $root = "$dir/shop";
    check(diskPath("a $root b",$root,'')===$root && diskPath("\"$root/tests/out.txt\"",$root,'')==="$root/tests/out.txt" &&
        diskPath("$root/tests/out.txt",$root,"x('$root/tests/out.txt')")===null &&
        diskPath("$root/dashboard {$root}ping/x /api$root",$root,'')===null,'what is a path of the project');
    foreach (["{$root}ping/x"=>1,"$root/dashboard"=>1] as $address=>$count) {
        file_put_contents("$root/tests/SendTest.php",'<?php test("opens",function(){ expect("'.$address.'")->toBeString(); });');
        $compiler = new UnitCompiler();
        $compiler->testingApi = true;
        $compiler->applicationRoot = $root;
        $enums = [];
        $row = translate($compiler,'tests/SendTest.php',$root,"$dir/shop/tests",$enums);
        check(count($row['cases'])===$count && !isset($row['review']),"an address that begins as the project: $address ".json_encode($row));
    }
    echo "Verified shared Pest registration, datasets, hook counts and atomic rejection\n";
    $report = auditTree("$dir/src");
    check($report['total'] === 3 && $report['generated'] === 2, 'audit generated count');
    check($report['statuses'] === ['parse_error'=>1, 'candidate'=>2], 'audit syntax errors');
    $nested = auditPest(<<<'SOURCE'
<?php
use App\Models\User;
describe('example', function () {
    beforeEach(function () { User::factory()->create(); });
    it('saves', function ($value) { test()->with($value); })->with([true])->group('example');
    test('other', fn () => expect('it("not a test")')->toBeString());
});
class OtherTest { #[Test] public function example() {} }
SOURCE);
    check(count($nested['declarations']) === 3 && $nested['generated'] === 0, 'nested declarations');
    check($nested['calls']['User::factory'] === 1 && $nested['modifiers']['->with'] === 1, 'audit calls');
    check($nested['top_level']['Stmt_Use'] === 1 && $nested['status'] === 'review', 'audit imports');
    $unsafe = auditPest('<?php '.$examples[3][1]);
    check(!file_exists("$dir/executed") && $unsafe['status'] === 'review', 'audit executed source');
    check(auditPest('<?php '.$examples[7][1])['status'] === 'partial', 'partial migration');
    echo "ok static inventory\n";
} finally {
    foreach (['src','tests'] as $folder) {
        foreach (glob("$dir/$folder/*") as $file) unlink($file);
        if (is_dir("$dir/$folder")) rmdir("$dir/$folder");
    }
    foreach (['app','tests/Browser','tests/Sale','tests',''] as $folder) {
        foreach (glob("$dir/shop/$folder/*") as $file) if (is_file($file)) unlink($file);
        if (is_dir("$dir/shop/$folder")) rmdir("$dir/shop/$folder");
    }
    foreach(glob("$dir/*") as $file) unlink($file);
    rmdir($dir);
}

require __DIR__.'/unit/tidy-test.php';
require __DIR__.'/unit/temporary-test.php';
require __DIR__.'/compare-test.php';
require __DIR__.'/unit/rust-data-test.php';
check(proc_close(proc_open([PHP_BINARY,__DIR__.'/tenant-tables-test.php'],[], $pipes))===0,'the tables of a tenant');

// A failure of a script is no answer of it: the message goes to STDERR, and the status says so.
$fails = static function (array $command, int $status, string $text, ?array $env = null): void {
    $process = proc_open([PHP_BINARY,...$command],[1=>['pipe','w'],2=>['pipe','w']],$pipes,null,$env);
    [$out,$errors] = [stream_get_contents($pipes[1]),stream_get_contents($pipes[2])];
    check(proc_close($process)===$status && str_contains($errors,$text) && !str_contains($out,$text),basename($command[0])." fails with $status: $out$errors");
};
$fails([__DIR__.'/runner/factories.php',sys_get_temp_dir().'/there-is-no-such-folder','out.rs'],2,'No application at');
$fails([__DIR__.'/runner/contexts.php'],2,'Usage');
if (is_file(__DIR__.'/../php/vendor/autoload.php')) {
    $dir = sys_get_temp_dir().'/record-'.bin2hex(random_bytes(6));
    mkdir("$dir/bin",0700,true);
    mkdir("$dir/tmp");
    file_put_contents("$dir/bin/cargo","#!/bin/sh\nexit 1\n");
    chmod("$dir/bin/cargo",0755);
    $env = ['PATH'=>"$dir/bin:/usr/bin:/bin",'TMPDIR'=>"$dir/tmp"];
    try {
        $fails([__DIR__.'/record.php','1','3',"$dir/answers"],1,'The evaluator stopped before the end',$env);
        check(!is_file("$dir/answers") && !glob("$dir/tmp/*"),'record.php leaves no file when the evaluator stops');
        file_put_contents("$dir/answers",'mine');
        $fails([__DIR__.'/record.php','1','3',"$dir/answers"],2,'ANSWERS is a new file',$env);
        check(file_get_contents("$dir/answers")==='mine','record.php writes over no file');
    } finally {
        foreach (["$dir/answers","$dir/bin/cargo",...glob("$dir/tmp/*")] as $file) if (is_file($file)) unlink($file);
        foreach (['bin','tmp',''] as $folder) rmdir("$dir/$folder");
    }
}

// Public fixtures use separate Composer projects for Laravel and PHPUnit.
if (getenv('GITHUB_ACTIONS')==='true' || getenv('VERIFY_RUST_UNITS')==='1') {
    check(proc_close(proc_open([PHP_BINARY,__DIR__.'/test-lifecycle.php'],[], $pipes))===0,'PHPUnit lifecycle');
    $phpunit = __DIR__.'/../baseline/vendor/autoload.php';
    $laravel = getenv('FIXTURE_LARAVEL') ?: __DIR__.'/../tenancy/vendor/autoload.php';
    check(proc_close(proc_open([PHP_BINARY,__DIR__.'/runner/factories-kept-test.php',$laravel],[], $pipes))===0,'what factories.php keeps');
    check(proc_close(proc_open([PHP_BINARY,__DIR__.'/runner/browser-schema-test.php',$laravel],[], $pipes))===0,'the rows that browser-schema.php writes');
    foreach ([
        ['verify-plan.sh'],
        ['verify-browser.sh'],
        ['verify-browser-operations.sh'],
        ['verify-snapshots.sh'],
        ['verify-webpage.sh'],
        ['verify-control.sh'],
        ['verify-datasets.sh'],
        ['verify-projections.sh'],
        ['verify-extensions.sh'],
        ['verify-imports.sh'],
        ['verify-fixtures.sh'],
        ['verify-parity.sh'],
        ['verify-comparisons.sh',$phpunit],
        ['verify-fakes.sh',$laravel,$phpunit],
        ['verify-octane.sh',$laravel],
    ] as $suite) {
        echo "Running $suite[0]\n";
        $proc = proc_open(['bash',...$suite],[], $pipes,__DIR__);
        check(proc_close($proc)===0,$suite[0]);
    }
}
