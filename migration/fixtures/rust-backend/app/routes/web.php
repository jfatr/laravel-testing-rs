<?php

use App\Enums\Mood;
use App\Events\AccountSynced;
use App\Features\NewDashboard;
use App\Http\Requests\RenameRequest;
use App\Jobs\AuditAccount;
use App\Jobs\CloseAccount;
use App\Jobs\CloseCount;
use App\Jobs\CountAccount;
use App\Jobs\ExportAccount;
use App\Jobs\RenameAccount;
use App\Jobs\SyncAccount;
use App\Mail\Goodbye;
use App\Mail\SeatFreedMail;
use App\Mail\SeatLeftMail;
use App\Mail\Welcome;
use App\Models\User;
use App\Notifications\AccountClosed;
use App\Notifications\AccountOpened;
use App\Notifications\SeatTaken;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Process;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\Storage;
use Laravel\Pennant\Feature;

Route::get('/labels', fn () => '')->name('labels.index');
Route::get('/labels/{label?}', fn () => '')->name('labels.show');

Route::prefix('api')->group(function () {
    // What the cache keeps of them is an object of PHP, and the same JSON as an array and a text in Rust.
    Route::post('/plates', function () {
        Cache::put('plates', collect(['one' => 'A1', 'two' => 'B2']), 60);
        Cache::put('mood', Mood::Good, 60);

        return ['ok' => true];
    });
    Route::get('/accounts/{user}/features', fn (User $user) => [
        'dashboard' => Feature::for($user)->active(NewDashboard::class),
        'search' => Feature::for($user)->active('beta-search'),
        'color' => Feature::for($user)->value('plan-color'),
    ]);
    Route::post('/accounts/{user}/features', function (User $user) {
        Feature::for($user)->activate('beta-search');
        Feature::for($user)->deactivate(NewDashboard::class);

        return ['ok' => true];
    });
    Route::get('/features', fn () => ['search' => Feature::for(null)->active('beta-search')]);
    Route::get('/name', fn () => ['name' => config('app.name'), 'minutes' => (int) config('session.lifetime')]);
    Route::get('/team', fn (Request $request) => ['team' => $request->header('X-Team')]);
    Route::get('/accounts', fn () => ['count' => User::count()]);

    Route::get('/ip', fn (Request $request) => ['ip' => $request->ip()]);

    Route::post('/bytes', fn (Request $request) => ['length' => strlen($request->getContent()), 'hex' => bin2hex($request->getContent())]);

    Route::get('/trace', fn (Request $request) => ['trace' => $request->header('X-Trace')]);

    Route::post('/accounts', function (Request $request) {
        $input = $request->validate(['name' => 'required', 'email' => 'required|email']);
        $user = User::create($input + ['password' => 'secret']);
        SyncAccount::dispatch($user->id);
        SyncAccount::dispatch($user->id);
        Mail::to($user->email)->send(new Welcome);

        return response()->json(['id' => $user->id, 'name' => $user->name], 201);
    });

    Route::put('/accounts/{user}', function (RenameRequest $request, User $user) {
        DB::transaction(fn () => $user->update($request->validated()));

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/notify', function (User $user) {
        $user->notify(new AccountOpened);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/welcome', function (User $user) {
        Mail::to($user->email)->queue(new Welcome);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/note', function (User $user) {
        Mail::to($user->email)->queue(new Welcome);

        return ['ok' => true];
    });

    Route::post('/accounts/sync', function () {
        Bus::batch(User::all()->map(fn (User $user) => new SyncAccount($user->id)))->dispatch();

        return ['ok' => true];
    });

    Route::post('/accounts/invite', function () {
        DB::transaction(fn () => User::query()->create(['name' => 'Ada', 'email' => 'ada@example.org', 'password' => 'secret']));

        return ['count' => User::query()->count()];
    });
    Route::post('/accounts/archive', function () {
        return ['count' => DB::connection('archive')->scalar("select count(*) from pg_database where datname = 'archived_accounts'")];
    });
    Route::post('/accounts/count', function () {
        $jobs = User::all()->map(fn (User $user) => new CountAccount($user->id));
        Bus::batch($jobs)->then(fn () => CloseCount::dispatch())->dispatch();

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/sync', function (User $user) {
        Bus::chain([Bus::batch([new SyncAccount($user->id)]), new ExportAccount($user->id)])->dispatch();

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/synced', function (User $user) {
        AccountSynced::dispatch($user->id);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/audit', function (User $user) {
        AuditAccount::dispatch($user->id);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/export', function (User $user) {
        ExportAccount::dispatch($user->id);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/close', function (User $user) {
        CloseAccount::dispatch($user->id);
        Mail::to($user->email)->send(new Goodbye);
        $user->notify(new AccountClosed);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/rename', function (User $user) {
        RenameAccount::dispatch($user->id, 'renamed');

        return ['ok' => true];
    });

    Route::post('/links/upload', function () {
        $link = Storage::temporaryUploadUrl('notes/one two.txt', now()->addHour(), ['ContentType' => 'text/plain']);

        return ['url' => $link['url'], 'headers' => $link['headers']];
    });

    Route::post('/links/download', fn () => ['url' => Storage::temporaryUrl('notes/one two.txt', now()->addHour())]);

    // What a program of the application finds.
    Route::get('/surroundings', fn () => ['said' => Process::run('echo "$APP_ENV ${DB_DATABASE%_test_*}"')->output()]);

    Route::get('/said', fn () => ['said' => Process::run('echo real')->output()]);

    Route::post('/accounts/{user}/free', function (User $user) {
        Mail::to($user->email)->send(new SeatFreedMail);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/leave', function (User $user) {
        Mail::to($user->email)->send(new SeatLeftMail);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/open', function (User $user) {
        $user->notify(new AccountOpened);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/take', function (User $user) {
        $user->notify(new SeatTaken);

        return ['ok' => true];
    });

    // What a request asks for, as it came.
    Route::any('/echo', fn (Request $request) => [
        'query' => rawurldecode((string) $request->server('QUERY_STRING')),
        'body' => json_decode($request->getContent(), true),
        'header' => $request->header('X-Said'),
        'token' => $request->header('Authorization'),
    ]);

    Route::post('/accounts/{user}/warn', function (User $user) {
        Log::warning('The account is late.', ['id' => $user->id]);
        Log::info('Told.');

        return ['ok' => true];
    });

    Route::get('/rates', fn () => array_map(fn (string $day) => rescue(fn () => Http::get("https://rates.test/$day")->successful(), false, false), ['yesterday', 'today']));
    Route::get('/rate', fn () => Http::get('https://rates.test/today')->json());
});
