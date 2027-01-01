<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S, Identifier};

require_once __DIR__.'/browser-page.php';

// Keep the operation names shared with the independent source inventory.
trait BrowserOperations
{
    use BrowserPageOperations;

    public const READS = ['allInnerTexts','content','innerHTML','script','evaluate','value','attribute','innerText','text','textContent','inputValue',
        'getAttribute','isVisible','isEnabled','isDisabled','isHidden','isChecked','count','boundingBox'];
    public const ACTIONS = [...self::PAGE_ACTIONS,'assertScreenshotMatches','assertNoAccessibilityIssues','script','evaluate','addInitScript','screenshot','resize','type','typeSlowly','select','selectOption',
        'screenshotElement','append','rightClick','drag','assertSelected','assertNotSelected','assertValueIsNot',
        'assertDataAttribute','assertAriaAttribute','assertPresent','assertNotPresent','assertSeeLink','assertDontSeeLink',
        'assertSeeAnythingIn','assertSeeNothingIn','assertSourceInHas','assertSourceInMissing','assertButtonEnabled',
        'assertButtonDisabled','radio','assertRadioSelected','assertRadioNotSelected','assertIndeterminate',
        'keys','check','uncheck','hover','focus','clear','scrollIntoViewIfNeeded','waitForElementState','doubleClick','attach','setInputFiles',
        'assertPathIsNot','assertQueryStringHas','assertQueryStringMissing',
        'assertAttribute','assertAttributeMissing','assertAttributeContains','assertAttributeDoesntContain',
        'assertValue','assertChecked','assertNotChecked','assertCount','assertSeeIn','assertDontSeeIn',
        'assertFocused','assertNotFocused'];
    private array $handles = [];
    private bool $usesOperations = false;

    private function integer(E $x, int $min=0, int $max=2147483647): int
    {
        $x=$this->argument($x);
        must($x instanceof S\Int_ && $x->value >= $min && $x->value <= $max,$x,'invalid browser integer');
        return $x->value;
    }

    // A number that a step takes, also when only the test knows it.
    private function runtimeInteger(E $x, int $min, int $max): string
    {
        $x=$this->argument($x);
        if ($x instanceof S\Int_ || $x instanceof E\UnaryMinus || $this->written===null) return (string)$this->integer($x,$min,$max);
        $id='browser_count_'.count($this->written);
        $this->written[$id]=[$x,null];
        return 'browser_size('.$id.')?';
    }

    // The milliseconds between two keys, a float in Rust.
    private function pause(E $x): string
    {
        $limit=$this->argument($x);
        if ($limit instanceof S\Int_ || $limit instanceof E\UnaryMinus || $this->written===null) return $this->integer($limit).'.0';
        $id='browser_count_'.count($this->written);
        $this->written[$id]=[$limit,null];
        return $id.' as f64';
    }

    private function strings(E $x, bool $numbers=false): string
    {
        $values=[];
        $x=$this->argument($x);
        if ($x instanceof E\Array_) {
            foreach ($x->items as $item) {
                must($item && !$item->key && !$item->byRef && !$item->unpack,$x,'expected browser list');
                $values[]=$this->argument($item->value);
            }
        } else $values[]=$x;
        if (!$values) return '&[] as &[&str]';
        return '&['.implode(', ',array_map(static fn($v)=>quoteRs($numbers && $v instanceof S\Int_ ? (string)$v->value : lit($v)),$values)).']';
    }

    // The values of a step that only PHP knows: name in Rust => the code that asks for it. Null out of a step.
    private ?array $written=null;

    // Each one is asked for once, before the step, however many times Rust repeats the check. The plugin is strict:
    // a parameter of texts takes no number. 'nullable' is a text, a number or null.
    private function computed(E $x, bool|string $isNumber=false): string
    {
        $id='browser_given_'.count($this->written);
        $this->written[$id]=[$x,$isNumber];
        return $id;
    }

