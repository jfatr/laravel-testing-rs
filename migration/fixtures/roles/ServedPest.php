<?php
declare(strict_types=1);

require_once __DIR__.'/ServedCase.php';

// The same cases in Pest, whose own server is the frontend and the application at once.
abstract class ServedPest extends ServedCase
{
    protected function frontendUrl(string $path): string { return $path; }
    protected function browsingAsMember($page, ?string $email=null): object { return $this->signIn($page,'browsingAsMember',$email); }
    protected function browsingAsEditor($page, ?string $email=null): object { return $this->signIn($page,'browsingAsEditor',$email); }
    protected function browsingAsAdmin(?string $email, $page): object { return $this->signIn($page,'browsingAsAdmin',$email); }

    protected function browsingAsStranger($page): void
    {
        $page->navigate('/panel')->assertSee('Hello');
    }

    private function signIn($page, string $helper, ?string $email): object
    {
        $user=$this->browserRoleModel($helper,$email,[]);
        $page->navigate('/login')->fill('email',$user->email)->press('Sign in');
        $page->assertSee('Hello '.$user->email)->assertSeeIn('#role',$user->role);
        return $user;
    }
}
