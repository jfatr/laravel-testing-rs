<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S};

// Page-level operations that don't require an element locator.
trait BrowserPageOperations
{
    public const PAGE_ACTIONS = ['refresh','reload','back','forward','goto','submit','waitForEvent','withTimezone','offline','online',
        'assertNoConsoleLogs','assertNoSmoke','assertNoJavaScriptErrors','assertNoMissingImages','assertNoBrokenImages','assertScript',
        'assertTitle','assertTitleContains','assertSourceHas','assertSourceMissing','assertPathContains',
        'assertPathBeginsWith','assertPathEndsWith','assertFragmentIs','assertFragmentIsNot','assertFragmentBeginsWith',
        'assertSchemeIs','assertSchemeIsNot','assertHostIs','assertHostIsNot','assertPortIs','assertPortIsNot'];

    // Playwright's Rust client looks at the page again every 100 ms unless told otherwise.
    // Pest leaves the wait to the driver, which answers sooner.
    private function expectation(string $locator): string
    {
        return 'laravel_browser::playwright_rs::expect('.$locator.').with_poll_interval(std::time::Duration::from_millis(10))'.
            (BrowserWait::$timeout===5000 ? '' : '.with_timeout(laravel_testing::wait_limit())');
    }

    // Pest retries URL assertions during client-side navigation. Playwright
    // keeps the predicate active when a replacement document is committed.
    private function awaitLocation(string $predicate): string
    {
        $this->usesOperations=true;
        return $this->driver('tab.wait_for_function('.quoteRs('() => '.$predicate).
            ', pw::WaitForFunctionOptions::default().timeout('.BrowserWait::limit().')).await').';';
    }

    private function awaitPattern(string $property, string $pattern): string
    {
        $regex='^'.str_replace('\\*','.*',preg_quote($pattern)).'$';
        return $this->awaitLocation('new RegExp('.json_encode($regex,JSON_THROW_ON_ERROR).').test('.$property.')');
    }

    private function assertLocalUrl(string $path): string
    {
        // Pest matches the origin and path, ignoring the query, fragment and
        // trailing slashes of the current URL. The test server owns the port.
        $regex='^'.str_replace('\\*','.*',preg_quote($path==='/' ? '' : $path)).'$';
        $test='new RegExp('.json_encode($regex,JSON_THROW_ON_ERROR).').test(location.pathname.replace(/\/+$/, ""))';
        return '{ let predicate=format!("() => location.origin === {} && {}", serde_json::to_string(browser.url())?, '.
            quoteRs($test).'); '.$this->driver('tab.wait_for_function(&predicate, '.
                'laravel_browser::playwright_rs::protocol::WaitForFunctionOptions::default().timeout('.BrowserWait::limit().')).await').'; }';
    }

    private function pageNavigation(E\MethodCall $call, callable $input, bool $hook=false): string
    {
        [$raw,$options]=browserGotoArguments($call);
        if ($options!==null) $this->usesOperations=true;
        $url=$this->argument($raw);
        $settings=$options===null ? 'None' : 'Some('.$options.')';
        if ((string)$call->name==='goto' && $url instanceof S\String_ && $url->value==='about:blank') {
            return 'let _ = '.$this->driver('tab.goto("about:blank", '.$settings.').await').';';
        }
        $path=frontendVisit($url,$this->pages,$this->platform);
        if ($path!==null) {
            $this->recordRoute($path);
            return $this->frontendNavigation(quoteRs($path),$options);
        }
        $path=$this->computedVisit($url,$input) ?? quoteRs(pathOf($url,$hook));
        // From the page of another host, a path is still one of the case's own server, as in Pest.
        if ($this->hosts() || $this->served && ($this->visits>1 || str_starts_with($path,'&browser_string('))) return '{ let target=browser.address('.$path.'); let _ = '.
            $this->driver('tab.goto(&target, '.$settings.').await').'; }';
        if ($options===null) return 'page.visit('.$path.').await;';
        if ($this->frontend) return $this->frontendNavigation($path,$options);
        return '{ let target=format!("{}{}", browser.url(), '.$path.'); let _ = '.
            $this->driver('tab.goto(&target, '.$settings.').await').'; }';
    }

