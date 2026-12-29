<?php
use Tests\Pages\ShopPage;

it('presses buttons by a part of their name', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $shop = new ShopPage($page);
    $shop->write('Title', 'Lamp')->write('Price', '12')->press('SAVE PRODUCT');
    $page->assertSeeIn('#done', 'Lamp 12')->assertValue('#other', '');
});

it('presses buttons by their whole name', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->offersExactly('Save product')->pressExactly('New: Offer')->lacks('Archive')->lacks('Remove product');
    $page->assertSeeIn('#done', 'offer');
});

it('finds rows by what they hold', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->lists('Apple')->lists('Apple pie')->number(1)->drops('Apple')->lists('Apple pie')->drops('Apple pie');
    $page->assertCount('ul > li', 1);
});

it('takes names that only the page knows', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $name = $page->text('li:first-child b');
    $label = $page->script('"Title"');
    (new ShopPage($page))->lists($name)->drops($name)->write($label, 'Lamp');
    $page->assertValue('#title', 'Lamp');
});

it('presses the button of each row', function (string $name) {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->click('li:has(b:text-is("'.$name.'")) >> internal:role=button[name="remove"i]');
    $page->assertMissing('li:has(b:text-is("'.$name.'"))');
})->with(['Apple', 'Apple pie']);

it('finds elements with the selectors of Playwright', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->assertVisible('form:has(> button:text-is("Offer")) label:has-text("photo")')
        ->assertMissing('form:has(li)')
        ->assertCount('li:not(:visible)', 1)
        ->assertCount('li:has(button) b', 3)
        ->assertDisabled('internal:role=button[name="Save all"s]')
        ->assertVisible('internal:text="apple pie"i')
        ->assertCount('internal:label="title"i', 2)
        ->click('internal:role=button[name="close \"shop\""i]')
        ->assertSeeIn('#done', 'closed');
});

it('uploads a file to a hidden field', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->upload('SAMPLE_FILE');
    expect($page->text('#names'))->toBe('sample.csv 9');
    $page->attach('internal:label="Photo"s', 'SAMPLE_FILE');
    expect($page->script('document.querySelector("#photo").files[0].text()'))->toBe("name\nLamp");
});
