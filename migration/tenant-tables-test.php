<?php
declare(strict_types=1);

/** SQL loses the schema of the tenant that wrote it, and nothing that only looks like one. */
function config(string $name): mixed
{
    $connection = ['driver'=>'pgsql','database'=>'one'];
    $found = ['database'=>['default'=>'pgsql','connections'=>['pgsql'=>['search_path'=>'public']+$connection]]];
    foreach (explode('.', $name) as $part) $found = $found[$part] ?? null;
    return $found;
}
require __DIR__.'/tenant-tables.php';

TenantTables::before();
foreach ([
    'select * from "tenant_a"."files" where "tenant_a"."files"."id" = 1'=>'select * from "files" where "files"."id" = 1',
    'select "public"."users"."id" from "public"."users"'=>'select "public"."users"."id" from "public"."users"',
    'select "files"."id" from "files" inner join "folders" on "folders"."id" = "files"."folder_id"'=>null,
    'select "id" from "files" inner join (select max("id") as "top", "of" from "tenant_a"."files") as "latest" on "latest"."top" = "files"."id"'=>
        'select "id" from "files" inner join (select max("id") as "top", "of" from "files") as "latest" on "latest"."top" = "files"."id"',
    'select "red"."users"."id" from "red"."users" inner join (select max("red"."users"."id") as "id_aggregate" from "red"."users") as "newest" on "newest"."id_aggregate" = "red"."users"."id" where "public"."plans"."id" = ?'=>
        'select "users"."id" from "users" inner join (select max("users"."id") as "id_aggregate" from "users") as "newest" on "newest"."id_aggregate" = "users"."id" where "public"."plans"."id" = ?',
] as $sql=>$expected) {
    if (($got = TenantTables::sql($sql)) !== ($expected ?? $sql)) throw new RuntimeException("$sql gave $got");
}
