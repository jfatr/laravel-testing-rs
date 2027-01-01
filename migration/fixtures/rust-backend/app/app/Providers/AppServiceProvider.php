<?php

namespace App\Providers;

use App\Http\Middleware\CloseAtNight;
use App\Http\Middleware\CountVisits;
use App\Models\Member;
use App\Models\RecentVisit;
use App\Models\Traveller;
use App\Models\User;
use App\Models\Visit;
use App\Services\Greeter;
use App\Services\LoudGreeter;
use App\Services\Sealer;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\ServiceProvider;
use Laravel\Pennant\Feature;

class AppServiceProvider extends ServiceProvider
{
    public function register(): void
    {
        config(['auth.guards.external' => ['driver' => 'session', 'provider' => 'users'], 'auth.guards.keys' => ['driver' => 'token', 'provider' => 'users']]);
        $this->app->bind(Greeter::class, LoudGreeter::class);
        // One that only the container knows how to make.
        $this->app->bind(Sealer::class, fn () => new class extends Sealer
        {
            public function seal(string $name): string
            {
                return 'waxed '.$name;
            }
        });
    }

    /** Relations that the model's class doesn't write. */
    public function boot(): void
    {
        // Without a session, as the routes of an API.
        Route::middleware('api')->prefix('api')->group(function () {
            Route::get('/open/team', fn (Request $request) => ['team' => $request->query('team')]);
            Route::get('/open/me', fn (Request $request) => ['name' => $request->user()?->name])->middleware('auth');
            Route::get('/open/limited', fn () => ['ok' => true])->middleware('throttle:60,1');
            Route::get('/open/counted', fn () => ['ok' => true])->middleware(CountVisits::class);
            Route::get('/open/night', fn () => ['ok' => true])->middleware(CloseAtNight::class);
            Route::get('/open/accounts/{user}', fn (User $user) => ['name' => $user->name]);
        });
        Feature::define('beta-search', fn (?User $user) => false);
        Feature::define('plan-color', 'blue');
        Artisan::command('accounts:greet {--ask}', function () {
            if ($this->option('ask')) {
                $this->ask('Name?');
            }
        });
        Artisan::command('accounts:rename {id} {name}', function (string $id, string $name) {
            User::query()->findOrFail($id)->update(['name' => $name]);
        });
        Member::resolveRelationUsing('lateVisits', fn (Member $member) => $member->hasMany(Visit::class, 'user_id')->where('last_activity', '>', 5)->orderBy('id'));
        Member::resolveRelationUsing('accountsSoFar', fn (Member $member) => $member->hasMany(Traveller::class, 'id')->where('created_at', '<=', now()));
        Member::resolveRelationUsing('allVisits', fn (Member $member) => $member->hasMany(RecentVisit::class, 'user_id')->withoutGlobalScope('recent')->orderBy('id'));
        // What it asks is another thing for each member: only PHP knows.
        Member::resolveRelationUsing('ownVisits', fn (Member $member) => $member->hasMany(Visit::class, 'user_id')->where('payload', $member->email));
    }
}
