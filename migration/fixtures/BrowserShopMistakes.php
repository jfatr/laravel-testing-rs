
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