    // The selectors that PHP computes, `$page->page()->locator($selector)->first()`, asked for once and before the read.
    private function withSelectors(E $x, callable $value, array &$lines): E
    {
        if ($this->late() || !$x instanceof E\MethodCall || !$x->name instanceof Identifier || $x->isFirstClassCallable()) return $x;
        $method=(string)$x->name;
        for ($root=$x->var; $root instanceof E\MethodCall; $root=$root->var);
        if (!$root instanceof E\Variable || !is_string($root->name) || $root->name!==$this->page && !isset($this->handles[$root->name])) return $x;
        $copy=clone $x;
        $copy->var=$this->withSelectors($x->var,$value,$lines);
        $first=$x->args[0]->value ?? null;
        if ($method==='unstrict' && $first instanceof E\ArrowFunction && !$first->params) {
            $callback=clone $first;
            $callback->expr=$this->withSelectors($first->expr,$value,$lines);
            $copy->args=[new PhpParser\Node\Arg($callback)];
            return $copy;
        }
        if ($method==='nth' && $first && !$this->argument($first) instanceof S\Int_ && !$this->argument($first) instanceof E\UnaryMinus && !$first->hasAttribute('rustPosition')) {
            $name='_position_'.$this->readIndex++;
            $this->usesOperations=true;
            $lines[]="let $name = browser_position(".$value($first).')?;';
            $copy->args=[new PhpParser\Node\Arg(new E\Variable($name,['rustPosition'=>$name]+$first->getAttributes()))];
            return $copy;
        }
        $isRead=in_array($method,self::READS,true) && !in_array($method,['script','evaluate','content'],true) && $this->handle($copy->var)==='tab';
        if (!$first || $method!=='locator' && !$isRead || $this->argument($first) instanceof S\String_ || $first->hasAttribute('rustSelector')) return $copy;
        $name='_selector_'.$this->readIndex++;
        $this->usesOperations=true;
        $lines[]="let $name: &'static str = browser_string(".$value($first).')?.leak();';
        $copy->args=[new PhpParser\Node\Arg(new E\Variable($name,['rustSelector'=>$name]+$first->getAttributes())),...array_slice($x->args,1)];
        return $copy;
    }

    private function target(E $selector): string
    {
        if ($name=$selector->getAttribute('rustSelector')) return "tab.locator($name)";
        return 'tab.locator('.quoteRs(lit($this->argument($selector))).')';
    }

    private function field(E $selector): string
    {
        if ($name=$selector->getAttribute('rustSelector')) return "browser_field(&tab,$name).await?";
        $selector=$this->argument($selector);
        if ($selector instanceof S\String_ && self::isLate($selector->value)) return 'browser_field(&tab,'.quoteRs($selector->value).').await?';
        if (!$selector instanceof S\String_ && $this->written!==null) return 'browser_field(&tab,&'.$this->computed($selector).').await?';
        $name=lit($selector);
        if (explicitBrowserSelector($name)) return $this->target($selector);
        if (str_starts_with($name,'@')) {
            $id=json_encode(substr($name,1),JSON_THROW_ON_ERROR|JSON_UNESCAPED_UNICODE);
            return 'tab.locator('.quoteRs("[data-testid=$id], [data-test=$id]").').first()';
        }
        return 'browser_field(&tab,'.quoteRs($name).').await?';
    }

    // A handle is stored as a lazy locator expression, never as a DOM snapshot.
    private function handle(E $node): ?string
    {
        if ($node instanceof E\Variable && is_string($node->name)) {
            return $this->handles[$node->name] ?? ($node->name===$this->page ? 'tab' : null);
        }
        if (!$node instanceof E\MethodCall || !$node->name instanceof Identifier) return null;
        $parent=$this->handle($node->var);
        if ($parent===null) return null;
        return $this->handleStep($parent,$node);
    }

    private function handleStep(string $parent,E\MethodCall $node): ?string
    {
        $method=(string)$node->name;
        if ($method==='page' && $parent==='tab') { argsOf($node,0); return 'tab'; }
        if ($method==='locator') {
            [$selector]=argsOf($node,1);
            return $parent.substr($this->target($selector),3);
        }
        if ($parent==='tab') return null;
        if ($method==='nth') {
            [$pos]=argsOf($node,1);
            if ($name=$pos->getAttribute('rustPosition')) return $parent.".nth($name)";
            $n=$pos instanceof E\UnaryMinus ? -$this->integer($pos->expr) : $this->integer($pos);
            return $parent.'.nth('.$n.')';
        }
        if (!in_array($method,['first','last'],true)) return null;
        argsOf($node,0);
        return $parent.'.'.$method.'()';
    }

    private function stepTarget(E\MethodCall $call, ?callable $value=null, ?string &$setup=null): string
    {
        $target='tab';
        foreach ($call->getAttribute('locatorChain',[]) as $step) {
            if ($value && (string)$step->name==='locator') {
                [$selector]=argsOf($step,1);
                if (!$selector instanceof S\String_) {
                    $id='_query_'.strlen($setup);
                    $setup.='let '.$id.'=browser_string('.$value($selector).')?; ';
                    $target.='.locator(&'.$id.')';
                    continue;
                }
            }
            $target=$this->handleStep($target,$step);
            must($target!==null,$step,'unknown locator step');
        }
        if ($call->getAttribute('loose') && !in_array((string)$call->name,['allInnerTexts','count'],true)) $target.='.first()';
        return $target;
    }

