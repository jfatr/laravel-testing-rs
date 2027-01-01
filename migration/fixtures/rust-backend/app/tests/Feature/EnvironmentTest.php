<?php

use App\Models\User;
use App\Models\Visit;
use Illuminate\Support\Facades\Validator;

it('reads a configuration file with the environment of then', function () {
    putenv('SESSION_COOKIE=desk');
    $first = require config_path('session.php');
    putenv('SESSION_COOKIE=shop');
    $second = require config_path('session.php');
    putenv('SESSION_COOKIE');

    expect($first['cookie'])->toBe('desk');
    expect($second['cookie'])->toBe('shop');
});

it('goes on in an application made with another environment', function () {
    putenv('SESSION_COOKIE=desk');
    $this->refreshApplication();
    putenv('SESSION_COOKIE');

    expect(config('session.cookie'))->toBe('desk');
    $this->getJson('/api/accounts')->assertOk()->assertJsonPath('count', 0);
});

it('finds a variable of its environment where env() looks first', function () {
    putenv('APP_LOCALE=fr');
    $this->refreshApplication();
    expect(config('app.locale'))->toBe('es');

    $_SERVER['APP_LOCALE'] = 'fr';
    $_ENV['APP_LOCALE'] = 'fr';
    $this->refreshApplication();
    expect(config('app.locale'))->toBe('fr');

    $_SERVER['APP_LOCALE'] = 'es';
    $_ENV['APP_LOCALE'] = 'es';
    putenv('APP_LOCALE=es');
});

it('reads the configuration around and inside what it sets', function () {
    config(['services.shop' => ['key' => 'a', 'deep' => ['on' => true]]]);
    expect(config('services.shop.key'))->toBe('a')
        ->and(config('services.shop.deep.on'))->toBeTrue()
        ->and(config('services.shop.none', 'usual'))->toBe('usual');

    config(['services.shop.key' => 'b']);
    expect(config('services.shop'))->toBe(['key' => 'b', 'deep' => ['on' => true]]);

    config(['services.shop' => ['key' => 'c']]);
    expect(config('services.shop.key'))->toBe('c')
        ->and(config('services.shop.deep'))->toBeNull();
});

it('has the functions of an extension, and knows what can be called', function () {
    expect(function_exists('mb_strlen'))->toBeTrue();
    expect(fn () => 1)->toBeCallable();
    expect('no such function')->not->toBeCallable();
});

it('checks plain fields by the rules of a validator', function () {
    $rules = [
        'seats' => ['nullable', 'integer', 'max:9', 'min:2'],
        'fuel_type' => ['nullable', 'string', 'in:"diesel","gas, or ""oil"""'],
        'weight' => 'numeric|max:10.5',
        'name' => 'string|min:2|max:3',
        'tags' => ['array', 'min:2'],
    ];
    $errors = fn (array $data, ?array $by = null) => Validator::make($data, $by ?? $rules)->errors()->getMessages();

    expect($errors([]))->toBe([])
        ->and($errors(['seats' => 5, 'fuel_type' => 'diesel', 'weight' => '10.5', 'name' => 'añó', 'tags' => [1, 2]]))->toBe([])
        ->and($errors(['seats' => null, 'fuel_type' => 'gas, or "oil"', 'weight' => ' 10', 'name' => '']))->toBe([])
        ->and($errors(['seats' => 10, 'fuel_type' => 'coal', 'weight' => '11', 'name' => 'a', 'tags' => []]))->toBe([
            'seats' => ['El campo seats no pasa de 9.'],
            'fuel_type' => ['El campo fuel type no es válido.'],
            'weight' => ['El campo weight no pasa de 10.5.'],
            'name' => ['El campo name llega a 2 letras.'],
            'tags' => ['El campo tags llega a 2 elementos.'],
        ])
        ->and($errors(['seats' => '1', 'weight' => null, 'name' => 1234]))->toBe([
            'seats' => ['El campo seats llega a 2.'],
            'weight' => ['El campo weight debe ser un número.'],
            'name' => ['El campo name debe ser un texto.', 'El campo name no pasa de 3 letras.'],
        ])
        ->and($errors(['seats' => 'x', 'name' => null]))->toBe([
            'seats' => ['El campo seats debe ser un entero.', 'El campo seats llega a 2.'],
            'name' => ['El campo name debe ser un texto.', 'El campo name llega a 2 letras.'],
        ]);

    $worn = Validator::make(['seats' => 10], $rules);
    expect($worn->errors()->get('seats'))->toBe(['El campo seats no pasa de 9.'])
        ->and($worn->errors()->get('weight'))->toBe([])
        ->and($worn->errors()->first('seats'))->toBe('El campo seats no pasa de 9.');

    $either = ['plate' => ['nullable', 'string', 'required_without:frame_id'], 'frame_id' => ['nullable', 'required_without:plate']];
    expect($errors(['plate' => 'A1'], $either))->toBe([])
        ->and($errors(['plate' => ' '], $either))->toBe([
            'plate' => ['El campo plate es obligatorio sin frame id.'],
            'frame_id' => ['El campo frame id es obligatorio sin plate.'],
        ])
        ->and($errors([], ['plate' => ['required', 'string', 'integer']]))->toBe(['plate' => ['El campo plate es obligatorio.']])
        ->and($errors([], ['plate' => ['required_without:']]))->toBe(['plate' => ['El campo plate es obligatorio sin .']])
        ->and($errors(['fuel' => 1], ['plate' => ['required_without:']]))->toBe(['plate' => ['El campo plate es obligatorio sin .']]);
});

