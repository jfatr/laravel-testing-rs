<?php
declare(strict_types=1);

require_once __DIR__.'/browser-selectors.php';
require_once __DIR__.'/browser-roles.php';

// Which engine runs each browser test. With LARAVEL_TEST_BROWSER_ENGINE=direct, a test goes to the direct
// Chrome engine when everything its Rust uses is listed here. Anything else, a new operation of the
// translator included, goes to Playwright.
trait BrowserDirectEngine
{
    // Steps of src/direct.rs, on a page, a locator or the test's application.
    private const DIRECT_STEPS=[
        // The application.
        'serve_from','visit','visit_at','visit_frontend','pest_desktop','pest_resize','goto_frontend','goto_frontend_with_options','url','address',
        'assert_visibility','assert_enabled','first_visible','first_enabled','poll_visibility','wait_until_gone',
        'optional_visibility','sample_visible','sample_count','sample_enabled','browser_fakes','browser_fake_plan',
        'locator_count','locator_visible','locator_focused','locator_indeterminate','expect_enabled','expect_hidden',
        // The page.
        'playwright','click','fill','text','assert_path','goto','reload','go_back','go_forward','title','content',
        'evaluate','wait_for_function','wait_for_load_state','context','set_offline','locator','get_by_text',
        // A locator.
        'first','last','nth','visible','dblclick','hover','focus','clear','press','press_sequentially','check','uncheck',
        'inner_text','inner_html','text_content','input_value','get_attribute','all_inner_texts',
        'set_input_files','is_checked','is_enabled','is_disabled','is_visible','expect','with_poll_interval','to_be_visible',
        // Options.
        'builder','build','default','new','timeout','wait_until','delay','force','click_count','button','modifiers',
        // Functions of browser-ops.rs that DIRECT_FUNCTIONS copies.
        ...self::DIRECT_FUNCTIONS,
    ];
    // Functions of browser-ops.rs that touch the browser, and work the same over the direct engine.
    private const DIRECT_FUNCTIONS=['browser_script','browser_script_until','browser_check_document','browser_timezone',
        'browser_fields','browser_field','browser_click','browser_first_number','browser_wait_text','browser_poll_script',
        'browser_capture','browser_select','browser_state','browser_init_script'];
    // Functions of browser-ops.rs and what the translator writes around the browser: they touch no page.
    private const PLAIN=['browser_failed','browser_thrown','browser_position','browser_value','browser_script_subset','browser_string','browser_digit_count','browser_invalid_frontend_path',
        'browser_frontend_path','browser_route_segment','browser_option_label','browser_explicit','browser_text_probe',
        'browser_trim','browser_trim_cells','leak','limit_waits','browser_split_list','hold','hold_eq','hold_ne','until_held',
        // The recorders of the application.
        'php_http_total','php_mail_count','php_mail_total','php_pushed_count','php_bus_count','php_mail_recipient_count',
        'assert_php_dispatched','assert_php_recipient','assert_sent','assert_queued','assert_pushed','request','fixture_directory',
        // Rust.
        'run','services','Some','Ok','Err','Rc','Cell','get','set','clone','is_some','is_none','map_or','map','map_err','unwrap_or',
        'unwrap_or_else','unwrap_or_default','map_or_else','ok_or','ok_or_else','into','to_owned','to_string','as_str','as_deref','from_utf8','from_utf8_lossy','from_micros','from_millis','downcast','from_secs','from_secs_f64','from_bits','try_from',
        'from','now','sleep','saturating_duration_since','min','max','abs','contains','starts_with','ends_with','is_empty','replace','split','join',
        'trim','len','push','push_str','extend','concat','borrow','parse','path','chars','collect','iter','into_iter','chain','then','then_some','and_then','to_value','var_os','resume_unwind','unwrap',
        'expect_err','lines','remove','format','vec','assert','assert_eq','assert_ne','eprint','eprintln','panic','json','stringify','matches','async','move',
        'if','while','for','match','in','return','let','loop','else','catch_unwind','AssertUnwindSafe','Text','Int','Float','Bool','Array','Object','pin','lock',
    ];
    // The functions of the project's role adapter, once RoleAdapter finds that it fits.
    // prepare_panel_admin opens another tab, so it isn't one of them.
    private const ROLE_STEPS=['sign_in','observe_entity'];
    private const ROLE_MODULE='/^ *mod browser_roles \{.*\}$/m';
    private const LATE='a selector known only as the test runs';
    // A comment in a test that keeps it on Playwright.
    private const ASKED='~browser-engine:\s*playwright\b~i';
    // Whether a test of this file is on the direct engine, and signs in there.
    private bool $direct=false;
    private bool $asksForPlaywright=false;
    // What the engine lacks for the first of two tests that share a page, or false before it.
    private string|null|false $pairGap=false;
    // The PHP that each app.call(id, ...) of the case runs.
    public array $services=[];
    private bool $directRoles=false;

