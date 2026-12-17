<?php

it('opens the CompanyUser workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsCompanyUser(page: $page, email: 'role-0@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('opens the LawFirmUser workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsLawFirmUser(page: $page, email: 'role-1@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('opens the Advisor workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsAdvisor(page: $page, email: 'role-2@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('opens the Taxi workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsTaxi(page: $page, email: 'role-3@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('opens the Admin workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsAdmin(page: $page, email: 'role-4@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('opens the AdvisorExport workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsAdvisorExport(page: $page, email: 'role-5@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('opens the AdvisoryFirmExport workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsAdvisoryFirmExport(page: $page, email: 'role-6@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('opens the ReadOnlyVisitor workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsReadOnlyVisitor(page: $page, email: 'role-7@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('opens the SingleBranchEmployee workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsSingleBranchEmployee(page: $page, email: 'role-8@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});

it('opens the OwnerWithoutPlanModules workspace', function () {
    \Illuminate\Support\Facades\Mail::fake();
    $page = visit($this->frontendSignInEntrypoint());
    $this->browsingAsOwnerWithoutPlanModules(page: $page, email: 'role-9@example.test');
    $page->assertVisible('[data-testid=user-menu-button]');
    $this->parkBrowserPage($page);
});
