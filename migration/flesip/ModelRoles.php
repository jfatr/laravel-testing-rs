<?php

use Illuminate\Support\Facades\Mail;

it('opens a branch workspace with an employee fixture', function () {
    Mail::fake();
    $page=visit($this->frontendSignInEntrypoint());
    $owner=$this->fabricateBrowserCompanyOwner('employer@example.test');
    $company=$this->companyOf($owner);
    $branch=$company->salePoints()->withoutGlobalScopes()->firstOrFail();
    $employee=$this->browsingAsCompanyEmployee($page,$company,$branch,'worker@example.test');
    expect($employee->email)->toBe('worker@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('signs in the existing fixture through the UI', function () {
    Mail::fake();
    $owner=$this->fabricateBrowserCompanyOwner('company-ui@example.test');
    $page=visit($this->frontendUrl('/auth/login?callbackUrl=%2Finvoices'));
    $this->signInThroughFrontendUi($page,$owner);
    $this->waitForBrowserText($page,'Hola Browser Company Owner',30.0);
    $page->assertPathIs('/dashboard');
    $this->parkBrowserPage($page);
});

it('opens the workspace of an existing company fixture', function () {
    Mail::fake();
    $owner=$this->fabricateBrowserCompanyOwner('company-account@example.test');
    $page=visit($this->frontendSignInEntrypoint());
    $this->signInThroughFrontend($page,$owner);
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('passes the signed-in owner directly to a fixture helper', function () {
    Mail::fake();
    $page=visit($this->frontendSignInEntrypoint());
    $company=$this->companyOf($this->browsingAsCompanyUser($page,'nested-owner@example.test'));
    expect($company->exists)->toBeTrue();
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});
