<?php
// Each of these has to fail, on Chrome and on Blood Browser, which would pass them by itself.
it('rejects a form that Enter does not send', function () {
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML = "<form onsubmit=\"done.textContent = 7; return false\"><input id=a><input id=b></form><p id=done></p>"');
    $page->keys('#a', 'Enter')->assertSeeIn('#done', '7');
});

it('rejects a click on what a clip-path cuts away', function () {
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML = "<button id=a style=\"clip-path: inset(50%)\" onclick=\"this.textContent = 7\">A</button>"');
    $page->click('#a')->assertSeeIn('#a', '7');
});

it('rejects a page that does not load', function () {
    $page = visit($this->base.'/');
    $page->script('document.body.innerHTML = "<p>Before</p><a id=a href=\"http://127.0.0.1:9/\">Go</a>"');
    $page->click('#a')->assertSee('Before');
});
