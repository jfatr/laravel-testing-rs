<?php

it('reads fields and checks attributes and markup', function () {
    $screen = visit($this->base.'/');
    $screen->script(<<<'JS'
        (() => {
            document.title = "Orders – draft";
            document.body.innerHTML = '<form id="orderForm"><input id="memo" value="ready" class="active field" aria-label="Note" data-order="12"><input type="checkbox" id="partial"><input type="radio" name="side" value="R"><input type="radio" name="side" value="L"><button id="save" type="submit">Save</button><button id="later" disabled>Later</button></form><section id="empty"></section><a href="/about">More info</a>';
            document.querySelector('#partial').indeterminate = true;
            document.querySelector('form').onsubmit = event => {
                event.preventDefault();
                document.querySelector('#empty').textContent = 'Submitted';
            };
            return true;
        })()
        JS);
    $screen->assertTitle('Orders – draft')->assertTitleContains('Orders')->assertSourceMissing('archived')
        ->assertSourceInMissing('#orderForm','archived')->assertSeeNothingIn('#empty')
        ->assertDontSeeIn('#orderForm','Archived')->assertNoMissingImages()
        ->assertSeeLink('More info')->assertDontSeeLink('Missing link')
        ->assertButtonEnabled('#save')->assertButtonDisabled('#later')->assertDisabled('#later')
        ->assertAriaAttribute('#memo','label','Note')->assertDataAttribute('#memo','order','12')
        ->assertAttributeContains('#memo','class','field')->assertAttributeDoesntContain('#memo','class','old')
        ->assertAttributeDoesntContain('#memo','missing','anything')
        ->assertIndeterminate('#partial')->assertRadioNotSelected('side','R')
        ->assertRadioNotSelected('side')->assertRadioNotSelected('[name=side]',null);
    expect($screen->attribute('#memo','data-order'))->toBe('12');
    expect($screen->content())->toContain('More info');
    expect($screen->value('#memo'))->toBe('ready');
    $screen->clear('#memo')->assertValue('#memo','')->submit()->assertSeeIn('#empty','Submitted');
});

it('navigates through browser history and fragments', function () {
    $screen = visit($this->base.'/');
    $screen->assertHostIs('127.0.0.1')->assertSchemeIsNot('https')->assertPortIs('*')->assertPortIsNot('0');
    $screen->script('history.pushState(null, "", "/orders?tab=one&tab=two&filter%5B%5D=active&view.mode=list&category+key=all#current-row"); true');
    $screen->assertUrlIs($this->base.'/orders')->assertUrlIs($this->base.'/ord*');
    expect($screen->url())->toContain('#current-row');
    $screen->assertQueryStringHas('tab')->assertQueryStringHas('tab','two')->assertQueryStringHas('tab',null);
    $screen->assertQueryStringHas('filter')->assertQueryStringMissing('filter[]')
        ->assertQueryStringHas('view_mode','list')->assertQueryStringHas('category_key','all');
    $screen->assertFragmentIs('current-row')->assertFragmentBeginsWith('current')->assertFragmentIsNot('old');
    $screen->back()->assertPathIs('/')->forward()->assertPathIs('/orders')->assertFragmentIs('current-row');
});

it('delivers pointer events to the intended targets', function () {
    $screen = visit($this->base.'/');
    $screen->script(<<<'JS'
        (() => {
            document.body.innerHTML = '<button id="source" draggable="true">Move</button><div id="target" style="width:160px;height:80px">Drop</div>';
            const source = document.querySelector('#source');
            const target = document.querySelector('#target');
            source.onmouseenter = () => window.entered = true;
            source.oncontextmenu = event => { event.preventDefault(); window.menuOpened = true; };
            source.ondragstart = event => event.dataTransfer.setData('text/plain', 'moved');
            target.ondragover = event => event.preventDefault();
            target.ondrop = event => { event.preventDefault(); target.textContent = event.dataTransfer.getData('text/plain'); };
            return true;
        })()
        JS);
    $screen->hover('#source')->assertScript('window.entered',true);
    $screen->rightClick('#source')->assertScript('window.menuOpened',true);
    $screen->drag('#source','#target')->assertSeeIn('#target','moved');
});

