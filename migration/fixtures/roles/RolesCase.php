<?php
// What the helpers of a project do in Pest, where the adapter does it in Rust.
trait RolesCase
{
    private const DEFAULTS=['member'=>'ada@example.test','editor'=>'ivo@example.test','admin'=>'root@example.test'];

    protected function frontendUrl(string $path): string
    {
        return getenv('PEST_FRONTEND_URL').$path;
    }

    protected function browsingAsMember($page, ?string $email=null, array $modules=[]): void { $this->signIn($page,'member',$email,$modules); }
    protected function browsingAsEditor($page, ?string $email=null): void { $this->signIn($page,'editor',$email); }
    protected function browsingAsAdmin(?string $email, $page): void { $this->signIn($page,'admin',$email); }
    protected function browsingAsAuditor($page): void { throw new RuntimeException('no role for browsingAsAuditor'); }

    protected function browsingAsStranger($page): void
    {
        $page->script("() => { document.cookie='session=0123456789; path=/'; return null }");
        $page->navigate($this->frontendUrl('/panel'));
        if (!str_ends_with($page->url(),'/panel')) throw new RuntimeException('the session is of another case');
    }

    private function signIn($page, string $role, ?string $email, array $modules=[]): void
    {
        $email??=self::DEFAULTS[$role];
        $page->navigate($this->frontendUrl('/login'));
        $page->script('() => { localStorage.clear(); return null }');
        $page->fill('email',$email)->fill('password','secret')->fill('modules',implode(',',$modules))->press('Sign in');
        $page->assertSee('Hello '.$email)->assertSeeIn('#role',$role);
    }

    protected function frontendAccount($page): array
    {
        return $page->script('async () => (await fetch("/session")).json()');
    }

    protected function frontendSession($page): array { return $this->frontendAccount($page); }
}
