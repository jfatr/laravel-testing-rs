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
    protected function withFaker() { return null; } // Fixed attributes only.
    public function renamed(): self { return $this->state(['name'=>'Changed']); }
    public function definition(): array { return ['name'=>'Default']; }
}

$container = new Container;
Container::setInstance($container);
$database = ':memory:';
if (getenv('BROWSER_DATABASE_FIXTURE')==='1') {
    $routes=new \Illuminate\Routing\RouteCollection;
    $routes->add((new \Illuminate\Routing\Route('GET','/account',fn()=>null))->name('account'));
    $routes->add((new \Illuminate\Routing\Route('GET','/account/{id}',fn()=>null))->name('account.show'));
    $container->instance('url',new \Illuminate\Routing\UrlGenerator($routes,\Illuminate\Http\Request::create('http://localhost/')));
    $database = dirname(getenv('LARAVEL_TEST_EFFECTS')).'/accounts.sqlite';
    touch($database);
}
$db = new Manager($container);
$db->addConnection(['driver'=>'sqlite','database'=>$database]);
$db->setEventDispatcher(new \Illuminate\Events\Dispatcher($container));
$db->bootEloquent();
$container->instance('db',$db->getDatabaseManager());
if (!$db->getConnection()->getSchemaBuilder()->hasTable('accounts')) $db->getConnection()->getSchemaBuilder()->create('accounts',function ($table) {
    $table->id();
    $table->string('name');
    $table->softDeletes();
});
return new class {
    public Account $user;
    public function browserRoleModel(string $role, ?string $email, array $modules): Account
    {
        if ($role!=='browsingAsCompanyUser' || $email!=='owner@example.test' || $modules!==['reports','exports']) {
            throw new \RuntimeException('Unexpected role');
        }
        return Account::query()->create(['name'=>$email]);
    }
    private int $id;
    public function actingAs(Account $account): void { $this->id = $account->getKey(); }
    public function getJson(string $path): TestResponse
    {
        $response = $path === '/me' ? new JsonResponse(Account::findOrFail($this->id)->toArray()) : new JsonResponse([],404);
        return TestResponse::fromBaseResponse($response);
    }
};
