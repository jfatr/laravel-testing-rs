#!/usr/bin/env bash
# Installs a new Laravel project with the packages that a check needs, without its example tests, and resolves them once.
#   migration/skeleton.sh NEW_FOLDER [package:version ...] -- [development package:version ...]
# LARAVEL_TEST_SKELETONS=folder keeps each set of packages there, so that the checks of one run share the installation.
# Each one gets a copy of its own. Nothing renews that folder: who names it deletes it.
set -euo pipefail
app=${1:?Supply the folder of the new project}
shift
packages=()
while [[ $# -gt 0 && $1 != -- ]]; do packages+=("$1"); shift; done
[[ $# -eq 0 ]] || shift
test ! -e "$app"

install() (
    set -e
    composer create-project laravel/laravel:^13 "$1" --no-install --no-scripts --no-interaction --prefer-dist --quiet
    cd "$1"
    shift
    rm -rf tests/Unit/* tests/Feature/*
    composer remove --dev phpunit/phpunit --no-update --no-interaction --quiet
    composer config allow-plugins.pestphp/pest-plugin true
    if [[ ${#packages[@]} -gt 0 ]]; then composer require "${packages[@]}" --no-update --no-interaction --quiet; fi
    if [[ $# -gt 0 ]]; then composer require --dev "$@" --no-update --no-interaction --quiet; fi
    # What create-project runs before it installs and at its end.
    composer run-script post-root-package-install --no-interaction --quiet
    composer update --prefer-dist --no-interaction --quiet
    composer run-script post-create-project-cmd --no-interaction --quiet
)

if [[ -z "${LARAVEL_TEST_SKELETONS:-}" ]]; then install "$app" "$@"; exit; fi
mkdir -p "$LARAVEL_TEST_SKELETONS"
kept=$(cd "$LARAVEL_TEST_SKELETONS" && pwd)/$(php -r 'echo substr(hash("sha256",PHP_VERSION.json_encode(array_slice($argv,1))),0,16);' -- ${packages[@]+"${packages[@]}"} -- "$@")
if [[ ! -d $kept ]]; then
    new=$(mktemp -d "$LARAVEL_TEST_SKELETONS/newXXXXXX")
    trap 'rm -rf -- "$new"' EXIT
    install "$new/app" "$@"
    # Another check may have been first.
    [[ -d $kept ]] || php -r 'exit((int)!@rename($argv[1],$argv[2]));' "$new/app" "$kept" || test -d "$kept"
fi
cp -a "$kept" "$app"
