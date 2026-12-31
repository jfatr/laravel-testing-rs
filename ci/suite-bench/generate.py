#!/usr/bin/env python3
"""Populate a disposable Laravel skeleton and write its Rust port."""
import argparse
from pathlib import Path
import re
import shutil

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("work", type=Path, help="directory containing a disposable app/")
parser.add_argument("--files", type=int, default=400)
parser.add_argument("--port", type=int, required=True)
parser.add_argument("--database", default="synthetic_testing")
args = parser.parse_args()
if not re.fullmatch(r"[a-z][a-z0-9_]{0,20}_testing", args.database):
    parser.error("use a short, dedicated PostgreSQL database name ending in _testing")
if not 1 <= args.files <= 400:
    parser.error("generate between 1 and 400 test files")
root = args.work
app = root / "app"
if not (app / "vendor/autoload.php").is_file():
    parser.error("install the Laravel skeleton in work/app first")

def write(path, content):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content)

for folder in ("Unit", "Feature"):
    for path in (app / "tests" / folder).glob("ExampleTest.php"):
        path.unlink()
write(app / "tests/Pest.php", r"""<?php
uses(Tests\TestCase::class, Illuminate\Foundation\Testing\RefreshDatabase::class)->in('Feature');
""")
routes = []
tables = []
for table in range(100):
    name = f"records_{table:03}"
    tables.append(name)
    for variant in ["Entry", "Listing", "Archive"]:
        model = f"{variant}{table:03}"
        write(app / f"app/Models/{model}.php", fr"""<?php
namespace App\Models;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class {model} extends Model
{{
    use HasFactory;

    protected $table = '{name}';
    protected $fillable = ['label', 'score', 'enabled'];
    protected $casts = ['enabled' => 'boolean'];
}}
""")
        write(app / f"database/factories/{model}Factory.php", fr"""<?php
namespace Database\Factories;

use Illuminate\Database\Eloquent\Factories\Factory;

class {model}Factory extends Factory
{{
    public function definition(): array
    {{
        return ['label' => 'spare', 'score' => 3, 'enabled' => false];
    }}

    public function enabled(): static
    {{
        return $this->state(fn () => ['enabled' => true]);
    }}
}}
""")
    routes.append(f"Route::get('/api/records/{table:03}', fn () => ['count' => DB::table('{name}')->where('enabled', true)->count()]);")

write(app / "routes/web.php", r"""<?php
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Route;

""" + "\n".join(routes) + "\n")
write(app / "database/migrations/2026_01_01_000000_create_records.php", r"""<?php
use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        foreach (range(0, 99) as $index) {
            Schema::create(sprintf('records_%03d', $index), function (Blueprint $table) {
                $table->id();
                $table->string('label')->unique();
                $table->integer('score');
                $table->boolean('enabled');
                $table->timestamps();
                $table->index(['enabled', 'score']);
            });
        }
    }

    public function down(): void
    {
        foreach (range(0, 99) as $index) {
            Schema::dropIfExists(sprintf('records_%03d', $index));
        }
    }
};
""")
for file in range(args.files):
    table = file % 100
    name = tables[table]
    variant = ["Entry", "Listing", "Archive"][file // 100 % 3]
    model = f"{variant}{table:03}"
    cases = []
    for case in range(8):
        score = 10 + file + case
        extra = 1 + (file + case) % 4
        checks = "\n".join(
            f"    {model}::factory()->create(['label' => 'disabled-{index}']);"
            for index in range(extra)
        )
        cases.append(f"""it('serves record {file:03}-{case} with its own data', function () {{
    $this->assertDatabaseCount('{name}', 0);
    {model}::factory()->enabled()->create(['label' => 'shared-label', 'score' => {score}]);
{checks}
    $this->getJson('/api/records/{table:03}')->assertOk()->assertJsonPath('count', 1);
    $this->assertDatabaseHas('{name}', ['label' => 'shared-label', 'score' => {score}, 'enabled' => true]);
    $this->assertDatabaseMissing('{name}', ['label' => 'shared-label', 'score' => {score + 1}]);
    $this->assertDatabaseCount('{name}', {1 + extra});
}});""")
    write(app / f"tests/Feature/Records{file:03}Test.php",
          "<?php\n\n" + fr"use App\Models\{model};" + "\n\n" + "\n\n".join(cases) + "\n")

write(app / ".env.testing", f"""APP_ENV=testing
APP_KEY=base64:QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=
APP_DEBUG=true
DB_CONNECTION=pgsql
DB_HOST=127.0.0.1
DB_PORT={args.port}
DB_DATABASE={args.database}
DB_USERNAME=suite
DB_PASSWORD=
CACHE_STORE=array
SESSION_DRIVER=array
QUEUE_CONNECTION=sync
MAIL_MAILER=array
""")
shutil.copyfile(app / ".env.testing", app / ".env")
(root / "translated").mkdir(exist_ok=True)
config = f"""root = "app"
tests = "translated"
contexts = "translated/contexts.php"
database = "{args.database}"
workers = 4
codegen = "llvm"
memory = "1G"

[template]

[translate]
helpers = ["tests/Pest.php"]

[env]
DB_CONNECTION = "pgsql"
DB_HOST = "127.0.0.1"
DB_PORT = "{args.port}"
DB_USERNAME = "suite"
DB_PASSWORD = ""
CACHE_STORE = "array"
SESSION_DRIVER = "array"
QUEUE_CONNECTION = "sync"
MAIL_MAILER = "array"
BCRYPT_ROUNDS = "4"

[rust]
crate = "api"
tests = ["tests/Feature"]
"""
write(root / "laravel-testing.toml", config)
write(root / "data.toml", "rust_data = true\n" + config)

write(root / "api/Cargo.toml", """[package]
name = "synthetic-api"
version = "0.0.0"
edition = "2024"
publish = false

[lib]
name = "app"

[dependencies]
laravel-rust = { version = "0.7", default-features = false, features = ["database-postgres"] }
serde_json = "1"

[workspace]
""")
rust_routes = "\n".join(
    f'''            route.get("/records/{i:03}", || count_rows("{table}"));'''
    for i, table in enumerate(tables)
)
write(root / "api/src/lib.rs", """use laravel::foundation::{Application, ApplicationBuilder};
use laravel::prelude::Json;
use laravel::routing::Router;
use serde_json::{Value, json};

async fn count_rows(table: &'static str) -> laravel::Result<Json<Value>> {
    let count = laravel::db::table(table).filter(laravel::db::col("enabled").eq(true)).count().await?;
    Ok(Json(json!({"count": count})))
}

pub fn configure() -> ApplicationBuilder {
    Application::configure().with_routing(|routing, _| {
        routing.api(|route: &mut Router| {
""" + rust_routes + """
        });
    })
}

pub mod testing {
    use super::*;

    pub fn configure() -> ApplicationBuilder {
        super::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_envs([("CACHE_STORE", "memory"), ("SESSION_DRIVER", "memory")])
            .refresh_database()
    }
}
""")
