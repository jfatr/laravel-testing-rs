<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S};

// Page-level operations that don't require an element locator.
trait BrowserPageOperations
{
    public const PAGE_ACTIONS = ['refresh','reload','back','forward','goto','submit','waitForEvent','withTimezone',
        'assertNoConsoleLogs','assertNoSmoke','assertNoMissingImages','assertNoBrokenImages','assertScript',
        'assertTitle','assertTitleContains','assertSourceHas','assertSourceMissing','assertPathContains',
        'assertPathBeginsWith','assertPathEndsWith','assertFragmentIs','assertFragmentIsNot','assertFragmentBeginsWith',
        'assertSchemeIs','assertSchemeIsNot','assertHostIs','assertHostIsNot','assertPortIs','assertPortIsNot'];

    // Pest retries URL assertions during client-side navigation. Playwright
    // keeps the predicate active when a replacement document is committed.
    private function awaitLocation(string $predicate): string
    {
        $this->usesOperations=true;
        return $this->driver('tab.wait_for_function('.quoteRs('() => '.$predicate).
            ', pw::WaitForFunctionOptions::default().timeout(5000.0)).await').';';
    }

    private function awaitPattern(string $property, string $pattern): string
    {
        $regex='^'.str_replace('\\*','.*',preg_quote($pattern)).'$';
        return $this->awaitLocation('new RegExp('.json_encode($regex,JSON_THROW_ON_ERROR).').test('.$property.')');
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
        if ($method==='goto') {
            argsOf($call,1);
            $path=frontendVisit($args[0],$this->pages);
            if ($path!==null) return 'browser.goto_frontend(&page, '.quoteRs($path).').await;';
            return 'page.visit('.quoteRs(pathOf($args[0],false)).').await;';
        }
        if ($method==='withTimezone') {
            argsOf($call,1);
            return 'let _timezone = browser_timezone(&page, browser_string('.$value($args[0]).')?).await?;';
        }
        if ($method==='waitForEvent') {
            argsOf($call,1);
            $state=match(lit($args[0])) {
                'load'=>'Load','domcontentloaded'=>'DomContentLoaded','networkidle'=>'NetworkIdle',
                default=>throw new DomainException('unsupported browser load state'),
            };
            return $this->driver("tab.wait_for_load_state(Some(laravel_browser::playwright_rs::protocol::WaitUntil::$state)).await").';';
        }
        if ($method==='assertNoConsoleLogs' || $method==='assertNoSmoke') {
            argsOf($call,0);
            return 'assert!(page.playwright().console_messages().is_empty(), "unexpected console messages");'.
                ($method==='assertNoSmoke'?' assert!(page.playwright().page_errors().is_empty(), "unexpected JavaScript errors");':'');
        }
        if ($method==='assertNoBrokenImages' || $method==='assertNoMissingImages') {
            argsOf($call,0);
            return $this->driver('tab.wait_for_load_state(None).await').'; assert_eq!(browser_script(&page, "Array.from(document.images).filter(img => !img.complete || !img.naturalWidth).length".into()).await?, Int(0));';
        }
        if ($method==='assertScript') {
            must(count($args)===1 || count($args)===2,$call,'invalid script assertion');
            $expression=$value($args[0]);
            $expected=isset($args[1]) ? $value($args[1]) : 'Bool(true)';
            return 'assert_eq!(browser_script(&page, browser_string('.$expression.')?).await?, '.$expected.');';
        }
        argsOf($call,1);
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
        if ($test) return 'assert!('.($method==='assertSourceMissing'?'!':'').$read.'.'.$test.'('.$expected.'));';
        return (str_ends_with($method,'IsNot')?'assert_ne!':'assert_eq!').'('.$read.', '.$expected.');';
    }
}
