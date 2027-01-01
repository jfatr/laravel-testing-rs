<?php

test('browser operations', function () {
    $page = visit('/');
    $page->script('setTimeout(() => history.replaceState(null, "", "/delay/123?ok=yes"), 160)');
    $page->assertPathIsNot('/')->assertPathIs('/delay/*')->assertQueryStringHas('ok','yes');
    expect($page->script('[innerWidth,innerHeight,devicePixelRatio]'))->toBe([1728,1117,2]);
    $page->assertScript('Intl.DateTimeFormat().resolvedOptions().timeZone','UTC');
    $page->withTimezone('Europe/Madrid')->waitForEvent('load');
    $page->assertScript('Intl.DateTimeFormat().resolvedOptions().timeZone','Europe/Madrid');
    $page->resize(860, 580);
    $page->assertScript('Intl.DateTimeFormat().resolvedOptions().timeZone','Europe/Madrid');
    expect($page->script('fetch("/").then(response => response.status)'))->toBe(200);
    $page->script(<<<'JS'
        (() => {
            history.replaceState(null, '', '/panel?tab=a%20b');
            document.body.innerHTML = '<input id="name"><select id="lang"><option>es</option><option>en</option></select><input id="check" type="checkbox"><input id="file" type="file"><input type="radio" name="side" value="L"><div id="box"><b class="label">A</b><b class="label">B</b></div>';
        })()
        JS);
    $page->assertPathContains('ane')->assertPathBeginsWith('/pa')->assertPathEndsWith('nel');
    $page->assertSchemeIs('http')->assertHostIsNot('example.org')->assertSourceHas('id="lang"');
    $page->assertNoBrokenImages();
    $page->assertPathIsNot('/')->assertQueryStringHas('tab', 'a b')->assertQueryStringMissing('absent');
    $nothing = $page->script('() => null');
    $tab = $page->script('() => "a b"');
    $page->assertQueryStringHas('tab', $nothing)->assertQueryStringHas('tab', $tab);
    expect($page->script('window.innerWidth'))->toBe(860);
    expect($page->script('[innerHeight,devicePixelRatio]'))->toBe([580,2]);
    $data = $page->script('({flag: true, rows: [1, null, "two"]})');
    expect($data['flag'])->toBeTrue();
    expect($data['rows'][2])->toBe('two');
    $page->press('#name','Tab');
    $page->assertScript('document.activeElement.id','name');
    $page->type('name','ab')->append('#name','c')->keys('#name', ['End','Backspace'])->typeSlowly('#name','é',5);
    $page->assertValue('#name','abé')->assertAttribute('#name','id','name')->assertAttributeMissing('#name','class');
    $page->select('#lang','en')->assertValue('#lang','en');
    $page->check('#check')->assertChecked('#check')->uncheck('#check')->assertNotChecked('#check');
    $page->attach('#file','Cargo.toml');
    expect($page->script('document.querySelector("#file").files[0].name'))->toBe('Cargo.toml');
    $driver = $page->page();
    $labels = $driver->locator('div')->locator('b');
    expect($labels->allInnerTexts())->toBe(['A','B']);
    expect($driver->evaluate('({ids}) => Array.isArray(ids)',['ids'=>[]]))->toBeFalse();
    expect($driver->evaluate('({ids}) => Array.isArray(ids)',['ids'=>[1]]))->toBeTrue();
    expect($labels->count())->toBe(2);
    expect($labels->nth(1)->innerText())->toBe('B');
    expect($labels->last()->textContent())->toBe('B');
    expect($labels->first()->isVisible())->toBeTrue();
    $driver->locator('#check')->click(['force'=>true]);
    expect($driver->locator('#check')->isChecked())->toBeTrue();
    expect($driver->locator('#name')->inputValue())->toBe('abé');
    expect($driver->locator('#name')->getAttribute('absent'))->toBeNull();
    $page->assertCount('.label',2)->assertSeeIn('#box','A')->assertNoJavaScriptErrors();
    $panel = new \Tests\Pages\BrowserPanel($page);
    $page->script('document.querySelector("#check").addEventListener("click", () => document.querySelector("#name").classList.add("shown"), {once:true})');
    $panel->openOption('#check',null)->openOption('#check','.shown');
    expect($driver->locator('#check')->isChecked())->toBeFalse();
    $panel->clickControl();
    $panel->chooseVisible('#name','#absent')->chooseVisible('#absent','#box');
    $label = $panel->titleOf(selector: 'b');
    expect($label)->toBe('A');
    expect($panel->occurrences('b'))->toBe(2);
    expect($panel->readField('#name'))->toBe('abé');
    $panel->fillNumber(0);
    $page->assertValue('#name','0');
    $suffix=$page->script('"first"');
    $panel->enterName($suffix)->enterName($suffix.'-second');
    $page->assertValue('#name','user-first-second');
    $panel->clickControl();
    expect($driver->unstrict(fn () => $driver->locator('#check')->isChecked()))->toBeFalse();
    $page->script('setTimeout(() => {document.querySelector("b").innerText = "Ready"; window.done = 0}, 120)');
    $zero = $panel->enterName('probe')->waitForBackend(fn () => $page->script('window.done ?? null'), 'ready');
    expect($zero)->toBe(0);
    $page->assertValue('#name','user-probe');
    $this->waitForBrowserText($page,'Ready',2.0);
    $panel->waitForTextIn('b','Ready')->waitForPath('/panel');
    $page->script('(() => {window.closes=0; document.body.insertAdjacentHTML("beforeend","<b id=menu>open</b>")})()');
    $page->script('(() => {window.dialogText=""; setTimeout(() => window.dialogText="Top dialog",100)})()');
    $dialog=$page->script('"dialog"');
    $panel->waitForEither()->waitForField('user-probe')->waitForDialog($dialog)->waitForTitle('Ready');
    $panel->whenReady()->closeIfOpen()->closeIfOpen();
    expect($page->script('window.closes'))->toBe(2);
    $id=$page->script('"check"');
    $panel->checkLabel()->activate($id);
    $page->assertChecked('#check');
    $field=$page->script('"#name"');
    $page->fill($field,'fresh')->assertValue('#name','fresh');
    $page->radio('side','L')->assertRadioSelected('side','L');
    $page->assertSelected('#lang','en')->assertNotSelected('#lang','es')->assertValueIsNot('#name','abc');
    $page->script('document.querySelector("#lang").innerHTML="<option value=first>Language</option><option value=Language>Second</option>";true');
    $page->select('#lang','Language')->assertValue('#lang','first');
    $page->script('document.body.insertAdjacentHTML("beforeend","<select multiple id=multi><option value=1>A</option></select>");setTimeout(()=>document.querySelector("#multi").add(new Option("Second item","2")),100);true');
    $page->select('#multi',[1,'Second  item']);
    expect($page->script('Array.from(document.querySelector("#multi").selectedOptions, o=>o.value)'))->toBe(['1','2']);

    $page->assertPresent('#box')->assertNotPresent('#absent')->assertSeeAnythingIn('#box')->assertSourceInHas('#box','label');
    $panel->settled()->waitForLines(2)->addLine();
    expect($panel->lineCount())->toBe(3);
    expect($panel->maybeVisible('#box'))->toBeTrue();
    expect($panel->maybeVisible('#absent'))->toBeFalse();
    $page->script('document.querySelector("b").textContent="  Ready  "');
    expect($panel->title())->toBe('Ready');
    expect($panel->labels())->toBe(['Ready','B','Added']);
    $page->script('document.body.insertAdjacentHTML("beforeend", "<p hidden>Invisible content</p><p style=\"text-transform:uppercase\">Mixed Case</p>")');
    $page->assertSee('mixed case')->assertDontSee('Invisible content');
    $page->script('setTimeout(() => document.querySelector("b").textContent = "A\\"B", 80)');
    $choice=$page->script('"A\\"B"');
    $panel->choose($choice)->awaitChoice($choice);
    expect($page->script('window.picked'))->toBe('A"B');
    $page->script('(() => {window.closedMenus=0;window.opens=0;document.querySelector("#check").onclick=()=>{if(++window.opens===2) document.querySelector("b").textContent="Pick me"}})()');
    $name=$page->script('"Pick me"');
    $panel->pickLabel($name);
    expect($page->script('window.closedMenus'))->toBe(1);
    expect($page->script('window.picked'))->toBe('Pick me');
    $page->script('(() => {window.closedMenus=0;window.opens=0;document.querySelector("#check").onclick=()=>{if(++window.opens===2) document.querySelector("b").textContent="Pick"}})()');
    $panel->chooseInPortal('#check','Pick');
    expect($page->script('window.closedMenus'))->toBe(1);
    expect($page->script('window.opens'))->toBe(2);
    expect($page->script('window.picked'))->toBe('Pick');
    $page->script('window.chips=3');
    $panel->clearChips();
    expect($page->script('window.chips'))->toBe(0);
    $page->script('window.chips=3');
    $panel->clearChips(0.001);
    expect($page->script('window.chips'))->toBe(2);
    $page->screenshotElement('#box',filename: 'box');
    $page->script('document.body.style.cssText="margin:0;height:960px";document.body.replaceChildren();true');
    $page->screenshot(filename: 'browser-operations');
    $page->screenshot(fullPage:false,filename:'browser-viewport');
    $fresh=visit('/');
    expect($fresh->script('[innerWidth,innerHeight,devicePixelRatio]'))->toBe([1728,1117,2]);
    $fresh->assertScript('Intl.DateTimeFormat().resolvedOptions().timeZone','UTC');
});