it('focuses fields, clicks with options and toggles the network', function () {
    $screen = visit($this->base.'/');
    $screen->script(<<<'JS'
        (() => {
            document.body.innerHTML = '<input id="first"><input id="second"><button id="save">Save</button>';
            document.querySelector('#save').onclick = event => {
                window.clicks = (window.clicks || 0) + 1;
                window.shifted = event.shiftKey;
            };
            return true;
        })()
        JS);
    $screen->click('#first')->assertFocused('#first')->assertNotFocused('#second');
    $screen->click('#save', ['modifiers' => ['Shift']])->assertScript('window.shifted', true);
    $screen->press('Save', null)->assertScript('window.shifted', false);
    $screen->click('Save', [])->press('Save', ['force' => true])->assertScript('window.clicks', 4);
    $screen->offline()->assertScript('navigator.onLine', false)->online()->assertScript('navigator.onLine', true);
});
it('reads positive matches during slow loading', function () {
    $screen = visit($this->base.'/');
    $screen->script(<<<'JS'
        (() => {
            document.open();
            document.write('<p id="done">Done</p><input name="memo"><button name="save" onclick="this.textContent=document.querySelector(\'input\').value">Save</button><ul><li>A</li></ul>');
            setTimeout(() => document.querySelector("ul").insertAdjacentHTML("beforeend","<li>B</li>"),150);
            setTimeout(() => document.close(),12000);
            return true;
        })()
        JS);
    $screen->assertPresent('#done')->type('memo','Saved')->click('save')->assertSee('Saved')->assertCount('ul > li',2);
    expect($screen->script('document.readyState'))->toBe('loading');
});
it('reads the enclosing frame visibility', function () {
    $screen = visit($this->base.'/');
    $screen->script('document.body.innerHTML=\'<iframe id="f" style="visibility:hidden" srcdoc="<p>X</p>"></iframe>\'; true');
    $page = $screen->page();
    $item = $page->locator('#f >> internal:control=enter-frame >> p');
    expect($item->innerText())->toBe('X');
    expect($item->isVisible())->toBeFalse();
    $screen->script('document.querySelector("#f").style.visibility="visible"; true');
    expect($item->isVisible())->toBeTrue();
});
it('limits locator counts', function () {
    $screen = visit($this->base.'/');
    $screen->script('document.body.innerHTML = "<ul>" + "<li>A</li>".repeat(150) + "</ul>"; true');
    $screen->assertCount('ul > li',100);
    expect($screen->page()->locator('li')->count())->toBe(100);
});
it('reads fast matches', function () {
    $screen = visit($this->base.'/');
    $screen->script('document.body.innerHTML = "<p id=done>Done</p><p hidden>Hidden</p>"; true');
    $screen->assertPresent('#done')->assertCount('#done',1)->assertDontSee('Hidden');
    expect($screen->page()->locator('p')->first()->isVisible())->toBeTrue();
});

it('polls optional and alternative labels while an image loads', function () {
    $screen = visit($this->base.'/');
    $panel = new \Tests\Pages\BrowserPanel($screen);
    $screen->script(<<<'JS'
        (() => {
            document.open();
            document.write('<img src="IMAGE_SERVER/12"><p id="group">Group</p><p id="name">Name</p><p id="reject">Reject</p>');

            return true;
        })()
        JS);
    expect($panel->maybeVisible('#toast', 2.0))->toBeFalse();
    $panel->awaitAnyGroup()->waitForEither();
    expect($panel->hasAction())->toBeTrue();
    $screen->script('setTimeout(()=>document.body.insertAdjacentHTML("beforeend","<b id=description>Arrived</b>"),150); true');
    expect($panel->descriptionNaming('Arrived'))->toBe('Arrived');
    expect($screen->script('document.readyState === "loading"'))->toBeTrue();
    $screen->script('document.close(); true');
});

it('keeps waiting for a count past five seconds', function () {
    $screen = visit($this->base.'/');
    $panel = new \Tests\Pages\BrowserPanel($screen);
    $screen->script(<<<'JS'
        (() => {
            document.open();
            document.write('<p>Waiting</p>');
            setTimeout(() => document.body.insertAdjacentHTML("beforeend","<b class=label>Late</b>"), 5500);
            setTimeout(() => document.close(), 12000);
            return true;
        })()
        JS);
    $panel->waitForLines(1,10.0);
    $screen->assertSee('Late');
});

