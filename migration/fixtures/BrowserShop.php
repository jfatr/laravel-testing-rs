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

it('takes selectors from lists, keys and formats', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    foreach (['#save', 'li:has(b:text-is("Apple")) button', 'text=Offer'] as $selector) {
        $page->assertVisible($selector);
    }
    $fields = ['title' => '#title', 'price' => 'internal:label="price"i'];
    foreach (['title', 'price'] as $field) {
        $page->assertVisible($fields[$field]);
    }
    $page->fill('#title', 'Lamp')->fill('#price', '12');
    $none = null;
    $page->assertVisible(sprintf('button:text-is("%s")', $page->script('"Save product"')))->click($none ?? '#save');
    $page->assertSeeIn('#done', 'Lamp 12');
    $page->assertVisible(implode(' ', ['form', '#title']));
});

it('takes whole selectors that only the page knows', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $row = $page->script('"li:has(b:text-is(\\"Apple pie\\"))"');
    $name = $page->text('li:first-child b');
    $page->assertVisible($row)->click($row.' >> internal:role=button[name="Remove"i]');
    $page->assertMissing($row)->assertVisible('ul '.$page->script('"li"').':has-text("'.$name.'")');
    $page->fill('title', 'Lamp')->assertVisible($page->script('"form:has(#title)"'));
    $page->click('text='.$page->script('"Offer"'));
    $page->assertSeeIn('#done', 'offer');
});

it('counts among the elements of a list', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->assertVisible('li:nth-child(1 of :has(b), .none):has-text("Apple")')
        ->assertVisible('li:nth-last-child(1 of li:has(button)):has-text("Apple pie")')
        ->assertMissing('li:nth-child(9 of :has(b), :has(button))')
        ->assertCount('form > :nth-child(n of input, label > input, button)', 7);
});

it('has a window as large as its page', function () {
    $page = visit($this->base.'/');
    $page->script('window.size = () => [innerWidth, innerHeight, outerWidth, outerHeight, screen.width, screen.availHeight, devicePixelRatio, screen.orientation.type].join()');
    expect($page->script('size()'))->toBe('1728,1117,1728,1117,1728,1117,2,landscape-primary');
    $page->resize(500, 900);
    expect($page->script('size()'))->toBe('500,900,500,900,500,900,2,landscape-primary');
});
