# Synthetic suite benchmark

Use two disposable Laravel skeletons on one local PostgreSQL server. The generator
writes 100 application tables, 300 Eloquent models with factories, a matching
Rust HTTP application, and 400 Pest files with eight cases each. Every case
asserts that it starts with an empty table, creates rows through its model's
factory, checks the HTTP response, and verifies the stored rows. One to four
additional rows vary the cost of the cases. The default Laravel tables and user
model are also present.

For each of two directories, such as `base` and `change`, install a Laravel
skeleton and its test dependencies. Use the same `composer.lock` for both
variants. The PostgreSQL user `suite` must be able to create and drop databases
on this disposable server. Use the same build profile for both runner binaries.

```bash
composer create-project laravel/laravel:^13 base/app --no-interaction
cd base/app
composer remove --dev phpunit/phpunit --no-interaction
composer config allow-plugins.pestphp/pest-plugin true
composer require --dev laravel/octane:^2 nikic/php-parser:^5 \
  pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 -W --no-interaction
cd ../..
mkdir change
cp -a base/app change/app
python3 /path/to/ci/suite-bench/generate.py base --port 55434 --database base_testing
python3 /path/to/ci/suite-bench/generate.py change --port 55434 --database change_testing
```

Create `base_testing` and `change_testing` and run `php artisan migrate
--env=testing --force` in each application before measuring model generation.
Use `suite` as database user and set the port to match the server.

```bash
python3 /path/to/ci/suite-bench/measure.py \
  --variant base /path/to/base/cargo-laravel-test /path/to/base/repo \
  --variant change /path/to/change/cargo-laravel-test /path/to/change/repo \
  --logs results --repeats 3
```

Each turn reverses the order of the variants. Measurements include wall time,
user and system CPU time, and GNU time's maximum RSS for a process in the job.
That RSS is distinct from aggregate memory across workers. The script keeps
logs and raw samples and prints medians. It makes an untimed warmup for each
runtime mode. Pass `--already-warm` when both variants have completed a warmup. Standalone translation clears its translator cache, then
translates again after a one-file edit. It also times a selected translation.
Factory and model generation use a new output directory per turn, then
regenerate into it after changing a factory default or a model's hidden columns.
Pass `--source-app` with one fixture's application directory to compare the
standalone PHP scripts on the same files. Use a new log directory
for each invocation.

A successful process exit and the expected case count are both required.
The data run's logs show how many factories and database assertions used Rust.

To reuse compiled Rust dependencies and generated crates, give both variants the
same work directory and give the binary files different names. The script runs
an untimed warmup after each switch so that each measured run sees its own
prepared state through the normal runner commands.

When overriding Cargo’s build directory, give each generated workspace its own
build directory. The native suite and the repository fixtures use some of the
same crate names for contents generated from different applications.
