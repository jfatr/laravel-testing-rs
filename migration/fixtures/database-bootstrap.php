<?php
declare(strict_types=1);

namespace App;

use Illuminate\Container\Container;
use Illuminate\Database\Capsule\Manager;
use Illuminate\Database\Eloquent\Factories\Factory;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Testing\TestResponse;
use Symfony\Component\HttpFoundation\JsonResponse;

require getenv('LARAVEL_AUTOLOAD');

final class Account extends Model
{
    use HasFactory;
    public $timestamps = false;
    protected $guarded = [];
    protected static function newFactory(): AccountFactory { return new AccountFactory; }
}

final class AccountFactory extends Factory
{
    protected $model = Account::class;
    public function renamed(): self { return $this->state(['name'=>'Changed']); }
    public function definition(): array { return ['name'=>'Default']; }
}

$container = new Container;
Container::setInstance($container);
$container->instance(\Faker\Generator::class,\Faker\Factory::create());
$db = new Manager($container);
$db->addConnection(['driver'=>'sqlite','database'=>':memory:']);
$db->setEventDispatcher(new \Illuminate\Events\Dispatcher($container));
$db->bootEloquent();
$container->instance('db',$db->getDatabaseManager());
$db->getConnection()->getSchemaBuilder()->create('accounts',function ($table) {
    $table->id();
    $table->string('name');
    $table->softDeletes();
});
return new class {
    public Account $user;
    private int $id;
    public function actingAs(Account $account): void { $this->id = $account->getKey(); }
    public function getJson(string $path): TestResponse
    {
        $response = $path === '/me' ? new JsonResponse(Account::findOrFail($this->id)->toArray()) : new JsonResponse([],404);
        return TestResponse::fromBaseResponse($response);
    }
};