test('inline navigation', function () {
    visit('/')->page()->goto('about:blank');
    $page=visit('/');
    $driver=$page->page();
    $page->script('console.warn("warning");console.info("info");true');
    $page->assertNoSmoke();
    $page->script('console.log("previous"); window.previousPage=true');
    $driver->goto('about:blank',['waitUntil'=>'load']);
    expect($driver->url())->toBe('about:blank');
    expect($page->script('typeof window.previousPage'))->toBe('undefined');
    $driver->goto('/',['waitUntil'=>'domcontentloaded','timeout'=>5000]);
    $page->assertPathIs('/')->assertNoConsoleLogs();
    $page->script('window.dispatchEvent(new ErrorEvent("error"));console.log("before reload");true');
    $page->reload()->assertNoSmoke();
    expect($page->script('[innerWidth,innerHeight,devicePixelRatio]'))->toBe([1728,1117,2]);
    $panel=new \Tests\Pages\BrowserPanel($page);
    $panel->openAbout();
    $page->assertPathIs('/about')->navigate('/',[])->assertPathIs('/');
    $page->navigate('/about',['waitUntil'=>'networkidle','timeout'=>5000])->assertPathIs('/about');
    $panel->clearDocument();
    expect($page->script('location.href'))->toBe('about:blank');
    $value = visit('/')->script('document.readyState');
    expect($value)->toBe('complete');
    expect(visit('/')->script('typeof document'))->toBe('object');
});

