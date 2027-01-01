<?php

function data_of_a_file(): mixed
{
    return require base_path('config/plain.php');
}

it('reads a file of PHP that only returns data', function () {
    expect(data_of_a_file())->toBe([
        'a' => 1, 5 => 'five', 6 => "it's # no // comment /* here */", 'user' => 'App\Models\User', 'plan' => 'App\Enums\Plan',
        'std' => 'stdClass', 'n' => -2.5, 'deep' => ['x' => [true, null, 'ab']], '7' => "tab\t",
    ]);
});

it('reads a file of the configuration', function () {
    $file = require base_path('config/app.php');

    expect($file)->toBeArray();
});
