"""Generate an isolated Laravel reader benchmark. Pass a Composer autoloader
with laravel/framework, fakerphp/faker and nikic/php-parser, then a new directory.
"""
from pathlib import Path
import json
import sqlite3
import sys

autoload = Path(sys.argv[1]).resolve(strict=True)
root = Path(sys.argv[2]).absolute()
root.mkdir()
small = '--small' in sys.argv
models, factories, enums, seeders, tests = (3, 2, 1, 1, 6) if small else (870, 286, 185, 540, 5100)


def write(name, source):
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text('<?php\n' + source + '\n')


(root / 'bootstrap/cache').mkdir(parents=True)
(root / 'storage/logs').mkdir(parents=True)
write('vendor/autoload.php', r'''$loader = require %s;
foreach (['App\\' => 'app', 'Database\\Factories\\' => 'database/factories',
          'Database\\Seeders\\' => 'database/seeders'] as $name => $folder)
    $loader->addPsr4($name, dirname(__DIR__)."/$folder", true);
return $loader;''' % json.dumps(str(autoload)))
write('bootstrap/app.php', r'''return Illuminate\Foundation\Application::configure(basePath: dirname(__DIR__))
    ->withExceptions()->withMiddleware()->create();''')
write('config/database.php', '''return ['default'=>'sqlite', 'connections'=>['sqlite'=>[
    'driver'=>'sqlite', 'database'=>dirname(__DIR__).'/data.sqlite', 'prefix'=>'']]];''')
(root / 'composer.json').write_text(json.dumps({'autoload': {'psr-4': {
    'App\\': 'app/', 'Database\\Factories\\': 'database/factories/'}}}))
db = sqlite3.connect(root / 'data.sqlite')
for i in range(enums):
    cases = ''.join(f'    case Stage{k} = {k};\n' for k in range(20))
    write(f'app/Phase{i}.php', f'''namespace App;
enum Phase{i}: int
{{
{cases}    public function open(): bool {{ return $this->value < 10; }}
}}''')
for i in range(models):
    db.execute(f'''CREATE TABLE items_{i} (id INTEGER PRIMARY KEY, parent_id INTEGER,
        title TEXT, slug TEXT, phase INTEGER, created_at DATETIME, updated_at DATETIME)''')
    write(f'app/Models/Item{i}.php', rf'''namespace App\Models;
use App\Phase{i % enums};
use Illuminate\Database\Eloquent\Relations\BelongsTo;
class Item{i} extends \Illuminate\Database\Eloquent\Model
{{
    use \Illuminate\Database\Eloquent\Factories\HasFactory;
    protected $table = 'items_{i}';
    protected $guarded = [];
    protected $casts = ['phase' => Phase{i % enums}::class];
    protected static function booted(): void {{ static::observe(\App\Observers\ItemObserver::class); }}
    public function parentItem(): BelongsTo {{ return $this->belongsTo(Item{i // 2}::class, 'parent_id'); }}
    public function getLabelAttribute(): string {{ return strtoupper($this->title); }}
    public function scopePublished($query) {{ return $query->where('phase', '>', 9); }}
    public function isOpen(): bool {{ return $this->phase->open(); }}
}}''')
write('app/Observers/ItemObserver.php', r'''namespace App\Observers;
class ItemObserver
{
    public function creating($item): void { $item->slug = strtolower($item->title); }
}''')
for i in range(factories):
    write(f'database/factories/Item{i}Factory.php', rf'''namespace Database\Factories;
use App\Models\Item{i};
use App\Phase{i % enums};
class Item{i}Factory extends \Illuminate\Database\Eloquent\Factories\Factory
{{
    protected $model = Item{i}::class;
    public function definition(): array {{
        return ['title' => fake()->sentence(), 'phase' => Phase{i % enums}::Stage1,
            'slug' => fn(array $attributes) => strtolower($attributes['title'])];
    }}
    public function closed(): static {{ return $this->state(fn() => ['phase' => Phase{i % enums}::Stage15]); }}
    public function childOf(int $id): static {{ return $this->state(fn() => ['parent_id' => $id]); }}
}}''')
write('database/seeders/SeedsRegions.php', r'''namespace Database\Seeders;
trait SeedsRegions
{
    protected function label(): string { return 'region'; }
}''')
for i in range(1 if small else 120):
    write(f'app/Jobs/Publish{i}.php', rf'''namespace App\Jobs;
class Publish{i} implements \Illuminate\Contracts\Queue\ShouldQueue
{{
    use \Illuminate\Bus\Batchable;
    public function __construct(public int $id) {{}}
    public function handle(): void {{ \App\Models\Item{i}::findOrFail($this->id)->save(); }}
}}''')
    write(f'app/Actions/PublishRegion{i}.php', rf'''namespace App\Actions;
use Illuminate\Support\Facades\Bus;
use App\Jobs\Publish{i};
class PublishRegion{i}
{{
    public function run(int $id): void {{ Bus::batch([new Publish{i}($id)])->dispatch(); }}
}}''')
for i in range(seeders):
    rows = ''.join(f"            ['title' => 'Region {i}-{k}', 'phase' => {k % 20}],\n"
                   for k in range(4 if small else 200))
    write(f'database/seeders/Region{i}.php', rf'''namespace Database\Seeders;
use App\Models\Item{i % models};
class Region{i} extends \Illuminate\Database\Seeder
{{
    use SeedsRegions;
    public function run(): void {{
        Item{i % models}::insert([
{rows}        ]);
    }}
}}''')
for i in range(tests):
    n = i % factories
    cases = ''.join(rf'''
it('updates item {i} in region {k}', function () {{
    $this->seed(Region{i % seeders}::class);
    $parent = Item{n}::factory()->create();
    $item = Item{n}::factory()->childOf($parent->id)->closed()->create();
    expect(Item{n}::published()->where(column: 'id', value: $item->id)->exists())->toBeTrue();
    expect($item->parentItem->id)->toBe($parent->id);
    expect($item->isOpen())->toBeFalse();
    $this->assertDatabaseHas('items_{n}', ['id' => $item->id, 'phase' => 15]);
}});
''' for k in range(5))
    if i % 20 == 0:
        cases += rf'''class Example{i} {{
    public function first(): int {{ return \App\Phase{i % enums}::Stage1->value; }}
}}
'''
    write(f'tests/Feature/Region{i}Test.php', rf'''use App\Models\Item{n};
use Database\Seeders\Region{i % seeders};
{cases}''')
