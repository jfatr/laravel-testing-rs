#!/usr/bin/env bash
# The answers of PhpSpreadsheet, FastExcel and OpenSpout to the steps beside this file, for a folder whose vendor has
# them: bash tests/spreadsheets/steps/run.sh ../application
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
php -r '
require $argv[1]."/vendor/autoload.php";
$here = $argv[2];
$dir = sys_get_temp_dir()."/steps_".getmypid();
mkdir($dir);
foreach (["cells", "saved", "fast", "csv", "formulas", "spout", "more"] as $step) {
    $answer = (static fn (string $dir, string $book) => include "$here/$step.php")($dir, dirname($here)."/book.xlsx");
    file_put_contents("$here/$step.json", $answer."\n");
}
array_map(unlink(...), glob("$dir/*"));
rmdir($dir);
' "$1" "$here"