    private function unwrapLocator(E $expr): E
    {
        if (!$expr instanceof E\MethodCall || !$expr->name instanceof Identifier ||
            (string)$expr->name!=='unstrict' || $this->handle($expr->var)!=='tab') return $expr;
        [$callback]=argsOf($expr,1);
        must($callback instanceof E\ArrowFunction && !$callback->byRef && !$callback->params &&
            $callback->expr instanceof E\MethodCall && $callback->expr->name instanceof Identifier &&
            ($target=$this->handle($callback->expr->var))!==null && $target!=='tab',$expr,'expected locator callback');
        $read=clone $callback->expr;
        if (!in_array((string)$read->name,['count','allInnerTexts'],true)) $read->var=new E\MethodCall($read->var,'first');
        return $read;
    }

    private function driver(string $expr): string
    {
        $source=$this->frameScope ? 'frame' : 'page.playwright()';
        return '{ let tab = '.$source.'.clone(); laravel_browser::run(async move { '.$expr.' }).await? }';
    }

    private function readOperation(E\MethodCall $call, string $handle, callable $value): string
    {
        $method=(string)$call->name;
        $args=array_map($this->argument(...),argsOf($call,count($call->args)));
        // A direct text read needs only the Playwright locator. Keep the
        // nullable result without bringing in the JSON script adapter.
        if ($method==='text' && $handle==='tab' && count($args)===1 && $args[0] instanceof S\String_ &&
            explicitBrowserSelector($args[0]->value)) {
            return $this->driver($this->target($args[0]).'.text_content().await').'.map_or(Null, |v| text(&v))';
        }
        $this->usesOperations=true;
        if (in_array($method,['script','evaluate'],true)) {
            must($handle==='tab' && (count($args)===1 || $method==='evaluate' && count($args)===2),$call,'expected page script');
            if (count($args)===2) return 'browser_script_with(&page, browser_string('.$value($args[0]).')?, '.$value($args[1]).').await?';
            // Pest repeats the script of its own page, and never one that Playwright's page evaluates.
            return ($method==='evaluate' ? 'browser_script' : 'browser_script_until').'(&page, browser_string('.$value($args[0]).')?).await?';
        }
        if ($method==='text') must($handle==='tab',$call,'expected page text selector');
        if ($method==='content') {
            must($handle==='tab' && !$args,$call,'expected page content');
            return 'text(&'.$this->driver('tab.content().await').')';
        }
        if ($handle==='tab') {
            must($args,$call,'missing browser selector');
            $handle=$this->field(array_shift($args));
        }
        if (in_array($method,['count','isVisible','isHidden'],true)) {
            must(!$args,$call,'unexpected locator arguments');
            $query=$method==='count'?'locator_count':'locator_visible';
            $read=$this->driver("TestApp::$query(&$handle).await");
            if ($method==='count') $read.='.min(100)';
            return 'browser_value(serde_json::to_value('.($method==='isHidden'?'!':'').$read.')?)?';
        }
        if ($method==='screenshot') {
            must(count($args)<2 && !$this->frameScope,$call,'unexpected locator arguments');
            return 'text(&browser_base64(&'.$this->driver($handle.'.screenshot('.$this->pictureOptions($args[0] ?? null,$call).').await').'))';
        }
        if ($method==='boundingBox') {
            must(!$args && !$this->frameScope,$call,'unexpected locator arguments');
            return 'browser_place('.$this->driver('browser_box(&tab, '.$handle.').await').')';
        }
        $access=match($method) {
            'value','inputValue'=>'input_value(None)',
            'allInnerTexts'=>'all_inner_texts()', 'innerHTML'=>'inner_html()', 'innerText'=>'inner_text()', 'text','textContent'=>'text_content()',
            'isEnabled'=>'is_enabled()', 'isDisabled'=>'is_disabled()',
            'isChecked'=>'is_checked()',
            'getAttribute','attribute'=> 'get_attribute('.quoteRs(lit(array_shift($args) ?? $call)).')',
        };
        must(!$args,$call,'unexpected locator arguments');
        return 'browser_value(serde_json::to_value('.$this->driver("$handle.$access.await").')?)?';
    }

    // Pest checks the top-level parse_str key. Bracketed values
    // are arrays, which exist but cannot equal a string. A later
    // scalar replaces an earlier array or scalar of the same name.
    private const QUERY_VALUE = <<<'JS'
        (key => {
            let result = null;
            for (const [raw, value] of new URLSearchParams(location.search)) {
                const name = raw.replace(/^ +/, "").split("\0", 1)[0];
                const bracket = name.indexOf("[");
                const nested = bracket >= 0 && name.includes("]", bracket + 1);
                const root = nested ? name.slice(0, bracket) : name;
                if (root && root.replace(/[ .\[]/g, "_") === key) result = nested ? [] : value;
            }
            return result;
        })
        JS;

    private function screenshotOptions(E\MethodCall $call, array $names): array
    {
        $params=[];
        $named=false;
        foreach ($call->args as $i=>$arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->unpack && !$arg->byRef,$call,'invalid screenshot argument');
            must(!$named || $arg->name,$call,'positional after named argument');
            $named=(bool)$arg->name;
            $name=$arg->name ? (string)$arg->name : ($names[$i] ?? '');
            must(in_array($name,$names,true) && !isset($params[$name]),$call,'invalid screenshot parameter');
            $params[$name]=$this->argument($arg->value);
        }
        $full=$params['fullPage'] ?? null;
        must(!$full || ($full instanceof E\ConstFetch && in_array(strtolower((string)$full->name),['true','false'],true)),$call,'expected fullPage flag');
        $params['fullPage']=$full ? strtolower((string)$full->name) : 'true';
        return $params;
    }

