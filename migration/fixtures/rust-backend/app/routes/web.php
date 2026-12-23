<?php

use App\Jobs\SyncAccount;
use App\Mail\Welcome;
use App\Models\User;
use App\Notifications\AccountOpened;
use Illuminate\Http\Request;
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

    Route::get('/rate', fn () => Http::get('https://rates.test/today')->json());
});