it('leaves a field that is not there to no rule when it is there sometimes', function () {
    $errors = fn (array $data, string $rules) => Validator::make($data, ['plate' => $rules])->errors()->getMessages();

    expect($errors([], 'sometimes|required_without:frame'))->toBe([])
        ->and($errors([], 'sometimes|required'))->toBe([])
        ->and($errors([], 'required|sometimes'))->toBe([])
        ->and($errors(['plate' => null], 'sometimes|required'))->toBe(['plate' => ['El campo plate es obligatorio.']])
        ->and($errors(['plate' => ''], 'sometimes|required_without:frame'))->toBe(['plate' => ['El campo plate es obligatorio sin frame.']]);
});

it('writes the name of a field in words', function () {
    $errors = Validator::make(['engineSize' => 'big'], ['fuelType' => 'required_without:frameId,car_id,VIN', 'engineSize' => 'integer'])->errors();

    expect($errors->getMessages())->toBe([
        'fuelType' => ['El campo fuel type es obligatorio sin frame id / car id / v i n.'],
        'engineSize' => ['El campo engine size debe ser un entero.'],
    ]);
});

it('says once what two rules say of a field, and knows the blanks of PHP', function () {
    $errors = fn (array $data, string $rules) => Validator::make($data, ['name' => $rules])->errors()->getMessages();

    expect($errors(['name' => 'abc'], 'max:2|max:2'))->toBe(['name' => ['El campo name no pasa de 2 letras.']])
        ->and($errors(['name' => "\x0b\0"], 'required'))->toBe(['name' => ['El campo name es obligatorio.']])
        ->and($errors(['name' => "\x0c"], 'required'))->toBe([]);
});

it('takes the attributes of a model as its row has them', function () {
    $user = (new User)->setRawAttributes(['name' => 'Ada', 'email_verified_at' => '2026-01-02 03:04:05'], true);
    $other = (new User(['name' => 'Joan']))->setRawAttributes(['email' => 'grace@example.org']);

    expect($user->name)->toBe('Ada')
        ->and($user->email_verified_at->format('d/m/Y H:i'))->toBe('02/01/2026 03:04')
        ->and($user->isDirty())->toBeFalse()
        ->and($other->name)->toBeNull()
        ->and($other->isDirty('email'))->toBeTrue();
});

it('knows whether a model writes its dates', function () {
    $still = new User;
    $still->timestamps = false;

    expect((new User)->usesTimestamps())->toBeTrue()
        ->and((new User)->getCreatedAtColumn())->toBe('created_at')
        ->and((new User)->getUpdatedAtColumn())->toBe('updated_at')
        ->and($still->usesTimestamps())->toBeFalse()
        ->and((new Visit)->usesTimestamps())->toBeFalse();
});

it('writes no dates of a model that has them off', function () {
    $still = User::factory()->make();
    $still->timestamps = false;
    $still->save();
    $user = User::factory()->create(['updated_at' => '2020-01-02 03:04:05']);
    $user->timestamps = false;
    $user->update(['name' => 'Ada']);

    expect($still->fresh()->created_at)->toBeNull()
        ->and($still->fresh()->updated_at)->toBeNull()
        ->and($user->touch())->toBeFalse()
        ->and($user->fresh()->name)->toBe('Ada')
        ->and($user->fresh()->updated_at->format('Y-m-d'))->toBe('2020-01-02')
        ->and($user->timestamps)->toBeFalse()
        ->and((new User)->timestamps)->toBeTrue()
        ->and((new Visit)->timestamps)->toBeFalse();
});

it('encrypts any value with the key of the application, and a text alone in another way', function () {
    $kept = \Illuminate\Support\Facades\Crypt::encrypt(['a' => 'one', 'b' => 2]);

    expect(\Illuminate\Support\Facades\Crypt::decrypt($kept))->toBe(['a' => 'one', 'b' => 2])
        ->and(\Illuminate\Support\Facades\Crypt::decryptString($kept))->toBe(serialize(['a' => 'one', 'b' => 2]))
        ->and(decrypt(\Illuminate\Support\Facades\Crypt::encrypt('one')))->toBe('one');
});

it('reads a variable as the configuration does', function () {
    $read = fn (string $value) => \Tests\Support\Programs::variable('NAME_OF_THIS_TEST', $value);

    expect(array_map($read, ['(true)', 'FALSE', 'empty', 'null', '"a \'b\'"', "'c'", '12', '']))->toBe([true, false, '', null, "a 'b'", 'c', '12', ''])
        ->and(env('NAME_OF_THIS_TEST'))->toBeNull()
        ->and(env('NAME_OF_THIS_TEST', 'other'))->toBe('other')
        ->and(env('NAME_OF_THIS_TEST', fn () => 7))->toBe(7);
});

it('reads the URL of a database that only the programs get', function () {
    expect(getenv('DB_URL'))->toBe('')
        ->and(getenv('DATABASE_URL'))->toBeFalse()
        ->and(env('DATABASE_URL', 'none'))->toBe('none');

    putenv('DATABASE_URL=of the test');
    expect(getenv('DATABASE_URL'))->toBe('of the test');
    putenv('DATABASE_URL');
});