    public static function directRequested(): bool
    {
        $engine=getenv('LARAVEL_TEST_BROWSER_ENGINE');
        if ($engine===false || in_array($engine,['','playwright'],true)) return false;
        if ($engine!=='direct') throw new RuntimeException('LARAVEL_TEST_BROWSER_ENGINE is direct or playwright');
        return true;
    }

    // What the functions written for each case may call: those that hold no page.
    private static function runtimeFunctions(): array
    {
        static $names;
        if ($names!==null) return $names;
        $source=file_get_contents(__DIR__.'/unit/runtime.rs').file_get_contents(__DIR__.'/browser-runtime.rs').file_get_contents(__DIR__.'/browser-try.rs');
        preg_match_all('/\bfn ([a-z_]\w*)/',$source,$found);
        return $names=$found[1];
    }

    public static function commentAsks(PhpParser\Node $body, bool $isDeep=true): bool
    {
        $asks=static fn(PhpParser\Node $node)=>array_any($node->getComments(),static fn($comment)=>preg_match(self::ASKED,$comment->getText())===1);
        return $isDeep ? (new PhpParser\NodeFinder)->findFirst([$body],$asks)!==null : $asks($body);
    }

    // Null when the direct engine has all that this Rust uses, or what it lacks. A selector that the translator
    // can't prove, or whose value outside of quotes it can't prove to be a name or a number, is checked when the
    // test runs.
    private function directGap(string &$rust): ?string
    {
        if ($this->asksForPlaywright) return 'a comment of the test';
        // The two tests hold the same page, so they share an engine: the first one chooses it.
        if ($this->contextPair && $this->pairGap!==false) return $this->pairGap;
        if ($this->snapshots) return 'a screenshot comparison';
        $roles=[];
        if (preg_match(self::ROLE_MODULE,$rust)) {
            if ($gap=RoleAdapter::at(browserRoleSource())->gap) return $gap;
            $roles=self::ROLE_STEPS;
        }
        // Its first line only names the test.
        $title=substr($rust,0,strpos($rust,"\n"));
        [$code,$texts,$written]=self::withoutTexts(substr($rust,strlen($title)));
        // The openings of one page that opens at its first look are one tab: each asks first whether it is open.
        $tabs = preg_replace(['/\bif _open_\d+\.is_none\(\) \{\s*let page = browser\.visit\w*\(/','/\blet mut _open_\d+ = None;/'],['if first {(','browser.visit('],$code);
        if (preg_match_all('/\bbrowser\.visit(?:_frontend|_at)?\(/',$tabs)>1 || self::repeatsVisit($tabs)) return 'a second tab';
        // A foreach of PHP takes its items one by one.
        preg_match_all('/\b([A-Za-z_]\w*)\s*(?:::<[^;{}]*?>)?!?\s*\(/',preg_replace([self::ROLE_MODULE,'/\b_items_\d+\.next\(\)/'],'',$code),$used);
        $known=array_flip([...self::DIRECT_STEPS,...self::PLAIN,...$roles,...self::runtimeFunctions(),...($this->portable ? self::dataFunctions() : [])]);
        $missing=array_values(array_unique(array_filter($used[1],static fn($name)=>!isset($known[$name]))));
        if ($missing) return implode(', ',$missing);
        if (preg_match('/ClickOptions::builder\(\)[^;]*?\.(delay|timeout)\(/',$code,$option)) return "a click with a $option[1]";
        $checks=[];
        foreach ((new BrowserSelectors($code,$texts,$this->services))->all() as [$call,$ways,$argument]) {
            $expressions=[];
            $isLate=false;
            $isField=(bool)preg_match('/^browser_(?:fields?|click)/',$call);
            foreach ($ways as $way) {
                $gap=BrowserSelectors::gap($way,$isField);
                if ($gap===self::LATE && $argument && BrowserSelectors::canBeRead($way,$isField)) $isLate=true;
                elseif ($gap) return $gap===self::LATE ? BrowserSelectors::unreadable($way) : $gap;
                else $expressions[]=BrowserSelectors::expression($way);
            }
            $forms=array_unique(array_filter(array_column($expressions,0)));
            // The names that the function takes besides selectors are the same on both engines.
            if ($isLate) $checks[$argument[0]]=[$argument[1],'read',$forms,$isField ? ', Some(browser_explicit)' : ', None'];
            elseif (array_any($expressions,static fn($one)=>$one[1])) $checks[$argument[0]]=[$argument[1],'checked',$forms,''];
        }
        if (!$checks) return null;
        // A test that expects a failure would take the one of the check for it.
        if (preg_match('/\b(?:catch_unwind|expect_err)\b/',$code)) return self::LATE.' where a failure is expected';
        krsort($checks);
        $last=strlen($code);
        foreach ($checks as $from=>[$end,$check,$forms,$names]) {
            if ($end>$last) return self::LATE.' inside another';
            $last=$from;
            $from+=strspn($code," \n",$from);
            $argument=rtrim(substr($code,$from,$end-$from));
            $list=implode(', ',array_map(quoteRs(...),$forms));
            $code=substr_replace($code,"laravel_testing::direct::$check($argument, &[$list]$names)",$from,$end-$from);
        }
        $rust=$title.preg_replace_callback('/@(\d+)@/',static fn($at)=>$written[(int)$at[1]],$code);
        return null;
    }