    private function screenshot(E\MethodCall $call): string
    {
        $this->usesOperations=true;
        $element=(string)$call->name==='screenshotElement';
        $params=$this->screenshotOptions($call,$element ? ['selector','filename'] : ['fullPage','filename']);
        $file=$params['filename'] ?? null;
        $name=!$file || ($file instanceof E\ConstFetch && strtolower((string)$file->name)==='null') ? 'screenshot' : lit($file);
        must(preg_match('/^[a-zA-Z0-9_-][a-zA-Z0-9_. -]*$/D',$name),$call,'invalid screenshot name');
        $selector=$element ? 'Some('.quoteRs(lit($params['selector'] ?? $call)).')' : 'None';
        return 'browser_capture(&page, '.$selector.', '.$params['fullPage'].', '.quoteRs(preg_replace('/\.png$/i','',$name)).').await?;';
    }

    // Webpage::click forwards a Playwright options array. Only literal
    // options are translated; anything else stays in review.
    private function clickOptions(E $options, E\MethodCall $call): string
    {
        if ($options instanceof E\ConstFetch && strtolower((string)$options->name)==='null') return 'None';
        must($options instanceof E\Array_,$call,'unsupported click options');
        $flag=function (E $v) use ($call): string {
            must($v instanceof E\ConstFetch && in_array($b=strtolower((string)$v->name),['true','false'],true),$call,'expected click flag');
            return $b;
        };
        $number=function (E $v) use ($call): string {
            must(($v instanceof S\Int_ || $v instanceof S\Float_) && $v->value>=0,$call,'expected click number');
            return var_export((float)$v->value,true);
        };
        $calls=[];
        foreach ($options->items as $item) {
            must($item && !$item->unpack && !$item->byRef && $item->key instanceof S\String_ && !isset($calls[$item->key->value]),$call,'unsupported click options');
            $v=$this->argument($item->value);
            $calls[$item->key->value]=match ($item->key->value) {
                'force'=>'force('.$flag($v).')',
                'trial'=>'trial('.$flag($v).')',
                'noWaitAfter'=>'no_wait_after('.$flag($v).')',
                'delay'=>'delay('.$number($v).')',
                'timeout'=>'timeout('.$number($v).')',
                'clickCount'=>'click_count('.$this->integer($v,1,100).')',
                'button'=>'button(laravel_browser::playwright_rs::protocol::MouseButton::'.match ($v instanceof S\String_ ? $v->value : '') {
                    'left'=>'Left','right'=>'Right','middle'=>'Middle',default=>throw new DomainException('unsupported click button'),
                }.')',
                'modifiers'=>'modifiers(vec!['.implode(', ',array_map(function ($m) use ($call) {
                    must($m && !$m->key && $m->value instanceof S\String_ &&
                        in_array($m->value->value,['Alt','Control','ControlOrMeta','Meta','Shift'],true),$call,'unsupported click modifier');
                    return 'laravel_browser::playwright_rs::protocol::KeyboardModifier::'.$m->value->value;
                },$v instanceof E\Array_ ? $v->items : throw new DomainException('expected click modifiers'))).'])',
                default=>throw new DomainException('unsupported click option '.$item->key->value),
            };
        }
        return $calls ? 'pw::ClickOptions::builder().'.implode('.',$calls).'.build()' : 'None';
    }