    private function frontendNavigation(string $path, ?string $options): string
    {
        if ($options===null) return 'browser.goto_frontend(&page, '.$path.').await;';
        $this->usesOperations=true;
        return 'browser.goto_frontend_with_options(&page, '.$path.', Some('.$options.')).await;';
    }

    private function textAssertion(string $method, E $text, callable $input): string
    {
        // Pest searches every visible text match, case-insensitively.
        // A body substring check also sees hidden nodes and does not
        // preserve the rendered text semantics of getByText().
        if ($text instanceof S\Float_ || $text instanceof S\Int_) {
            $text=new S\String_((string)$text->value);
        } elseif ($text instanceof E\UnaryMinus && ($text->expr instanceof S\Float_ || $text->expr instanceof S\Int_)) {
            $text=new S\String_((string)(-$text->expr->value));
        }
        $needle=$text instanceof S\String_ ? quoteRs($text->value).'.to_owned()'
            : 'String::from_utf8('.$input($text).'.concat_bytes()?)?';
        $matches='tab.get_by_text(&_needle, false).visible().first()';
        $check=$method==='assertDontSee' ? 'TestApp::expect_hidden(&'.$matches.').await'
            : $this->expectation($matches).'.to_be_visible().await';
        return 'let _needle = '.$needle.'; '.$this->driver($check).';';
    }

    // Frame actions must use the child frame throughout. Reject operations
    // that would reach for the outer page or its navigation helpers.
    private function frameAction(E\MethodCall $step, callable $input): string
    {
        $method=(string)$step->name;
        if (in_array($method,['assertSee','assertDontSee'],true)) {
            [$text]=argsOf($step,1);
            return $this->textAssertion($method,$this->argument($text),$input);
        }
        must(in_array($method,['click','press','fill','type','typeSlowly','clear','focus','hover','doubleClick',
            'check','uncheck','assertChecked','assertNotChecked','assertCount','assertAttribute','assertValue',
            'assertSeeIn','assertDontSeeIn','assertVisible','assertMissing','assertEnabled','assertDisabled'],true),
            $step,'unsupported iframe action');
        $args=argsOf($step,count($step->args));
        must($args,$step,'expected iframe target');
        $selector=$this->argument($args[0]);
        must($selector instanceof S\String_ && explicitBrowserSelector($selector->value),$step,'expected explicit iframe target');
        $state=['assertVisible'=>'visible','assertMissing'=>'hidden','assertEnabled'=>'enabled','assertDisabled'=>'disabled'];
        if (isset($state[$method])) {
            argsOf($step,1);
            if ($method==='assertMissing') {
                return $this->driver('TestApp::expect_hidden(&'.$this->target($selector).').await').';';
            }
            if ($method==='assertEnabled' || $method==='assertDisabled') {
                return $this->driver('TestApp::expect_enabled(&'.$this->target($selector).', '.
                    ($method==='assertEnabled'?'true':'false').').await').';';
            }
            return $this->driver($this->expectation($this->target($selector)).'.to_be_'.$state[$method].'().await').';';
        }
        if ($method==='press') {
            argsOf($step,1);
            $step=clone $step;
            $step->name=new PhpParser\Node\Identifier('click');
        }
        return $this->operation($step,'tab',$input);
    }

    // Pest refuses an empty text here, which every URL begins and ends with.
    private static function needsText(string $method): bool
    {
        return in_array($method,['assertPathBeginsWith','assertPathEndsWith','assertFragmentBeginsWith'],true);
    }

