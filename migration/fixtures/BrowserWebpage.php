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
