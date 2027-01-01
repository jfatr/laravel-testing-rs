<?php
// Creates the tables of the fixture, empty: the central ones, those of the schema `billing` and those of two tenants.
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\{DB, Schema};

require __DIR__.'/vendor/autoload.php';
(require __DIR__.'/bootstrap/app.php')->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
$driver = DB::connection()->getDriverName();
$central = Schema::connection('central');
if ($driver==='pgsql') foreach (['public','billing','tenant_a','tenant_b'] as $schema) DB::statement("drop schema if exists $schema cascade") && DB::statement("create schema $schema");
elseif ($driver!=='sqlite') foreach ([env('DB_DATABASE'),'billing',env('DB_TENANT')] as $schema) DB::statement("drop database if exists $schema") && DB::statement("create database $schema");
DB::purge('central');
DB::purge('tenant');

$central = Schema::connection('central');
$central->create('users', static function (Blueprint $table): void {
    $table->id();
    $table->string('name');
    $table->string('email')->unique();
    $table->string('password');
    $table->string('tier');
    $table->boolean('active')->default(true);
    $table->json('settings')->nullable();
    $table->timestamps();
});
$central->create('invoices', static function (Blueprint $table): void {
    $table->id();
    $table->foreignId('user_id');
    $table->string('reference');
    $table->timestamps();
});
$central->create('billing.invoices', static function (Blueprint $table): void {
    $table->id();
    $table->foreignId('user_id');
    $table->string('number');
    $table->decimal('total', 10, 2);
    $table->boolean('settled')->default(false);
    $table->timestamps();
});
$central->create('comments', static function (Blueprint $table): void {
    $table->id();
    $table->string('commentable_type');
    $table->unsignedBigInteger('commentable_id');
    $table->string('body');
    $table->timestamps();
});
$central->create('reactions', static function (Blueprint $table): void {
    $table->id();
    $table->smallInteger('subject_type');
    $table->unsignedBigInteger('subject_id');
    $table->string('kind');
    $table->timestamps();
});
$central->create('parcels', static function (Blueprint $table): void {
    $table->id();
    $table->integer('weight');
    $table->string('code');
    $table->timestamps();
});
$central->create('posts', static function (Blueprint $table): void {
    $table->id();
    $table->foreignId('author_id');
    $table->string('title');
    $table->timestamps();
});
$central->create('seats', static function (Blueprint $table): void {
    $table->integer('flight');
    $table->string('place');
    $table->string('passenger')->nullable();
    $table->primary(['flight','place']);
});
$central->create('memberships', static function (Blueprint $table): void {
    $table->foreignId('user_id');
    $table->string('team');
    $table->string('level');
    $table->unique(['user_id','team']);
});
$central->create('personal_access_tokens', static function (Blueprint $table): void {
    $table->id();
    $table->morphs('tokenable');
    $table->text('name');
    $table->string('token', 64)->unique();
    $table->text('abilities')->nullable();
    $table->timestamp('last_used_at')->nullable();
    $table->timestamp('expires_at')->nullable();
    $table->timestamps();
});
$central->create('orders', static function (Blueprint $table): void {
    $table->id();
    $table->foreignId('user_id');
    $table->foreignId('parent_id')->nullable();
    $table->string('code');
    $table->string('state');
    $table->integer('total_lines')->default(0);
    $table->timestamps();
    $table->softDeletes();
});
$central->create('order_lines', static function (Blueprint $table): void {
    $table->id();
    $table->foreignId('order_id');
    $table->string('note');
    $table->timestamps();
});
$central->create('tags', static function (Blueprint $table): void {
    $table->id();
    $table->string('name');
    $table->integer('used')->default(0);
    $table->timestamps();
});
$central->create('listings', static function (Blueprint $table): void {
    $table->id();
    $table->integer('price');
    $table->string('currency');
    $table->json('title');
    $table->string('code');
    $table->json('shape')->nullable();
    $table->text('secret')->nullable();
    $table->json('tiers')->nullable();
    $table->timestamps();
});
$central->create('tickets', static function (Blueprint $table): void {
    $table->id();
    $table->string('title');
    $table->string('slug');
    $table->string('code');
    $table->string('code_hash');
    $table->string('tier');
    $table->integer('hits');
    $table->string('closed_by')->nullable();
    $table->string('order_ref')->nullable();
    $table->timestamps();
});
$central->create('bookings', static function (Blueprint $table): void {
    $table->id();
    $table->foreignId('user_id');
    $table->decimal('price', 10, 2);
    $table->integer('quantity');
    $table->decimal('total', 10, 2);
    $table->string('kind');
    $table->string('code')->unique();
    $table->string('color');
    $table->date('day');
    $table->timestamps();
});
$central->create('order_tag', static function (Blueprint $table): void {
    $table->foreignId('order_id');
    $table->foreignId('tag_id');
    $table->integer('rank')->default(5);
});
$central->create('trails', static function (Blueprint $table): void {
    $table->id();
    $table->string('event');
    $table->string('about');
    $table->unsignedBigInteger('order_id');
});
// Those of app/Models/Edge.
foreach ([
    'baskets'=>['name'=>'string','created_at'=>'timestamp?','updated_at'=>'timestamp?'],
    'eggs'=>['basket_id'=>'bigInteger','note'=>'string'],
    'vaults'=>['locked'=>'bigInteger','deleted_at'=>'timestamp?'],
    'safes'=>['locked'=>'bigInteger'],
    'marks'=>['name'=>'string'],
    'mark_plot'=>['mark_id'=>'bigInteger','plot_id'=>'bigInteger'],
    'clubs'=>['name'=>'string'],
    'people'=>['name'=>'string'],
    'club_person'=>['club_id'=>'bigInteger','person_id'=>'bigInteger','ended_at'=>'timestamp?'],
    'doors'=>['label'=>'string','locked'=>'bigInteger'],
    'knobs'=>['name'=>'string'],
    'stones'=>['name'=>'string','deleted_at'=>'timestamp?'],
    'leaves'=>['hits'=>'bigInteger'],
    'twigs'=>['hits'=>'bigInteger'],
    'shelves'=>['title'=>'string'],
    'books'=>['shelf_id'=>'bigInteger','title'=>'string'],
    'pens'=>['hits'=>'bigInteger'],
    'journals'=>['text'=>'string'],
    'papers'=>['title'=>'string','deleted_at'=>'text?'],
    'memos'=>['text'=>'string'],
    'pages'=>['basket_id'=>'bigInteger','created_at'=>'timestamp?','updated_at'=>'timestamp?'],
    'coins'=>['name'=>'string','uid'=>'uuid?'],
    'pas'=>['name'=>'string'],
    'kids'=>['pa_id'=>'bigInteger','keep'=>'bigInteger'],
    'rocks'=>['name'=>'string'],
    'nears'=>['name'=>'string','deleted_at'=>'timestamp?'],
    'slugged'=>['slug'=>'string'],
    'hits'=>['hits'=>'bigInteger'],
    'pets'=>['kind'=>'string','label'=>'string','slip_id'=>'bigInteger?'],
    'seams'=>['label'=>'string?','kind'=>'string?','born'=>'timestamp?'],
    'renamed'=>['refresh'=>'string'],
    'owners'=>['kind'=>'string','pet_id'=>'bigInteger','second_id'=>'bigInteger','shape'=>'string','label'=>'string?'],
    'slips'=>['name'=>'string','secret'=>'string?'],
    'probes'=>['name'=>'string?','code'=>'string?','copy'=>'string?','label'=>'string?','price_text'=>'string?','size'=>'bigInteger?','total'=>'double?','rate'=>'double','active'=>'boolean?'],
    'dated'=>['name'=>'string','due_on'=>'timestamp?','seen_on'=>'timestamp?','due_copy'=>'timestamp?','seen_copy'=>'timestamp?','published_at'=>'timestamp?','created_at'=>'timestamp?'],
    'clocks'=>['name'=>'string','text'=>'string','parsed_at'=>'timestamp?','utc_at'=>'timestamp?','utc_clock'=>'string?'],
    'ticks'=>['name'=>'string','starts_at'=>'timestamp?','seen_at'=>'timestamp?'],
    'shapes'=>['name'=>'string?','state'=>'string?','label'=>'string?','shape'=>'json?','nested'=>'json?'],
    'thirds'=>['name'=>'string?','code'=>'string?','copy'=>'string?','uid'=>'string?','size'=>'bigInteger?','deleted_at'=>'timestamp?'],
] as $name=>$columns) $central->create($name, static function (Blueprint $table) use ($columns): void {
    $table->id();
    foreach ($columns as $column=>$type) $table->addColumn(rtrim($type, '?'), $column, $type==='string' || $type==='string?' ? ['length'=>255] : [])->nullable(str_ends_with($type, '?'))->default($column==='rate' ? 0 : null);
});
$central->create('pairings', static function (Blueprint $table): void { $table->unsignedBigInteger('third_id'); $table->unsignedBigInteger('trail_id'); $table->unique(['third_id','trail_id']); });
$central->create('tag_tick', static function (Blueprint $table): void { $table->unsignedBigInteger('tick_id'); $table->unsignedBigInteger('tag_id'); $table->timestamps(); });
// Those that are on both connections: a row goes where the one that asks for it is.
$strays = static function (Illuminate\Database\Schema\Builder $schema): void {
    $schema->create('plots', static function (Blueprint $table): void { $table->id(); $table->unsignedBigInteger('site_id')->nullable(); $table->string('name'); $table->softDeletes(); });
    foreach (['plants','shoots'] as $name) $schema->create($name, static function (Blueprint $table): void { $table->id(); $table->unsignedBigInteger('plot_id'); $table->string('name'); });
    $schema->create('plant_plot', static function (Blueprint $table): void { $table->id(); $table->unsignedBigInteger('plant_id'); $table->unsignedBigInteger('plot_id'); });
};
$strays($central);
foreach ($driver==='pgsql' ? ['tenant_a','tenant_b'] : [null] as $schema) {
    if ($schema) { config(['database.connections.tenant.search_path'=>$schema]); DB::purge('tenant'); }
    $tenant = Schema::connection('tenant');
    $tenant->create('users', static function (Blueprint $table): void {
        $table->id();
        $table->string('nick');
        $table->timestamps();
    });
    $strays($tenant);
    // And these only for a row whose connection is chosen as it runs.
    $tenant->create('baskets', static function (Blueprint $table): void { $table->id(); $table->string('name'); $table->timestamps(); });
    $tenant->create('eggs', static function (Blueprint $table): void { $table->id(); $table->unsignedBigInteger('basket_id'); $table->string('note'); });
    $tenant->create('nears', static function (Blueprint $table): void { $table->id(); $table->string('name'); $table->softDeletes(); });
    $tenant->create('sites', static function (Blueprint $table): void { $table->id(); $table->string('name'); });
    $tenant->create('projects', static function (Blueprint $table): void {
        $table->id();
        $table->foreignId('owner_id');
        $table->string('title');
        $table->timestamps();
    });
}