it('reuses live arguments during page polling', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<b id=answer>Waiting</b>"; setTimeout(()=>document.querySelector("b").innerText="Ready",150)');
    $panel=new \Tests\Pages\BrowserPanel($page);
    $id=$page->script('"answer"');
    $expected=$page->script('"Ready"');
    $path=$page->script('location.pathname');
    $panel->chooseVisible('#'.$id,'#absent')->waitForTextIn('#'.$id,$expected)->waitForPath($path);
    expect($panel->titleOf('b'))->toBe('Ready');
    $panel->refreshRows()->assertNoWarning();
    expect($panel->titleOf('b'))->toBe('Refreshed');
    $panel->keepRows();
    expect($panel->titleOf('b'))->toBe('Refreshed');
    $page->script('setTimeout(()=>document.querySelector("b").remove(),120)');
    $panel->waitUntilRemoved('#'.$id);
    expect($page->script('document.querySelector("b")===null'))->toBeTrue();
    $page->script('history.replaceState(null,"","/loading/1"); setTimeout(()=>history.replaceState(null,"","/start"),120); setTimeout(()=>history.replaceState(null,"","/done"),300)');
    $panel->awaitDestination();
    expect($page->script('window.location.pathname'))->toBe('/done');
    $page->script('document.body.innerHTML="<button id=close-warning>Close</button>"; window.presses=0; document.querySelector("button").addEventListener("click",function(){window.presses++; setTimeout(()=>this.remove(),150)})');
    $panel->dismissWarning();
    expect($page->script('window.presses'))->toBe(1);
    expect($page->script('document.querySelector("#close-warning")===null'))->toBeTrue();
    $page->script('document.body.innerHTML="<button role=tab>A/Bx 2</button><button role=tab>A/B. 2</button>"; document.body.addEventListener("click", e => window.tabLabel=e.target.textContent)');
    $panel->chooseTab('A/B.');
    expect($page->script('window.tabLabel'))->toBe('A/B. 2');
    $page->script('document.body.innerHTML="<b hidden id=late>early</b>"; setTimeout(()=>{ const b=document.querySelector("#late"); b.textContent="ready"; b.hidden=false },150)');
    expect($panel->visibleTitle('#late'))->toBe('ready');
    $page->script('document.body.innerHTML="<table><tr><th> </th><th> 0 </th><th></th><th>A</th></tr></table>"');
    expect($panel->headers())->toBe(['0','A']);
    $page->script('document.body.innerHTML="<button id=switch>On</button>"; window.reads=0; window.enabled=false; document.querySelector("button").addEventListener("click",()=>window.enabled=!window.enabled)');
    $panel->enableSwitch()->enableSwitch();
    expect($page->script('window.reads'))->toBe(2);
    expect($page->script('window.enabled'))->toBeTrue();
    $page->script('document.body.innerHTML="<button id=dialog>Show</button><b id=description></b>"; window.dialogs=0; document.querySelector("button").addEventListener("click",()=>document.querySelector("b").textContent="  Test "+(++window.dialogs)+"  ")');
    $first=$panel->readyDialog()->dialogDescription();
    $second=$panel->dialogDescription();
    expect($first)->toBe('Test 1');
    expect($second)->toBe('Test 2');
});

