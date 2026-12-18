#!/bin/sh
# Builds the fuzz targets with libFuzzer's coverage instrumentation on stable Rust (no sanitizers are
# needed for safe code; overflow checks and debug assertions are on). Binaries in
# target/x86_64-unknown-linux-gnu/release/fuzz_* (--target keeps the instrumentation out of build scripts).
#     bench/security/rust/build.sh && python3 bench/security/run.py rust bench/security/rust/target/x86_64-unknown-linux-gnu/release
set -e
cd "$(dirname "$0")"
RUSTFLAGS="-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=4 \
-Cllvm-args=-sanitizer-coverage-inline-8bit-counters -Cllvm-args=-sanitizer-coverage-pc-table \
-Cllvm-args=-sanitizer-coverage-trace-compares --cfg fuzzing" cargo build --release --bins --target x86_64-unknown-linux-gnu
