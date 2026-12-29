<?php
// A central connection, whose application also reads the schema `billing`, and the connection of
// the tenants, which has a schema (or a database, or a file) of its own for each one.
$driver = env('FIXTURE_DRIVER', 'pgsql');
$server = ['driver'=>$driver,'host'=>env('DB_HOST', '127.0.0.1'),'port'=>env('DB_PORT'),'username'=>env('DB_USERNAME'),'password'=>env('DB_PASSWORD', ''),'database'=>env('DB_DATABASE'),'prefix'=>''];
return [
    'default'=>'central',
    'connections'=>[
        'central'=>$server+['search_path'=>'public'],
        // Another name of the same one, which is also a word of the constants that connections.rs has.
        'named'=>$server+['search_path'=>'public'],
        'tenant'=>($driver==='pgsql' ? [] : ['database'=>env('DB_TENANT')])+$server+['search_path'=>'tenant_a'],
    ],
    'migrations'=>['table'=>'migrations'],
];
