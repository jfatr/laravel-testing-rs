<?php
declare(strict_types=1);

namespace Tests;

use App\Models\{Tenant, User};

abstract class BrowserCase extends TestCase
{
    use Concerns\ChoosesHandlers;
    use Concerns\CompletesWizards;
    use Concerns\EntersShop;
    use Concerns\HasFrontend;
    use Concerns\WaitsForPages;

    private ?string $seen = null;
    private static int $counted = 0;

    // PHP runs it: a static property is of the whole process.
    protected function timesCounted(): int
    {
        return ++self::$counted;
    }

    // Only the test case can call it.
    protected function portal(): string
    {
        return (string) config('shop.domain');
    }

    // PHP runs it, and it calls a function of Pest.php.
    protected function countedPrice(): string
    {
        return ++self::$counted > 0 ? priceWithCurrency(User::query()->count()) : '';
    }

    /** @return list<string> */
    protected function countedPlaces(): array
    {
        return ++self::$counted > 0 ? placesOfPest() : [];
    }

    // It writes a private property, which only this class can see.
    protected function openOnce($page)
    {
        $page->assertSee('Orders');
        $this->seen = ($this->seen ?? '').'x';

        return $page;
    }

    protected function seenTimes(): string
    {
        return $this->seen ?? 'never';
    }

    // Its attribute has the line that PHP gives as the first of the method.
    #[\Override]
    protected function noteOrders(int $count): void
    {
        parent::noteOrders($count);
    }

    protected function openAs($page, ?User $user = null)
    {
        return $this->signInThrough($page, $user);
    }

    protected function checkBoth($one, $two): void
    {
        $one->assertSee('Second');
        $two->assertSee('Second');
    }

    // What it gives is what the page answers, and nobody has to take it.
    protected function saves($page)
    {
        return $page->script('window.saved = true; true');
    }

    // The loop gives a value to a parameter that was null.
    protected function maybeMissing($page, $flag = null, string $text = 'missing'): void
    {
        foreach (['set'] as $flag) {
        }
        if ($flag !== null) $page->assertSee($text);
    }

    protected function title(): string
    {
        return 'Orders';
    }

    protected function seesTitle(object $page): object
    {
        return parent::seesTitle($page)->assertDontSee(parent::title());
    }

    // Signs in with a user that may be left out. The role adapter has it, and the default is the one of this method.
    protected function signInThrough(object $page, ?User $user = null): object
    {
        $user ??= $this->member();
        $page->navigate('/login')->fill('email',$user->email)->press('Enter');

        return $page->assertSee('Hello '.$user->email);
    }

    // The same, with a default that only the project names say, and the user back.
    protected function enterAs($page, ?User $user = null): User
    {
        $page->navigate('/login');
        if ($user === null) {
            $user = $this->admin();
        }
        $page->fill('email',$user->email)->press('Enter')->assertSee('Hello '.$user->email);

        return $user;
    }

    // Nobody told the adapter of this one, so Rust has its body.
    protected function enterSlowly($page, ?User $user = null): User
    {
        $user = $user ?? $this->member('slow@example.test');
        $page->navigate('/login')->fill('email',$user->email)->press('Enter')->assertSee('Hello '.$user->email);

        return $user;
    }

    // Called by several tests: the sign-in is of the adapter, and the rest is written once.
    protected function signsAndSees($page, User $user): string
    {
        $this->signInThrough($page, $user);
        $this->seesWho($page, $user);

        return $page->text('#role');
    }

    protected function seesWho($page, User $user): void
    {
        $page->assertSee('Hello '.$user->email);
        $page->assertSeeIn('#role', $user->role);
    }

    protected function member(string $email = 'member@example.test'): User
    {
        return User::query()->create(['email'=>$email,'role'=>'member']);
    }

    protected function admin(): User
    {
        return User::query()->create(['email'=>'admin@example.test','role'=>'admin']);
    }

    protected function tenant(string $slug, string $name): Tenant
    {
        return Tenant::query()->create(['slug'=>$slug,'name'=>$name]);
    }

    // The two origins of the shop, at the port where this test serves it.
    protected function portalUrl(string $path = '/'): string
    {
        return $this->originOf(config('shop.domain')).$path;
    }

    protected function tenantUrl(Tenant $tenant, string $path = '/'): string
    {
        return $this->originOf($tenant->slug.'.'.config('shop.domain')).$path;
    }

    protected function strangerUrl(): string
    {
        return $this->originOf('portal.example.localhost').'/';
    }

    private function originOf(string $host): string
    {
        return 'http://'.$host.':'.parse_url(config('app.url'),PHP_URL_PORT);
    }

    protected function openOrders(): object
    {
        return visit('/orders')->assertSee('Orders');
    }
}
