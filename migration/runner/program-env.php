<?php
declare(strict_types=1);

// What a program that a test starts finds in its environment, as JSON on the last line: what Symfony's Process reads it
// from, once Laravel has loaded the file of the tests. From the application root, with the environment of the suite.
$root = getcwd();
require "$root/vendor/autoload.php";
$app = require "$root/bootstrap/app.php";
// Its programs would have the database of the cached configuration, whatever the environment says.
if ($app->configurationIsCached()) exit(1);
(new Illuminate\Foundation\Bootstrap\LoadEnvironmentVariables)->bootstrap($app);
$texts = static fn(array $all): object => (object)array_map(strval(...),array_filter($all,is_scalar(...)));
echo "\n",json_encode(['env'=>$texts($_ENV),'process'=>$texts(getenv()),'server'=>array_map(strval(...),array_keys($_SERVER))],JSON_THROW_ON_ERROR),"\n";
