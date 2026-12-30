<?php
declare(strict_types=1);

namespace Tests\Concerns;

use App\Models\User;
use Pest\Browser\Api\AwaitableWebpage;
use Pest\Browser\Api\PendingAwaitablePage;
use Pest\Browser\Api\Webpage;
use Pest\Browser\Playwright\Playwright;
use PHPUnit\Framework\ExpectationFailedException;
use RuntimeException;

// A sign-in with the page of Playwright itself, for the tests that give a page.
trait EntersShop
{
    private const int ENTER_TIMEOUT = 9_000;

    protected function enterShop(PendingAwaitablePage|AwaitableWebpage|null $page, string $email): User
    {
        $user = $this->member($email);
        if ($page === null) {
            session(['user' => $user->id]);

            return $user;
        }
        $this->sendSignIn($page, $user);

        return $user;
    }

    protected function sendSignIn(PendingAwaitablePage|AwaitableWebpage|Webpage $page, User $user): PendingAwaitablePage|AwaitableWebpage|Webpage
    {
        $email = json_encode($user->email, JSON_THROW_ON_ERROR);
        $script = <<<JS
            (async () => {
                window.sent = (window.sent ?? 0) + 1;
                const form = await fetch('/login').then(response => response.text());
                const token = new DOMParser().parseFromString(form, 'text/html').querySelector('[name=_token]').value;
                const response = await fetch('/login', {method: 'POST', body: new URLSearchParams({_token: token, email: {$email}})});
                return {status: response.status, times: window.sent};
            })()
        JS;
        $driver = $page instanceof Webpage ? null : $page->page();
        try {
            $answer = Playwright::usingTimeout(
                self::ENTER_TIMEOUT,
                fn (): mixed => $driver === null ? $page->script($script) : $driver->evaluate($script),
            );
        } catch (ExpectationFailedException $error) {
            if ($driver === null) {
                throw $error;
            }
            throw new RuntimeException('nobody signed in: '.$error->getMessage());
        }
        if ($answer['status'] !== 200 || $answer['times'] !== 1) {
            throw new RuntimeException('the shop answered '.json_encode($answer));
        }

        return $page;
    }
}