    // A check of the URL against a value of PHP, which JavaScript gets as JSON.
    private function computedLocation(string $method, string $given): string
    {
        $property=match(true) {
            str_starts_with($method,'assertFragment')=>'location.hash.slice(1)',
            str_starts_with($method,'assertScheme')=>'location.protocol.slice(0,-1)',
            str_starts_with($method,'assertPort')=>"(location.port || '80')",
            str_starts_with($method,'assertHost')=>'location.hostname',
            $method==='assertUrlIs'=>"(given.startsWith('/') ? location.pathname : (location.origin + location.pathname).replace(/\\/+$/, ''))",
            default=>'location.pathname',
        };
        // Pest reads '*' as any text there, which a computed value could have.
        $isPattern=str_ends_with($method,'Is');
        $test=match(true) {
            str_ends_with($method,'BeginsWith')=>"$property.startsWith(given)",
            str_ends_with($method,'EndsWith')=>"$property.endsWith(given)",
            str_ends_with($method,'Contains')=>"$property.includes(given)",
            str_ends_with($method,'IsNot')=>"$property !== given",
            $isPattern=>"new RegExp('^' + given.replace(/[\\\\^$.*+?()[\\]{}|]/g, '\\\\$&').replaceAll('\\\\*', '.*') + '$').test($property)",
            default=>"$property === given",
        };
        $this->usesOperations=true;
        return (self::needsText($method) ? 'if '.$given.'.is_empty() { return Err("Expected the value of '.$method.' to not be empty".into()); } ' : '').
            'let predicate=format!("() => {{ const given = {}; return {}; }}", serde_json::to_string(&'.$given.')?, '.quoteRs($test).'); '.
            $this->driver('tab.wait_for_function(&predicate, laravel_browser::playwright_rs::protocol::WaitForFunctionOptions::default().timeout('.BrowserWait::limit().')).await').';';
    }

    // Since 5.3 the plugin of the project keeps what every document says. Before, each one had its own.
    private static function remembersDocuments(): bool
    {
        static $isKept=null;
        $file=dirname((string)getenv('LARAVEL_TEST_PARSER_AUTOLOAD')).'/pestphp/pest-plugin-browser/src/Playwright/InitScript.php';
        return $isKept ??= is_file($file) && str_contains((string)file_get_contents($file),'BINDING_NAME');
    }

