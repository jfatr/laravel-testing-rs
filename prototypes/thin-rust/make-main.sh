#!/usr/bin/env bash
# Writes tests/suite/main.rs with a module for each file beside it.
cd "$(dirname "$0")/tests/suite"
{
    echo 'mod client { pub use bridge_client::*; }'
    for file in *.rs; do [[ $file = main.rs ]] || echo "mod ${file%.rs};"; done
} > main.new && mv main.new main.rs
