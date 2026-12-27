<?php
declare(strict_types=1);

// Which engine runs each browser test. With LARAVEL_TEST_BROWSER_ENGINE=direct, a test goes to the direct
// Chrome engine when everything its Rust uses is listed here. Anything else, a new operation of the
// translator included, goes to Playwright.
trait BrowserDirectEngine
{
    // Steps of src/direct.rs, on a page, a locator or the test's application.
    private const DIRECT_STEPS=[
        // The application.
        'visit','visit_frontend','pest_desktop','pest_resize','goto_frontend','goto_frontend_with_options','url',
        'assert_visibility','assert_enabled','first_visible','first_enabled','poll_visibility','wait_until_gone',
        'optional_visibility','sample_visible','sample_count','sample_enabled','browser_fakes','browser_fake_plan',
        'locator_count','locator_visible','locator_focused','locator_indeterminate','expect_enabled','expect_hidden',
        // The page.
        'playwright','click','fill','text','assert_path','goto','reload','go_back','go_forward','title','content',
        'evaluate','wait_for_function','wait_for_load_state','context','set_offline','locator','get_by_text',
        // A locator.
        'first','last','nth','visible','dblclick','hover','focus','clear','press','press_sequentially','check','uncheck',
        'inner_text','inner_html','text_content','input_value','get_attribute','all_inner_texts',
        'is_checked','is_enabled','is_disabled','is_visible','expect','with_poll_interval','to_be_visible',
        // Options.
        'builder','build','default','new','timeout','wait_until','delay','force','click_count','button','modifiers',
        // Functions of browser-ops.rs that DIRECT_FUNCTIONS copies.
        ...self::DIRECT_FUNCTIONS,
    ];
    // Functions of browser-ops.rs that touch the browser, and work the same over the direct engine.
    private const DIRECT_FUNCTIONS=['browser_script','browser_script_until','browser_check_document','browser_timezone',
        'browser_fields','browser_field','browser_click','browser_first_number','browser_wait_text','browser_poll_script',
        'browser_capture','browser_select'];
    // Functions of browser-ops.rs and what the translator writes around the browser: they touch no page.
    private const PLAIN=['browser_value','browser_script_subset','browser_string','browser_digit_count','browser_invalid_frontend_path',
        'browser_frontend_path','browser_route_segment','browser_option_label','browser_explicit','browser_text_probe',
        'browser_trim','browser_trim_cells','browser_split_list','hold','hold_eq','hold_ne','until_held',
        // The recorders of the application.
        'php_http_total','php_mail_count','php_mail_total','php_pushed_count','php_bus_count','php_mail_recipient_count',
        'assert_php_dispatched','assert_php_recipient','assert_sent','assert_queued','assert_pushed','request','fixture_directory',
        // Rust.
        'run','services','Some','Ok','Err','Rc','Cell','get','set','clone','is_some','is_none','map_or','map','map_err','unwrap_or',
        'unwrap_or_else','unwrap_or_default','map_or_else','ok_or','ok_or_else','into','to_owned','to_string','as_str','as_deref','from_utf8','from_utf8_lossy','from_millis','from_secs','from_secs_f64','from_bits','try_from',
        'from','now','sleep','saturating_duration_since','min','max','abs','contains','starts_with','ends_with','is_empty','replace','split','join',
        'trim','len','push','push_str','extend','concat','borrow','parse','path','chars','collect','iter','into_iter','chain','then','then_some','and_then','to_value','var_os','resume_unwind','unwrap',
        'expect_err','lines','remove','format','vec','assert','assert_eq','assert_ne','eprint','eprintln','panic','json','stringify','matches','async','move',
        'if','while','for','match','in','return','let','loop','else','catch_unwind','AssertUnwindSafe','Text','Int','Float','Bool','Array','Object','pin','lock',
    ];
    // Whether a test of this file is on the direct engine.
    private bool $direct=false;

