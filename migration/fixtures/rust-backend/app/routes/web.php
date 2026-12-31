<?php

use App\Events\AccountSynced;
use App\Jobs\AuditAccount;
use App\Jobs\CloseAccount;
use App\Jobs\CloseCount;
use App\Jobs\CountAccount;
use App\Jobs\ExportAccount;
use App\Jobs\SyncAccount;
use App\Mail\Goodbye;
use App\Mail\Welcome;
use App\Models\User;
use App\Notifications\AccountClosed;
use App\Notifications\AccountOpened;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Route;

Route::prefix('api')->group(function () {
    Route::get('/accounts', fn () => ['count' => User::count()]);

    Route::post('/accounts', function (Request $request) {
        $input = $request->validate(['name' => 'required', 'email' => 'required|email']);
        $user = User::create($input + ['password' => 'secret']);
        SyncAccount::dispatch($user->id);
        SyncAccount::dispatch($user->id);
        Mail::to($user->email)->send(new Welcome);

        return response()->json(['id' => $user->id, 'name' => $user->name], 201);
    });

    Route::post('/accounts/{user}/notify', function (User $user) {
        $user->notify(new AccountOpened);

        return ['ok' => true];
    });

    Route::post('/accounts/{user}/welcome', function (User $user) {
        Mail::to($user->email)->queue(new Welcome);

        return ['ok' => true];
    });

    Route::post('/accounts/sync', function () {
        Bus::batch(User::all()->map(fn (User $user) => new SyncAccount($user->id)))->dispatch();

        return ['ok' => true];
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

    Route::get('/rate', fn () => Http::get('https://rates.test/today')->json());
});
