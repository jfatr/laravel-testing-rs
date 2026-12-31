<?php
// What Blood Browser gets wrong by itself: the direct engine makes these end there as they do on Chrome.
it('sends a form with Enter', function () {
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML = "<form onsubmit=\"done.textContent = 7; return false\"><input id=a><input id=b><button>Go</button></form><p id=done></p>"');
    $page->keys('#a', 'Enter')->assertSeeIn('#done', '7');
});

it('clicks what a clip-path leaves', function () {
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML = "<button id=a style=\"clip-path: inset(2px)\" onclick=\"this.textContent = 7\">A</button>"');
    $page->click('#a')->assertSeeIn('#a', '7');
});

it('fills what fits', function () {
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML = "<input id=a maxlength=3>"');
    $page->fill('#a', 'abcdef')->assertValue('#a', 'abc');
});
