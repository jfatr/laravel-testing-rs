<?php

use Illuminate\Database\QueryException;
use Illuminate\Support\Facades\DB;

it('runs SQL of its own with its values', function () {
    DB::unprepared('create temporary table notes_of_the_test (id integer primary key, name text, open boolean, amount integer); create index on notes_of_the_test (name)');

    expect(DB::insert('insert into notes_of_the_test (id, name, open, amount) values (?, ?, ?, ?)', [1, 'why?', true, null]))->toBeTrue()
        ->and(DB::statement('insert into notes_of_the_test (id, name, open, amount) values (:id, :name, :open, :amount)', ['id' => 2, 'name' => 'b', 'open' => false, 'amount' => 7]))->toBeTrue()
        ->and(DB::update('update notes_of_the_test set amount = ? where id = ?', [5, 1]))->toBe(1)
        ->and(DB::selectOne('select id, name, open, amount from notes_of_the_test where id = ? and open = ?', [1, true]))->toEqual((object) ['id' => 1, 'name' => 'why?', 'open' => true, 'amount' => 5])
        ->and(DB::selectOne('select id from notes_of_the_test where id = ?', [9]))->toBeNull()
        ->and(DB::scalar('select count(*) from notes_of_the_test where amount is not distinct from ?::integer', [null]))->toBe(0)
        ->and(DB::select("select id from notes_of_the_test where open = ? and name <> '?'", [false]))->toHaveCount(1)
        ->and(DB::connection()->affectingStatement('delete from notes_of_the_test where id in (?, ?)', [1, 2]))->toBe(2);
});

it('gets the values of a query as PDO gives them', function () {
    expect(DB::scalar('select 1.50::numeric'))->toBe('1.50')
        ->and(DB::scalar('select sum(n) from (values (2::bigint), (3)) as t(n)'))->toBe('5')
        ->and(DB::scalar("select timestamp '2026-02-03 04:05:06'"))->toBe('2026-02-03 04:05:06')
        ->and(DB::scalar("select date '2026-02-03'"))->toBe('2026-02-03')
        ->and(DB::scalar("select '{\"a\": 1}'::jsonb"))->toBe('{"a": 1}')
        ->and(DB::selectOne("select 7 as whole, 2::numeric as exact, '[1]'::json as list, null::numeric as nothing"))->toEqual((object) ['whole' => 7, 'exact' => '2', 'list' => '[1]', 'nothing' => null]);
});

it('gets the exception of a statement that the server refuses', function () {
    DB::statement('select * from no_table_of_the_test where id = ?', [1]);
})->throws(QueryException::class);

it('gives a connection the events of the application again', function () {
    DB::connection()->setEventDispatcher(app('events'));
    DB::statement("select set_config('lock_timeout', ?, false)", ['500ms']);

    expect(DB::scalar("select current_setting('lock_timeout')"))->toBe('500ms');
});
