Status: in progress

# What the translated tests cost to compile

This report is not finished. The question: can the translated tests compile far faster, with less disk, RAM and CPU?
Could they be in Blood? The prototypes are in `prototypes/`.

First findings, measured on Linux x64 with 4 cores:

- The runtime can move to a crate of its own without a change to the text of a test. The 20 browser fixtures then
  compile as modules of one program, and the same tests pass and fail as in Pest.
- `cargo laravel-test suite` already does this for the Unit and Feature tests: one `unit_runtime` crate, and one
  program for about 16 batches. The browser output does not.
