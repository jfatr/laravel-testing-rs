<?php
test('frontend model', function () {
    $screen = visit($this->frontendSignInEntrypoint());
    $modules = ['reports'];
    $address = 'owner@example.test';
    $owner = $this->browsingAsCompanyUser(page: $screen, contractedModules: [...$modules, 'exports'], email: $address);
    expect($owner->fresh()->name)->toBe('owner@example.test');
    $owner->forceDelete();
    $this->parkBrowserPage($screen);
});
