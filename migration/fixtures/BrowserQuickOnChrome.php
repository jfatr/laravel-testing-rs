<?php
// These pass on Chrome. On Blood Browser the engine can't tell, and says to run them on Chrome.
it('clicks through a shape that only Chrome reads', function () {
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML = "<button id=a style=\"clip-path: path(\'M0 0H500V500H0Z\')\" onclick=\"this.textContent = 7\">A</button>"');
    $page->click('#a')->assertSeeIn('#a', '7');
});

it('types a price into a number field', function () {
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML = "<input id=a type=number step=any>"');
    $page->typeSlowly('#a', '1.5')->assertValue('#a', '1.5');
});
