#!/usr/bin/env bash
# measure-languages.sh HOST_FOLDER: the same 120 files of 8 cases in Blood, in Rust over the same socket, and as JSON.
# HOST_FOLDER has bridge-host, interpret and libbridge_host.so. WORK is a folder for the output, LOG gets the measurements.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); measure=("$here/../shared-runtime/measure.py" "$LOG"); host=$(realpath "$1"); files=${FILES:-120}
work=$WORK/languages; rm -rf "$work"; mkdir -p "$work"
export CARGO_TERM_COLOR=never BLOOD_CACHE_DIR=$work/cache
runs() { for run in 1 2 3; do "$@"; done; }
size() { echo "{\"label\": \"$1 disk\", \"mb\": $(du -sm "$2" | cut -f1)}" >> "$LOG"; }
change() { sed -i "0,/Alice 0 0[ x0-9]*2\"/s//Alice 0 0 x$RANDOM 2\"/" "$1"; }

# Blood. Its test command compiles and runs in one step. Without the host's library no test program starts, so
# this is the cost of compiling and linking.
for bridge in in-process socket; do
    dir=$work/blood-$bridge; mkdir -p "$dir"
    cp "$here"/blood/{bridge,value,package}.blood "$dir"
    mkdir -p "$dir/vendor/lib"; cp "$host/libbridge_host.so" "$dir/vendor/lib/"
    python3 "$here/make-tests.py" "blood-$bridge" "$dir" "$files"
    cd "$dir"
    clean() { rm -rf "$BLOOD_CACHE_DIR"; python3 "${measure[@]}" "blood-$bridge compile clean" -- blood test > out.log 2>&1; }
    changed() { sed -i "0,/Alice 0 0[^\"]*2\"/s//Alice 0 0 x$RANDOM 2\"/" suite_0_tests.blood; python3 "${measure[@]}" "blood-$bridge compile change" -- blood test 'bridge.file 0 case 0' > out.log 2>&1; }
    check() { sed -i "0,/Alice 0 0[^\"]*2\"/s//Alice 0 0 x$RANDOM 2\"/" suite_0_tests.blood; python3 "${measure[@]}" "blood-$bridge check change" -- blood check > out.log 2>&1; }
    runs clean; size "blood-$bridge" "$BLOOD_CACHE_DIR"; runs changed; runs check
done

# Rust over the same socket: one program that links the standard library only.
cp -R "$here/../thin-rust" "$work/thin"; cd "$work/thin"
mkdir -p "$work/migration/unit"; sed -i "s|\"../../../migration|\"$here/../../migration|" src/lib.rs
rm -f tests/suite/*.rs; python3 "$here/make-tests.py" rust tests/suite "$files"; ./make-main.sh
for settings in "dev" "debug0"; do
    export CARGO_TARGET_DIR=$work/target-thin; [[ $settings = dev ]] || export CARGO_PROFILE_DEV_DEBUG=0
    clean() { rm -rf "$CARGO_TARGET_DIR"; python3 "${measure[@]}" "thin-rust-$settings compile clean" -- cargo test --no-run > out.log 2>&1; }
    changed() { sed -i "0,/Alice 0 0[^\"]*2\"/s//Alice 0 0 x$RANDOM 2\"/" tests/suite/suite_0.rs; python3 "${measure[@]}" "thin-rust-$settings compile change" -- cargo test --no-run > out.log 2>&1; }
    check() { sed -i "0,/Alice 0 0[^\"]*2\"/s//Alice 0 0 x$RANDOM 2\"/" tests/suite/suite_0.rs; python3 "${measure[@]}" "thin-rust-$settings check change" -- cargo check --tests > out.log 2>&1; }
    runs clean; size "thin-rust-$settings" "$CARGO_TARGET_DIR"; runs changed; runs check
done
