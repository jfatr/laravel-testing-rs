<?php
// All of them fail: the afterEach() of the folder does.
it('fails in the hook of its folder', function () {
    visit('/orders')->assertSee('Orders');
});