    // The options of `$locator->screenshot([...])`, whose picture the test keeps.
    private function pictureOptions(?E $options, E\MethodCall $call): string
    {
        if (!$options) return 'None';
        must($options instanceof E\Array_,$call,'unsupported screenshot options');
        $calls=[];
        foreach ($options->items as $item) {
            must($item && !$item->unpack && !$item->byRef && $item->key instanceof S\String_ && !isset($calls[$item->key->value]),$call,'unsupported screenshot options');
            $value=$this->argument($item->value);
            $text=$value instanceof S\String_ ? $value->value : '';
            $calls[$item->key->value]=match ([$item->key->value,$text]) {
                ['type','jpeg']=>'screenshot_type(pw::ScreenshotType::Jpeg)', ['type','png']=>'screenshot_type(pw::ScreenshotType::Png)',
                ['quality','']=>'quality('.$this->integer($value,0,100).')',
                ['animations','disabled']=>'animations(pw::Animations::Disabled)', ['animations','allow']=>'animations(pw::Animations::Allow)',
                ['caret','hide']=>'caret(pw::Caret::Hide)', ['caret','initial']=>'caret(pw::Caret::Initial)',
                ['scale','css']=>'scale(pw::Scale::Css)', ['scale','device']=>'scale(pw::Scale::Device)',
                default=>throw new DomainException('unsupported screenshot option '.$item->key->value),
            };
        }
        return $calls ? 'pw::ScreenshotOptions::builder().'.implode('.',$calls).'.build()' : 'None';
    }

    // Pest repeats a check until it holds or its time ends: a page renders after the request ends.
    private function operation(E\MethodCall $call, string $handle, callable $value): string
    {
        if ($this->late()) {
            [$call,$late]=$this->lateArguments($call,$value);
            $step=$this->stepCode($call,$handle,$value);
            if ($late!=='') $step=$this->withLate($step,$call);
            return $late.(self::isCheck($step) ? $this->untilHeld($step) : $step);
        }
        $outer=$this->written;
        $this->written=[];
        try {
            $step=$this->stepCode($call,$handle,$value);
            if ($this->written) return $this->withValues($step,$value);
        } finally { $this->written=$outer; }
        return self::isCheck($step) ? $this->untilHeld($step) : $step;
    }

    private static function isCheck(string $step): bool
    {
        return preg_match('/^(?:\{ let tab = .*?; )?(?:hold(?:_eq|_ne)?!\(|if let Some\(attribute\))/s',$step)===1;
    }

    private function withValues(string $step, callable $value): string
    {
        $given=$own='';
        foreach ($this->written as $id=>[$x,$isNumber]) {
            $code=$value($x);
            if ($isNumber===null) {
                $given.='let Int(_'.$id.') = '.$code.' else { return Err("expected a whole number for the browser".into()); }; let _'.$id.' = usize::try_from(_'.$id.')?; ';
                $own.='let '.$id.' = _'.$id.'; ';
                continue;
            }
            if ($isNumber==='nullable') {
                $given.='let _'.$id.' = match '.$code.' { Null => None, value @ (Text(_) | Int(_) | Float(_)) => Some(String::from_utf8(value.concat_bytes()?)?), '.
                    '_ => return Err("expected a text, a number or null for the browser".into()) }; ';
                $own.='let '.$id.' = _'.$id.'.clone(); ';
                continue;
            }
            $given.='let _'.$id.' = '.($isNumber ? 'match '.$code.' { value @ (Text(_) | Int(_) | Float(_)) => String::from_utf8(value.concat_bytes()?)?, '.
                '_ => return Err("expected a text or a number for the browser".into()) }' : 'browser_string('.$code.')?').'; ';
            $own.='let '.$id.' = _'.$id.'.clone(); ';
        }
        $isCheck=self::isCheck($step);
        return '{ '.$given.($isCheck ? $this->untilHeld($own.$step) : $own.$step).' }';
    }

    private function untilHeld(string $step): string
    {
        return 'until_held!({ '.$step.' });';
    }