    private static function directRequested(): bool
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
        $source=file_get_contents(__DIR__.'/unit/runtime.rs').file_get_contents(__DIR__.'/browser-runtime.rs');
        preg_match_all('/\bfn ([a-z_]\w*)/',$source,$found);
        return $names=$found[1];
    }

    // Null when the direct engine has all that this Rust uses, or what it lacks.
    private function directGap(string $rust): ?string
    {
        if ($this->contextPair) return 'a page kept for the next test';
        if ($this->snapshots) return 'a screenshot comparison';
        // Its first line only names the test.
        [$code,$texts]=self::withoutTexts(substr($rust,strpos($rust,"\n")));
        if (preg_match_all('/\bbrowser\.visit(?:_frontend)?\(/',$code)>1) return 'a second tab';
        preg_match_all('/\b([A-Za-z_]\w*)\s*(?:::<[^;{}]*?>)?!?\s*\(/',$code,$used);
        $known=array_flip([...self::DIRECT_STEPS,...self::PLAIN,...self::runtimeFunctions()]);
        $missing=array_values(array_unique(array_filter($used[1],static fn($name)=>!isset($known[$name]))));
        if ($missing) return implode(', ',$missing);
        if (preg_match('/ClickOptions::builder\(\)[^;]*?\.(delay|timeout)\(/',$code,$option)) return "a click with a $option[1]";
        // The selectors, which Playwright reads with a syntax of its own.
        preg_match_all('/(?:\.locator|\.page\(\)\.locator|\bpage\.(?:click|fill|text)|'.
            '\bbrowser\.(?:assert_visibility|assert_enabled|first_visible|first_enabled|poll_visibility|wait_until_gone|optional_visibility|'.
            'sample_visible|sample_count|sample_enabled)\(&page,|\bbrowser_first_number\(&page,|'.
            '\bbrowser_(?:fields?)\(&tab,|\bbrowser_click\(&page,)\s*\(?\s*([^,)]+)/',$code,$selectors,PREG_SET_ORDER);
        foreach ($selectors as [$call,$selector]) {
            if (!preg_match('/^@(\d+)@$/',trim($selector),$text)) return 'a selector known only as the test runs';
            $selector=$texts[(int)$text[1]];
            // A name without the signs of a selector is an id, a name or a text.
            if (preg_match('/browser_(?:fields?|click)/',$call) && !explicitBrowserSelector($selector)) continue;
            if (!self::directSelector($selector)) return "the selector $selector";
        }
        return null;
    }

    // Rust without the content of its strings, each in the place of a number.
    private static function withoutTexts(string $rust): array
    {
        $texts=[];
        $code=preg_replace_callback('/\br(#+)"(.*?)"\1|"((?:[^"\\\\]|\\\\.)*)"/s',static function ($m) use (&$texts) {
            $texts[]=isset($m[3]) ? preg_replace_callback('/\\\\(u\{([0-9a-f]+)\}|.)/i',static fn($e)=>match (true) {
                isset($e[2])=>mb_chr(hexdec($e[2])), $e[1]==='n'=>"\n", $e[1]==='t'=>"\t", $e[1]==='r'=>"\r", $e[1]==='0'=>"\0", default=>$e[1],
            },$m[3]) : $m[2];
            return '@'.(count($texts)-1).'@';
        },$rust);
        return [$code,$texts];
    }

    // The part of Playwright's selectors that both engines read alike: standard CSS, and its own
    // pseudo-classes at the end. A shorter list than what the engine takes: it leaves out where it
    // follows Playwright only in part, such as roles and quoted texts.
    private static function directSelector(string $selector): bool
    {
        $quoted='"[^"\\\\]*"|\'[^\'\\\\]*\'';
        $pseudo='first-child|last-child|only-child|first-of-type|last-of-type|checked|disabled|enabled|empty|required|'.
            'nth-(?:last-)?(?:child|of-type)\([0-9n+ -]+|even|odd\)';
        $simple="(?:[#.]?[A-Za-z_][\\w-]*|\\*|\\[[A-Za-z_][\\w-]*(?:\\s*[~|^$*]?=\\s*(?:$quoted|[\\w-]+)(?:\\s+[is])?)?\\]|:(?:$pseudo))";
        $compound="$simple+(?::not\\($simple+\\))*";
        $ending="(?::has-text\\((?:$quoted)\\)|:visible)";
        $complex="$compound(?:\\s*[>+~]\\s*$compound|\\s+$compound)*$ending*";
        foreach (preg_split('/\s*>>\s*(?=(?:[^"\']|"[^"]*"|\'[^\']*\')*$)/',trim($selector)) as $part) {
            if (preg_match('/^nth=-?\d+$/D',$part) || preg_match('/^text=[\p{L}\p{N}][\p{L}\p{N} .,!?-]*$/uD',$part)) continue;
            if (!preg_match("/^$complex(?:\\s*,\\s*$complex)*$/D",$part)) return false;
        }
        return true;
    }

    // The test, against the names of the direct engine.
    private function onDirectEngine(string $code): string
    {
        $used=array_filter(self::DIRECT_FUNCTIONS,static fn($name)=>str_contains($code,"$name("));
        return preg_replace('/^(pub\(super\) async fn \w+\(browser: TestApp\) -> Result<\(\)> \{\n)    let _ = &browser;\n/',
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