it('finds a frame target that appears during loading', function () {
    $screen = visit($this->base.'/');
    $panel = new \Tests\Pages\BrowserPanel($screen);
    $screen->script(<<<'JS'
        (() => {
            const frame = document.createElement('iframe');
            frame.id = 'f';
            frame.srcdoc = '<img src="IMAGE_SERVER/3"><p>Start</p><script>setTimeout(()=>document.body.insertAdjacentHTML("beforeend","<p id=done>Done</p>"),1000)</script>';
            document.body.append(frame);
            return true;
        })()
        JS);
    expect($screen->page()->locator('#f >> internal:control=enter-frame >> p')->first()->innerText())->toBe('Start');
    expect($panel->maybeVisible('#f >> internal:control=enter-frame >> #done', 4.0))->toBeTrue();
});

it('retries a negated condition until the popup goes away', function () {
    $screen = visit($this->base.'/');
    $panel = new \Tests\Pages\BrowserPanel($screen);
    $screen->script(<<<'JS'
        (() => {
            document.open();
            document.write('<p id="popup">Working</p>');
            setTimeout(() => {
                document.close();
                document.querySelector('#popup').remove();
                window.finished = true;
            }, 500);
            return true;
        })()
        JS);
    $panel->awaitClosed(2.0);
    expect($screen->script('window.finished === true'))->toBeTrue();
});

it('fills only the first hundred fields', function () {
    $screen = visit($this->base.'/');
    $panel = new \Tests\Pages\BrowserPanel($screen);
    $screen->script('document.body.innerHTML = "<input class=code>".repeat(101); true');
    $panel->fillCodes('x');
    expect($screen->script('Array.from(document.querySelectorAll(".code")).filter(el => el.value === "x").length'))->toBe(100);
});

it('finishes a short probe for a visible toast', function () {
    $screen = visit($this->base.'/');
    $panel = new \Tests\Pages\BrowserPanel($screen);
    $screen->script(<<<'JS'
        (() => {
            document.body.innerHTML = '<p id="toast">Saved</p>';
            // Occupy the next browser task while the locator request arrives.
            setTimeout(() => {
                const end = performance.now() + 150;
                while (performance.now() < end) {}
            }, 0);
            return true;
        })()
        JS);
    expect($panel->maybeVisible('#toast', 0.1))->toBeTrue();
});

it('checks a value on the final assertion attempt', function () {
    $screen = visit($this->base.'/');
    $screen->script('setTimeout(() => document.body.insertAdjacentHTML("beforeend", "<input id=late value=x>"), 7000); true');
    $screen->assertValue('#late', 'x');
});

it('accepts completed negative reads while an image is loading', function () {
    $screen = visit($this->base.'/');
    $panel = new \Tests\Pages\BrowserPanel($screen);
    $screen->script(<<<'JS'
        (() => {
            document.open();
            document.write('<button id="toggle">Toggle</button><img src="IMAGE_SERVER/12">');
            return true;
        })()
        JS);
    expect($panel->hidesExpected(0.1))->toBeTrue();
    $panel->gone('#absent', 0.1);
    $screen->assertDontSee('Missing toast')->assertMissing('#absent')->assertCount('.absent',0);
    expect($screen->script('document.readyState'))->toBe('loading');
    $screen->script('document.close(); true');
});

it('retries a read interrupted by a redirect', function () {
    $screen = visit($this->base.'/');
    $screen->script(<<<'JS'
        (() => {
            document.body.innerHTML = '<p>Payment failed</p>';
            if (location.search === '?after=1') return true;
            location.replace('?after=1');
            return new Promise(() => {});
        })()
        JS);
    $screen->assertSee('Payment failed');
    expect($screen->script('location.search'))->toBe('?after=1');
});

it('gives enabled and disabled assertions their last attempt', function () {
    $screen = visit($this->base.'/');
    $screen->script('setTimeout(() => document.body.insertAdjacentHTML("beforeend", "<button id=enable>Ready</button>"), 7000); true');
    $screen->assertEnabled('#enable');
    $screen->script('setTimeout(() => document.body.insertAdjacentHTML("beforeend", "<button id=disable disabled>Done</button>"), 7000); true');
    $screen->assertDisabled('#disable');
});

it('accepts absence before a toast appears during loading', function () {
    $screen = visit($this->base.'/');
    $screen->script(<<<'JS'
        (() => {
            document.open();
            document.write('<img src="IMAGE_SERVER/12"><p>Waiting</p>');
            setTimeout(() => document.close(), 12000);
            setTimeout(() => document.body.insertAdjacentHTML("beforeend", "<p id=toast>Done</p>"), 1000);
            return true;
        })()
        JS);
    $screen->assertDontSee('Done')->assertNotPresent('#toast')->assertCount('#toast', 0)->assertSee('Done');
    expect($screen->script('document.readyState !== "complete"'))->toBeTrue();
});