    // Whether a visit is inside of a loop.
    private static function repeatsVisit(string $code): bool
    {
        if (!preg_match_all('/\b(?:for|while|loop)\b[^{};]*\{|[{}]|\bbrowser\.visit(?:_frontend|_at)?\(/',$code,$found)) return false;
        $open=[];
        foreach ($found[0] as $token) {
            if ($token==='}') array_pop($open);
            elseif (str_ends_with($token,'{')) $open[]=$token!=='{';
            elseif (in_array(true,$open,true)) return true;
        }
        return false;
    }

    // Rust without the content of its strings, each in the place of a number, their content, and as they were.
    private static function withoutTexts(string $rust): array
    {
        $texts=$written=[];
        $code=preg_replace_callback('/\br(#+)"(.*?)"\1|"((?:[^"\\\\]++|\\\\.)*+)"/s',static function ($m) use (&$texts,&$written) {
            $written[]=$m[0];
            $texts[]=isset($m[3]) ? preg_replace_callback('/\\\\(u\{([0-9a-f]+)\}|.)/i',static fn($e)=>match (true) {
                isset($e[2])=>mb_chr(hexdec($e[2])), $e[1]==='n'=>"\n", $e[1]==='t'=>"\t", $e[1]==='r'=>"\r", $e[1]==='0'=>"\0", default=>$e[1],
            },$m[3]) : $m[2];
            return '@'.(count($texts)-1).'@';
        },$rust);
        return [$code,$texts,$written];
    }

    // The test, against the names of the direct engine.
    private function onDirectEngine(string $code): string
    {
        $used=array_filter(self::DIRECT_FUNCTIONS,static fn($name)=>str_contains($code,"$name("));
        // Without statics one copy serves every test. With them each test has its own, as on Playwright.
        $code=preg_replace_callback(self::ROLE_MODULE,function (): string {
            $this->directRoles=true;
            $adapter=RoleAdapter::at(browserRoleSource());
            return $adapter->hasStatics ? "    #[allow(dead_code, unused_imports)]\n    mod browser_roles {\n{$adapter->source}}" : '    use on_direct::browser_roles;';
        },$code);
        // A page that the next test takes is of this engine.
        $code=preg_replace('/^(pub\(super\) async fn \w+\(browser: TestApp, retained: &std::sync::OnceLock<)(?=laravel_browser::)/','$1on_direct::',$code,1);
        return preg_replace('/^(pub\(super\) async fn \w+\(browser: TestApp(?:, retained: [^)]*)?\) -> Result<\(\)> \{\n)    let _ = &browser;\n/',
            "$1    #[allow(unused_imports)]\n    use on_direct::{".implode(', ',['laravel_browser','pw','TestApp',...$used])."};\n    let browser = TestApp::new(browser);\n",$code,1);
    }

    private function directModule(bool $operations): string
    {
        $module="#[allow(unused_imports)]\nmod on_direct {\nuse super::*;\npub(super) use laravel_testing::direct::{self as laravel_browser, TestApp, playwright_rs::protocol as pw};\n";
        if ($operations) {
            $source=file_get_contents(__DIR__.'/browser-ops.rs');
            $module.=str_replace("\nasync fn ","\npub(super) async fn ",file_get_contents(__DIR__.'/browser-direct.rs'));
            foreach (array_diff(self::DIRECT_FUNCTIONS,['browser_select']) as $name) {
                if (!preg_match('/^async (fn '.$name.'\(.*?^\}\n)/ms',$source,$found)) throw new RuntimeException("Missing $name");
                $module.='pub(super) async '.$found[1];
            }
        }
        if ($this->directRoles) {
            $adapter=RoleAdapter::at(browserRoleSource());
            $module.=$adapter->guard();
            if (!$adapter->hasStatics) $module.="#[allow(dead_code)]\npub(super) mod browser_roles {\n{$adapter->source}}\n";
        }
        return $module."}\n";
    }

    // One line for whoever translates: how many tests each engine has, and why.
    public static function engineSummary(array $cases): ?string
    {
        $cases=array_filter($cases,static fn($row)=>isset($row['engine']));
        if (!$cases) return null;
        $reasons=array_count_values(array_column($cases,'engine_reason'));
        arsort($reasons);
        $direct=count(array_filter($cases,static fn($row)=>$row['engine']==='direct'));
        $lines=["Browser engines: $direct tests on the direct engine, ".(count($cases)-$direct).' on Playwright'];
        foreach ($reasons as $reason=>$count) $lines[]="  $count on Playwright: $reason";
        return implode("\n",$lines)."\n";
    }
}