test('waits after pressing and observes the rendered label', function () {
    $screen=visit('/');
    $screen->script('document.body.innerHTML="<button id=pay>Pay</button>";document.querySelector("button").onclick=()=>setTimeout(()=>document.body.innerText="Paid 14.25",30);true');
    $screen->pressAndWaitFor('#pay',0.15);
    expect($screen->script('document.body.innerText'))->toBe('Paid 14.25');
    $screen->waitForText('Paid')->waitForText(14.25)->assertSee(14.25)->assertDontSee(-14.25);
});

test('holds modifiers only for the callback', function () {
    $screen=visit('/');
    $screen->script('window.events=[]; for (const type of ["keydown","keyup"]) addEventListener(type,e=>events.push(type+":"+e.key));true');
    $button='Submit';
    $screen->withKeyDown('Shift',function (\Pest\Browser\Api\Webpage $tab) use ($button): void {
        $tab->assertScript('events.join(",")','keydown:Shift');
        $tab->click($button)->assertSee('Button Pressed');
    })->assertScript('events.join(",")','keydown:Shift,keyup:Shift');
    $screen->withKeyDown('Alt',fn ($tab)=>$tab->assertScript('events.at(-1)','keydown:Alt'));
    $panel=new \Tests\Pages\BrowserPanel($screen);
    $screen->script('window.shiftClick=false; document.querySelector("button").onclick=e=>window.shiftClick=e.shiftKey;true');
    $panel->shiftClick($button);
    $screen->assertScript('window.shiftClick',true);
    $screen->page()->keyDown('Control');
    $screen->page()->keyUp('Control');
    $screen->assertScript('events.slice(-3).join(",")','keyup:Shift,keydown:Control,keyup:Control');
});

test('targets the frame and returns to the outer page', function () {
    $screen=visit('/');
    $screen->script(<<<'JS'
document.body.innerHTML='<input id=name value=outer><button id=save>Save</button><iframe id=details></iframe>';
document.querySelector('#details').srcdoc='<input id=name><button id=save onclick="this.textContent=&quot;Saved inside&quot;">Save</button>';
true
JS);
    $panel=new \Tests\Pages\BrowserPanel($screen);
    $name='inner';
    $panel->editInFrame($name);
    $screen->withinFrame('#details',fn ($child)=>$child->assertValue('#name','inner')->assertMissing('#other'))
        ->assertValue('#name','outer')->assertDontSee('Saved inside');
});

test('checks accessible content after a navigation', function () {
    $screen=visit('/');
    $screen->script('document.documentElement.lang="en";document.title="Example";document.body.innerHTML="<main><h1>Example</h1><h3>Details</h3></main>";true');
    $screen->assertNoAccessibilityIssues();
    $screen->refresh();
    $screen->script('document.documentElement.lang="en";document.title="Example";document.body.innerHTML="<main><h1>Example</h1><button>Save</button></main>";true');
    $screen->assertNoAccessibilityIssues(level: 3);
});

$readLabel = static function (\Pest\Browser\Api\PendingAwaitablePage|\Pest\Browser\Api\Webpage $tab, string $suffix, string $separator='-'): string {
    $label = $tab->script('document.querySelector("b").innerText');
    return $label.$separator.$suffix;
};
$labelFor = static fn ($page, string $value): string => $readLabel($page,$value);
$readLabel = static fn ($page, string $value): string => 'changed';

test('forwards a live tab through a captured arrow', function () use ($labelFor) {
    $screen=visit('/');
    $screen->script('document.body.innerHTML="<b>One</b>";true');
    expect($labelFor($screen,'first'))->toBe('One-first');
    $screen->script('document.querySelector("b").innerText="Two";true');
    expect($labelFor($screen,'next'))->toBe('Two-next');
});
