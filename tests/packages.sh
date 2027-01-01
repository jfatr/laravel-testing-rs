#!/usr/bin/env bash
# Writes again the answers of PHP's packages to the steps beside them, which the evaluator's tests compare with its own.
# For a folder whose vendor has FPDF, FPDI and Opis's JSON Schema: bash tests/packages.sh ../application
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
for of in pdfs schemas; do
  php -r 'require $argv[1]."/vendor/autoload.php"; file_put_contents($argv[2].".json", (include $argv[2].".php")."\n");' "$1" "$here/$of/steps"
done
bash "$here/spreadsheets/steps/run.sh" "$1"