    private function stepCode(E\MethodCall $call, string $handle, callable $value): string
    {
        $this->usesOperations=true;
        $method=(string)$call->name;
        if ($method==='assertScreenshotMatches') {
            must($handle==='tab' && !$this->frameScope,$call,'expected a page screenshot assertion');
            $options=$this->screenshotOptions($call,['fullPage','openDiff']);
            $open=$options['openDiff'] ?? null;
            must(!$open || ($open instanceof E\ConstFetch && in_array(strtolower((string)$open->name),
                ['null','true','false'],true)),$call,'expected openDiff flag');
            $diff=match ($open ? strtolower((string)$open->name) : 'null') {
                'true'=>'Some(true)', 'false'=>'Some(false)', default=>'None',
            };
            $this->snapshots=true;
            return '_snapshots.check(&page, '.$options['fullPage'].', '.$diff.').await?;';
        }
        if ($method==='assertNoAccessibilityIssues') {
            $arg=$call->args[0] ?? null;
            must($handle==='tab' && count($call->args)<=1 && (!$arg ||
                ($arg instanceof PhpParser\Node\Arg && !$arg->byRef && !$arg->unpack &&
                (!$arg->name || (string)$arg->name==='level'))),$call,'expected a page and optional accessibility level');
            $level=$arg ? $this->integer($arg->value,0,3) : 1;
            return 'browser_accessibility(&page, '.$level.').await?;';
        }
        if ($method==='screenshot' || $method==='screenshotElement') {
            must($handle==='tab',$call,'expected page screenshot');
            return $this->screenshot($call);
        }
        if ($method==='script' || $method==='evaluate') {
            return 'let _ = '.$this->readOperation($call,$handle,$value).';';
        }
        if ($method==='addInitScript') {
            must($handle==='tab' && !$this->late(),$call,'expected a page for its script');
            return 'browser_init_script(&page, browser_string('.$value(argsOf($call,1)[0]).')?).await?;';
        }
        $args=array_map($this->argument(...),argsOf($call,count($call->args)));
        if (in_array($method,self::PAGE_ACTIONS,true)) {
            must($handle==='tab',$call,'expected page receiver');
            return $this->pageOperation($call,$args,$value);
        }
        if ($method==='resize') {
            must($handle==='tab' && count($args)===2,$call,'expected viewport dimensions');
            $w=$this->runtimeInteger($args[0],1,65535);
            $h=$this->runtimeInteger($args[1],1,65535);
            return "browser.pest_resize(&page, &_pest_desktop, $w, $h).await?;";
        }
        if (in_array($method,['assertPathIsNot','assertQueryStringHas','assertQueryStringMissing'],true)) {
            must($handle==='tab' && count($args)>=1 && count($args)<=($method==='assertQueryStringHas'?2:1),$call,'invalid URL assertion');
            $name=$method==='assertPathIsNot' && !$args[0] instanceof S ? '' : lit($args[0]);
            $given=$args[1] ?? null;
            if ($given && !$this->late() && $this->written!==null && !$given instanceof S && !($given instanceof E\ConstFetch && strtolower((string)$given->name)==='null')) {
                // Without a value it only has to be there.
                $id=$this->computed($given,'nullable');
                $read=quoteRs(self::QUERY_VALUE.'('.json_encode($name,JSON_THROW_ON_ERROR).')');
                return 'let predicate=match &'.$id.' { None => format!("() => {} !== null", '.$read.'), Some(value) => format!("() => {} === {}", '.$read.', serde_json::to_string(value)?) }; '.
                    $this->driver('tab.wait_for_function(&predicate, pw::WaitForFunctionOptions::default().timeout('.BrowserWait::limit().')).await').';';
            }
            if ($method==='assertPathIsNot' && !$this->late() && $this->written!==null && !$args[0] instanceof S) {
                $id=$this->computed($args[0]);
                return 'let predicate=format!("() => location.pathname !== {}", serde_json::to_string(&'.$id.')?); '.
                    $this->driver('tab.wait_for_function(&predicate, pw::WaitForFunctionOptions::default().timeout('.BrowserWait::limit().')).await').';';
            }
            if ($method==='assertPathIsNot') return $this->awaitLocation('location.pathname !== '.json_encode($name,JSON_THROW_ON_ERROR));
            $read=self::QUERY_VALUE.'('.json_encode($name,JSON_THROW_ON_ERROR).')';
            $expected=$args[1] ?? null;
            if ($expected instanceof E\ConstFetch && strtolower((string)$expected->name)==='null') $expected=null;
            if ($expected) return $this->awaitLocation($read.' === '.json_encode(lit($expected),JSON_THROW_ON_ERROR));
            return $this->awaitLocation($read.($method==='assertQueryStringHas'?' !== null':' === null'));
        }
        $locator=$handle!=='tab';
        $prefix='';
        if ($method==='waitForElementState') {
            must($locator && !$this->frameScope && in_array(count($args),[1,2],true),$call,'expected a locator and the state of its element');
            $state=lit($args[0]);
            must(in_array($state,['visible','hidden','stable','enabled','disabled','editable'],true),$call,'unknown state of an element');
            $limit='None';
            if (isset($args[1])) {
                $item=$args[1] instanceof E\Array_ && count($args[1]->items)===1 ? $args[1]->items[0] : null;
                must($item && $item->key instanceof S\String_ && $item->key->value==='timeout' && !$item->unpack && !$item->byRef,$call,'unsupported options of an element state');
                $limit='Some('.$this->integer($item->value).'.0)';
            }
            return 'if !'.$this->driver('browser_element_state(&tab, '.$handle.', '.quoteRs($state).', '.$limit.').await').' { return Err("Element not found".into()); }';
        }
        if (!$locator) {
            must($args,$call,'expected action selector');
            $selector=array_shift($args);
            if (in_array($method,['radio','assertRadioSelected','assertRadioNotSelected','check','uncheck','assertChecked','assertNotChecked','assertIndeterminate'],true)) {
                if (count($args)===1 && $args[0] instanceof E\ConstFetch &&
                    strtolower((string)$args[0]->name)==='null') $args=[];
                if ($method==='assertRadioNotSelected' && !$args) {
                    $name=quoteRs(lit($selector));
                    return 'hold!(!'.$this->driver('let group=browser_fields(&tab, '.$name.').await?; '.
                        'for index in 0..TestApp::locator_count(&group).await? { if group.nth(index as i32).is_checked().await? { return Ok(true); } } '.
                        'Ok::<bool,laravel_browser::playwright_rs::Error>(false)').', "radio group has a selection");';
                }
                if ($args) {
                    $option=array_shift($args);
                    $name=lit($selector);
                    $css=explicitBrowserSelector($name) ? $name : '[name='.json_encode($name,JSON_THROW_ON_ERROR).']';
                    $option=$option instanceof S\Int_ ? (string)$option->value : lit($option);
                    $selector=new S\String_($css.'[value='.json_encode($option,JSON_THROW_ON_ERROR).']');
                } else must(!in_array($method,['radio','assertRadioSelected'],true),$call,'missing radio value');
                $method=match($method) {
                    'radio'=>'check','assertRadioSelected'=>'assertChecked','assertRadioNotSelected'=>'assertNotChecked',
                    default=>$method
                };
            }
            if ($method==='assertCount' && !$this->frameScope) {
                $handle='browser_fields(&tab,'.($selector instanceof S\String_ || $this->written===null ? quoteRs(lit($selector)) : '&'.$this->computed($selector)).').await?';
            } elseif (!$selector instanceof S\String_ && in_array($method,['type','typeSlowly','fill'],true)) {
                $prefix='let browser_selector=browser_string('.$value($selector).')?; ';
                $handle='browser_field(&tab,&browser_selector).await?';
            } else {
                $handle=$this->field($selector);
            }
        }
        if ($method==='assertAriaAttribute' || $method==='assertDataAttribute') {
            $args[0]=new S\String_(($method==='assertAriaAttribute'?'aria-':'data-').lit($args[0] ?? $call));
            $method='assertAttribute';
        }
        $n=count($args);
        // Only the last one can be a number.
        $get=function (int $i) use ($args,$call,$method): string {
            $arg=$args[$i] ?? $call;
            if ($arg instanceof S\String_ || $arg===$call || $arg instanceof S\Int_ || $arg instanceof S\Float_ || $arg instanceof E\ConstFetch || $arg instanceof E\Array_)
                return quoteRs(lit($arg));
            return $this->computed($arg,$i===count($args)-1 && !in_array($method,['assertSourceInHas','assertSourceInMissing','assertAttributeMissing','press'],true)).'.as_str()';
        };
        $required=match($method) {
            'type','fill','select','selectOption','keys','press','attach','setInputFiles','assertAttributeMissing',
            'append','drag','assertSelected','assertNotSelected','assertValueIsNot','assertSourceInHas','assertSourceInMissing',
            'assertValue','assertCount','assertSeeIn','assertDontSeeIn'=>1,
            'assertAttribute','assertAttributeContains','assertAttributeDoesntContain'=>2,
            'typeSlowly'=>$n===2?2:1,
            'click'=>$n===1?1:0,
            default=>0
        };
        must($n===$required,$call,'invalid '.$method.' arguments');
        if (in_array($method,['assertPresent','assertNotPresent','assertDontSeeLink'],true)) {
            $count=$this->driver("TestApp::locator_count(&$handle).await");
            return 'hold!('.$count.($method==='assertPresent'?' > 0':' == 0').');';
        }
        if (in_array($method,['assertSeeLink',
            'assertButtonEnabled','assertButtonDisabled','assertSeeAnythingIn','assertSeeNothingIn','assertIndeterminate'],true)) {
            if ($method==='assertIndeterminate') return 'hold!('.$this->driver("TestApp::locator_indeterminate(&$handle).await").');';
            [$action,$suffix]=match($method) {
                'assertSeeLink'=>['is_visible()', ''],
                'assertButtonEnabled'=>['is_enabled()', ''],
                'assertButtonDisabled'=>['is_disabled()', ''],
                default=>['text_content()', '.unwrap_or_default().is_empty()']
            };
            return 'hold!('.($method==='assertSeeAnythingIn'?'!':'').$this->driver("$handle.$action.await").$suffix.');';
        }
        if ($method==='assertFocused' || $method==='assertNotFocused') {
            // Pest checks every matching element, including those in a shadow root.
            return 'hold!('.($method==='assertNotFocused'?'!':'').$this->driver("TestApp::locator_focused(&$handle).await").', '.quoteRs('expected element '.($method==='assertNotFocused'?'not ':'').'to be focused').');';
        }
        if (in_array($method,['assertValue','assertValueIsNot','assertSelected','assertNotSelected'],true)) {
            $expected=$args[0] instanceof S\Int_ || $args[0] instanceof S\Float_ ? quoteRs((string)$args[0]->value) : $get(0);
            $assert=in_array($method,['assertNotSelected','assertValueIsNot'],true)?'hold_ne!':'hold_eq!';
            return $assert.'('.$this->driver("$handle.input_value(None).await").', '.$expected.');';
        }
        if ($method==='assertSourceInHas' || $method==='assertSourceInMissing') {
            return 'hold!('.($method==='assertSourceInHas'?'':'!').$this->driver("$handle.inner_html().await").'.contains('.$get(0).'));';
        }
        if (str_starts_with($method,'assertAttribute')) {
            $read=$this->driver($handle.'.get_attribute('.$get(0).').await');
            if ($method==='assertAttributeMissing') return 'hold!('.$read.'.is_none());';
            $expected=$args[1] instanceof S\Int_ || $args[1] instanceof S\Float_ ? quoteRs((string)$args[1]->value) : $get(1);
            if ($method==='assertAttribute') return 'hold_eq!('.$read.'.as_deref(), Some('.$expected.'));';
            if ($method==='assertAttributeDoesntContain') {
                return 'if let Some(attribute) = '.$read.' { hold!(!attribute.contains('.$expected.')); _checks.set(_checks.get() + 1); }';
            }
            return 'hold!('.$read.'.ok_or("missing attribute")?.contains('.$expected.'));';
        }
        if ($method==='assertCount' || $method==='assertDontSeeIn') {
            if ($method==='assertDontSeeIn') $handle.='.get_by_text('.$get(0).', false)';
            $count=$this->driver("TestApp::locator_count(&$handle).await");
            if ($method==='assertCount') $count.='.min(100)';
            $wanted='0';
            if ($method==='assertCount' && $this->written!==null && !$args[0] instanceof S\Int_ && !$args[0] instanceof E\UnaryMinus && !$args[0] instanceof S\String_) {
                $wanted='browser_count_'.count($this->written);
                $this->written[$wanted]=[$args[0],null];
            } elseif ($method==='assertCount') $wanted=$this->integer($args[0]);
            return 'hold_eq!('.$count.', '.$wanted.');';
        }
        if (in_array($method,['assertChecked','assertNotChecked','assertSeeIn'],true)) {
            [$read,$want]=match($method) {
                'assertChecked','assertNotChecked'=>['is_checked()',$method==='assertChecked'?'true':'false'],
                'assertSeeIn'=>['get_by_text('.$get(0).', false).is_visible()','true'],
            };
            $actual=$this->driver("$handle.$read.await");
            return 'hold_eq!('.$actual.', '.$want.');';
        }
        if ($method==='keys') {
            // Each key takes a selector of its own, which its future keeps.
            preg_match_all('/\bbrowser_given_\d+\b/',$handle,$given);
            $copies=implode('',array_map(static fn($id)=>"let $id = $id.clone(); ",array_unique($given[0])));
            return 'for key in '.$this->strings($args[0]).' { '.$copies.$this->driver("$handle.press(key, None).await").'; }';
        }
        $clickOptions=$method==='click' && $n ? $this->clickOptions($args[0],$call) : 'None';
        if (in_array($method,['select','selectOption'],true)) {
            return $prefix.$this->driver('browser_select('.$handle.', '.$this->strings($args[0],true).').await').';';
        }
        if ($method==='append') {
            $input='let suffix = browser_string('.$value($args[0]).')?; ';
            return $input.$this->driver('let field = '.$handle.'; let mut original = field.input_value(None).await?; original.push_str(&suffix); field.fill(&original,None).await').';';
        }
        if (in_array($method,['type','typeSlowly','fill','attach','setInputFiles'],true)) {
            $prefix.='let browser_input = browser_string('.$value($args[0]).')?; ';
        }
        $action=match($method) {
            'type','fill'=>$locator && $method==='type' ? 'press_sequentially(&browser_input, None)' : 'fill(&browser_input, None)',
            'typeSlowly'=>'press_sequentially(&browser_input, pw::PressSequentiallyOptions::builder().delay('.($n===2 ? $this->pause($args[1]) : '100.0').').build())',
            'press'=>'press('.$get(0).', None)',
            'click'=>'click('.$clickOptions.')',
            'doubleClick'=>'dblclick(None)',
            'rightClick'=>'click(pw::ClickOptions::builder().button(laravel_browser::playwright_rs::protocol::MouseButton::Right).build())',
            'drag'=>'drag_to(&'.$this->field($args[0]).', None)',
            'check','uncheck','clear','hover'=>$method.'(None)',
            'focus'=>'focus()',
            'scrollIntoViewIfNeeded'=>'scroll_into_view_if_needed()',
            'attach','setInputFiles'=>'set_input_files(&std::path::PathBuf::from(browser_input), None)',
            default=>throw new DomainException("unsupported locator action $method"),
        };
        return $prefix.$this->driver("$handle.$action.await").';';
    }
}
