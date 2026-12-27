<?php
// Pest Browser and unit/page.cjs run this file against the same server, and each case has to end in the
// same way in both. The cases of 'rejects' fail in Pest. BASE is the origin of the server.
use Pest\Browser\Api\AwaitableWebpage;
use Pest\Browser\Api\PendingAwaitablePage;

function named(AwaitableWebpage|PendingAwaitablePage $page, string $name): AwaitableWebpage { return $page->fill('full_name',$name); }

describe('accepts', function () {
    test('presence by id name or exact text', fn () => visit(BASE.'/form')->assertPresent('hidden')->assertPresent('full_name')->assertPresent('Repeated')->assertNotPresent('Repea'));
    test('a visible copy beyond the limit is ignored', fn () => visit(BASE.'/many')->assertDontSee('Beyond'));
    test('a later visible copy', fn () => visit(BASE.'/form')->assertSee('Multiple')->assertSeeIn('#copies','Multiple'));
    test('fields by id, name, test id and selector', function () {
        $page = visit(BASE.'/form');
        named($page,'Ana')->assertValue('full_name','Ana')->assertValue('#name','Ana')->append('name',' B')->assertValue('@name-box','Ana B');
        $page->type('@name-box','Luis')->assertValueIsNot('full_name','Ana B')->typeSlowly('notes','abc',1)->assertValue('notes','abc')->clear('notes')->assertValue('notes','');
        expect($page->value('full_name'))->toBe('Luis');
        expect($page->text('#heading'))->toBe('Heading');
        expect($page->attribute('#name','data-kind'))->toBe('person');
    });
    test('clicks by text, name and selector', function () {
        visit(BASE.'/form')->click('Save')->assertSeeIn('#out','saved')->press('named-button')->assertSeeIn('#out','named')->click('#other')->assertSeeIn('#out','other');
    });
    test('the first of several by text', fn () => visit(BASE.'/form')->assertSee('Repeated')->assertVisible('Repeated')->click('Repeated')->assertSeeIn('#out','first'));
    test('choices', function () {
        visit(BASE.'/form')->select('color','Green')->assertSelected('color','g')->select('color','b')->assertNotSelected('color','g')
            ->check('terms')->assertChecked('terms')->uncheck('terms')->assertNotChecked('terms')
            ->radio('size','L')->assertRadioSelected('size','L')->assertRadioNotSelected('size','S')->assertIndeterminate('#partial');
    });
    test('what the page shows', function () {
        visit(BASE.'/form')->assertSee('heading')->assertDontSee('Hidden text')->assertPresent('#hidden')->assertMissing('#hidden')->assertMissing('#absent')->assertNotPresent('#absent')
            ->assertCount('#list > li',3)->assertSeeAnythingIn('#list')->assertSeeNothingIn('#out')->assertDontSeeIn('#list','Heading')->assertSeeLink('Next page')->assertDontSeeLink('Nowhere')
            ->assertTitle('Form')->assertTitleContains('or')->assertSourceHas('<ul id="list">')->assertSourceMissing('<table')->assertSourceInHas('#list','<li>')->assertSourceInMissing('#list','<b>');
    });
    test('attributes and states', function () {
        visit(BASE.'/form')->assertAttribute('#name','data-kind','person')->assertDataAttribute('#name','kind','person')->assertAriaAttribute('#other','label','Another')
            ->assertAttributeMissing('#name','title')->assertAttributeContains('#name','data-kind','ers')->assertAttributeDoesntContain('#name','data-kind','zz')->assertAttributeDoesntContain('#name','title','zz')
            ->assertEnabled('full_name')->assertDisabled('locked')->assertButtonEnabled('Save')->assertButtonDisabled('Closed')->click('#name')->assertFocused('#name')->assertNotFocused('#notes');
    });
    test('the address', function () {
        visit(BASE.'/form?tag=a&list[]=1&list[]=2&empty=#part')->assertPathIs('/form')->assertPathIs('/f*m')->assertPathIsNot('/other')->assertPathBeginsWith('/fo')->assertPathEndsWith('rm')->assertPathContains('or')
            ->assertQueryStringHas('tag')->assertQueryStringHas('tag','a')->assertQueryStringHas('list')->assertQueryStringHas('empty','')->assertQueryStringMissing('other')
            ->assertFragmentIs('part')->assertFragmentIsNot('other')->assertFragmentBeginsWith('pa')->assertSchemeIs('http')->assertHostIs('127.0.0.1')->assertHostIsNot('localhost')->assertUrlIs(BASE.'/form')->assertUrlIs('/form');
    });
    test('scripts', function () {
        $page = visit(BASE.'/form');
        $page->assertScript('document.title','Form')->assertScript('() => document.title','Form')->assertScript('document.title === "Form"')->assertScript('1 + 1',2)
            ->assertScript('[1, 2].map(n => n * 2)',[2,4])->assertScript('async () => { await new Promise(done => setTimeout(done, 20)); return "late" }','late');
        expect($page->script('() => ({ a: [1, null], b: "x" })'))->toBe(['a'=>[1,null],'b'=>'x']);
        expect($page->script('document.querySelectorAll("li").length'))->toBe(3);
        expect($page->script('window.unknown'))->toBeNull();
    });
    test('waits for what comes later', fn () => visit(BASE.'/late')->assertSee('Arrived')->assertVisible('#late')->assertMissing('#early')->assertScript('window.ready',true));
    test('keys and pointer', function () {
        $page = visit(BASE.'/form')->click('#name')->keys('#name',['A','b','Tab'])->assertValue('#name','Ab')->assertFocused('#notes')->hover('#other')->assertSeeIn('#out','over');
        $page->rightClick('#other')->assertSeeIn('#out','menu')->withKeyDown('Shift',fn ($held) => $held->click('#other'))->assertSeeIn('#out','shift');
    });
    test('navigation and size', function () {
        visit(BASE.'/form')->click('Next page')->assertPathIs('/late')->back()->assertPathIs('/form')->forward()->assertPathIs('/late')->navigate(BASE.'/form')->assertPathIs('/form')
            ->fill('#name','x')->refresh()->assertValue('#name','')->resize(400,500)->assertScript('window.innerWidth',400);
    });
    test('a phone in dark mode', fn () => visit(BASE.'/form')->on()->mobile()->inDarkMode()->assertScript('screen.width',375)->assertScript('matchMedia("(prefers-color-scheme: dark)").matches'));
    test('a desktop', fn () => visit(BASE.'/form')->assertScript('[innerWidth, innerHeight, devicePixelRatio]',[1728,1117,2])->assertScript('navigator.language','en-US')->assertScript('Intl.DateTimeFormat().resolvedOptions().timeZone','UTC'));
    test('a selector entering a visible frame', fn () => visit(BASE.'/frames')->assertSeeIn('#shown >> internal:control=enter-frame >> body','X'));
    test('inside a frame', fn () => visit(BASE.'/framed')->withinFrame('#inner',function ($frame): void { $frame->fill('full_name','In')->assertValue('full_name','In')->assertSee('Heading'); })->assertDontSee('Heading'));
    test('no errors', fn () => visit(BASE.'/form')->assertNoJavaScriptErrors()->assertNoConsoleLogs()->assertNoSmoke());
    test('locators of the page', function () {
        $page = visit(BASE.'/form');
        $page->page()->locator('#list > li')->first()->click();
        $page->page()->locator('#name')->fill('Loc');
        $page->assertValue('#name','Loc');
    });
});

