
// Each of these has to fail, on every engine.
it('rejects a similar name', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->offers('Saved product');
});

it('rejects another case of a whole name', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->offersExactly('save product');
});

it('rejects a part as a whole name', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->offersExactly('Save');
});

it('rejects a hidden button', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->offers('Archive');
});

it('rejects an absence that is not', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->lacks('Offer');
});

it('rejects two buttons for one name', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->press('Save');
    $page->assertVisible('#save');
});

it('rejects a row that holds something else', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->lists('Appl');
});

it('rejects a name with a quote that its helper leaves as it is', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $name = $page->script('"Close \"shop\""');
    (new ShopPage($page))->lacks($name);
});

it('rejects several matches of a missing row', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->assertMissing('li:has(button)');
});

it('rejects a missing file', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    (new ShopPage($page))->upload('SAMPLE_FILE.absent');
    $page->assertVisible('#save');
});

it('rejects a file for a button', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->attach('internal:role=button[name="Save product"s]', 'SAMPLE_FILE');
    $page->assertVisible('#save');
});

it('rejects a list whose last selector is not there', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    foreach (['#save', '#title', '#absent'] as $selector) {
        $page->assertVisible($selector);
    }
});

it('rejects a selector of the page that matches nothing', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->assertVisible($page->script('"li:has(b:text-is(\\"Pear\\"))"'));
});

it('rejects the absence of what a selector of the page matches', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->assertMissing($page->script('"#save"'));
});

it('rejects a selector of the page that nobody reads', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->assertMissing($page->script('"shop=save"'));
});

it('rejects a text of the page that ends a selector too soon', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->assertVisible('ul >> text='.$page->script('"Apple >> #save"'));
});

it('rejects another place among the elements of a list', function () {
    $page = visit($this->base.'/');
    $page->script('SHOP_PAGE');
    $page->assertVisible('li:nth-child(1 of :has(b), .none):has-text("pie")');
});