    private function pageOperation(E\MethodCall $call, array $args, callable $value): string
    {
        $method=(string)$call->name;
        $navigation=['refresh'=>'reload','reload'=>'reload','back'=>'go_back','forward'=>'go_forward'];
        if (isset($navigation[$method])) {
            argsOf($call,0);
            return 'let _ = '.$this->driver('tab.'.$navigation[$method].'(None).await').';';
        }
        if ($method==='submit') {
            argsOf($call,0);
            return $this->driver('tab.locator("[type=submit]").click(None).await').';';
        }
        if ($method==='goto') return $this->pageNavigation($call,$value);
        // Each case opens its own browser context, so the setting ends with the case.
        if ($method==='offline' || $method==='online') {
            argsOf($call,0);
            return $this->driver('match tab.context() { Ok(context) => context.set_offline('.
                ($method==='offline' ? 'true' : 'false').').await, Err(error) => Err(error) }').';';
        }
        if ($method==='withTimezone') {
            argsOf($call,1);
            return 'browser_timezone(&_pest_desktop, browser_string('.$value($args[0]).')?).await?;';
        }
        if ($method==='waitForEvent') {
            argsOf($call,1);
            $state=match(lit($args[0])) {
                'load'=>'Load','domcontentloaded'=>'DomContentLoaded','networkidle'=>'NetworkIdle',
                default=>throw new DomainException('unsupported browser load state'),
            };
            return $this->driver("tab.wait_for_load_state(Some(laravel_browser::playwright_rs::protocol::WaitUntil::$state)).await").';';
        }
        if (in_array($method,['assertNoConsoleLogs','assertNoJavaScriptErrors','assertNoSmoke'],true)) {
            argsOf($call,0);
            $logs=$method==='assertNoJavaScriptErrors' ? 'false' : 'true';
            $errors=$method==='assertNoConsoleLogs' ? 'false' : 'true';
            return "browser_check_document(&page, $logs, $errors, ".(self::remembersDocuments() ? 'true' : 'false').').await?;';
        }
        if ($method==='assertNoBrokenImages' || $method==='assertNoMissingImages') {
            argsOf($call,0);
            return $this->driver('tab.wait_for_load_state(None).await').'; hold_eq!(browser_script(&page, "Array.from(document.images).filter(img => !img.complete || !img.naturalWidth).length".into()).await?, Int(0));';
        }
        if ($method==='assertScript') {
            must(count($args)===1 || count($args)===2,$call,'invalid script assertion');
            $expression=$value($args[0]);
            $expected=isset($args[1]) ? $value($args[1]) : 'Bool(true)';
            return '{ let source=browser_string('.$expression.')?; let expected='.$expected.'; '.
                $this->untilHeld('hold_eq!(browser_script(&page, source.clone()).await?, expected);').' }';
        }
        argsOf($call,1);
        if ($this->written!==null && !$args[0] instanceof S\String_ && !$args[0] instanceof S\Int_ && !$args[0] instanceof S\Float_ && !$args[0] instanceof E\ConstFetch) {
            // Only the title can be a number.
            $given=$this->computed($args[0],str_starts_with($method,'assertTitle'));
            $read=match(true) {
                str_starts_with($method,'assertTitle')=>$this->driver('tab.title().await'),
                str_starts_with($method,'assertSource')=>$this->driver('tab.content().await'),
                default=>null,
            };
            if ($read===null) return $this->computedLocation($method,$given);
            if ($method==='assertTitle') return 'hold_eq!('.$read.', '.$given.'.as_str());';
            return 'hold!('.($method==='assertSourceMissing'?'!':'').$read.'.contains('.$given.'.as_str()));';
        }
        $expected=quoteRs($args[0] instanceof S\Int_ || $args[0] instanceof S\Float_ ? (string)$args[0]->value : lit($args[0]));
        $read=match(true) {
            str_starts_with($method,'assertTitle')=>$this->driver('tab.title().await'),
            str_starts_with($method,'assertSource')=>$this->driver('tab.content().await'),
            default=>null,
        };
        if ($read===null) {
            $property=match(true) {
                str_starts_with($method,'assertFragment')=>'location.hash.slice(1)',
                str_starts_with($method,'assertScheme')=>'location.protocol.slice(0,-1)',
                str_starts_with($method,'assertPort')=>"(location.port || '80')",
                str_starts_with($method,'assertHost')=>'location.hostname',
                default=>'location.pathname',
            };
            $word=$args[0] instanceof S\Int_ ? (string)$args[0]->value : lit($args[0]);
            must($word!=='' || !self::needsText($method),$call,'an empty text for '.$method);
            if (str_ends_with($method,'Is') && str_contains($word,'*')) {
                return $this->awaitPattern($property,$word);
            }
            $literal=json_encode($word,JSON_THROW_ON_ERROR);
            $predicate=match(true) {
                str_ends_with($method,'BeginsWith')=>$property.'.startsWith('.$literal.')',
                str_ends_with($method,'EndsWith')=>$property.'.endsWith('.$literal.')',
                str_ends_with($method,'Contains')=>$property.'.includes('.$literal.')',
                str_ends_with($method,'IsNot')=>$property.' !== '.$literal,
                default=>$property.' === '.$literal,
            };
            return $this->awaitLocation($predicate);
        }
        $test=match(true) {
            str_ends_with($method,'BeginsWith')=>'starts_with',
            str_ends_with($method,'EndsWith')=>'ends_with',
            str_ends_with($method,'Contains'),str_starts_with($method,'assertSource')=>'contains',
            default=>null,
        };
        if ($test) return 'hold!('.($method==='assertSourceMissing'?'!':'').$read.'.'.$test.'('.$expected.'));';
        return (str_ends_with($method,'IsNot')?'hold_ne!':'hold_eq!').'('.$read.', '.$expected.');';
    }
}