describe('rejects', function () {
    test('a selector entering a hidden frame', fn () => visit(BASE.'/frames')->assertSeeIn('#f >> internal:control=enter-frame >> body','X'));
    test('a name is present', fn () => visit(BASE.'/form')->assertNotPresent('full_name'));
    test('a link by exact text', fn () => visit(BASE.'/form')->assertDontSeeLink('Next page'));
    test('a visible copy after a hidden one', fn () => visit(BASE.'/form')->assertDontSee('Multiple'));
    test('only visible beyond the limit', fn () => visit(BASE.'/many')->assertSee('Beyond'));
    test('only a hidden copy', fn () => visit(BASE.'/form')->assertSee('Hidden text'));
    test('two matches of a selector', fn () => visit(BASE.'/form')->click('#list > li')->assertSee('Heading'));
    test('a text with another case', fn () => visit(BASE.'/form')->click('save')->assertSee('Heading'));
    test('a value', fn () => visit(BASE.'/form')->assertValue('full_name','Ana'));
    test('text not there', fn () => visit(BASE.'/form')->assertSee('Absent'));
    test('text there', fn () => visit(BASE.'/form')->assertDontSee('Heading'));
    test('text in another element', fn () => visit(BASE.'/form')->assertSeeIn('#list','Heading'));
    test('hidden element', fn () => visit(BASE.'/form')->assertVisible('#hidden'));
    test('shown element', fn () => visit(BASE.'/form')->assertMissing('#heading'));
    test('element there', fn () => visit(BASE.'/form')->assertNotPresent('#hidden'));
    test('element not there', fn () => visit(BASE.'/form')->assertPresent('#absent'));
    test('number of elements', fn () => visit(BASE.'/form')->assertCount('#list > li',2));
    test('path', fn () => visit(BASE.'/form')->assertPathIs('/other'));
    test('the same path', fn () => visit(BASE.'/form')->assertPathIsNot('/form'));
    test('query', fn () => visit(BASE.'/form?tag=a')->assertQueryStringHas('tag','b'));
    test('query there', fn () => visit(BASE.'/form?tag=a')->assertQueryStringMissing('tag'));
    test('script', fn () => visit(BASE.'/form')->assertScript('document.title','Other'));
    test('script of another type', fn () => visit(BASE.'/form')->assertScript('1 + 1','2'));
    test('script that is true enough', fn () => visit(BASE.'/form')->assertScript('1'));
    test('script that throws', fn () => expect(visit(BASE.'/form')->script('() => missing.name'))->toBeNull());
    test('source', fn () => visit(BASE.'/form')->assertSourceHas('<table'));
    test('attribute', fn () => visit(BASE.'/form')->assertAttribute('#name','data-kind','pet'));
    test('state', fn () => visit(BASE.'/form')->assertEnabled('locked'));
    test('checked', fn () => visit(BASE.'/form')->assertChecked('terms'));
    test('focus', fn () => visit(BASE.'/form')->assertFocused('#name'));
    test('title', fn () => visit(BASE.'/form')->assertTitle('for'));
    test('errors of a script', fn () => visit(BASE.'/broken')->assertNoJavaScriptErrors());
    test('errors of an earlier page', fn () => visit(BASE.'/broken')->navigate(BASE.'/form')->assertNoJavaScriptErrors());
    test('console', fn () => visit(BASE.'/broken')->assertNoConsoleLogs());
    test('option', fn () => visit(BASE.'/form')->select('color','Black')->assertSee('Heading'));
    test('radio of the group', fn () => visit(BASE.'/form')->radio('size','L')->assertRadioNotSelected('size'));
});
