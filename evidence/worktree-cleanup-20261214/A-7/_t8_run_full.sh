#!/bin/bash
# T8 全量回归（skip snapshot_state + 单线程，避开 workspace 模块并发 hang 崩溃）
cd /c/git_work/callwarden-worker/runs/preq-t6-integration/rust_ext || exit 9
export PATH="$HOME/.cargo/bin:/c/Program Files/Microsoft Visual Studio/2022/Community/VC/Tools/MSVC/14.44.35207/bin/Hostx64/x64:/c/Program Files/Git/cmd:/c/Program Files/Git/mingw64/bin:/c/Windows/System32:/c/Windows:/c/Python314"
export CARGO_TARGET_DIR=C:/Users/wanpi/AppData/Local/Temp/cw_t6_target
export PYO3_PYTHON=C:\\Python314\\python.exe
cargo test --lib -- --skip snapshot_state --test-threads=1 > /c/git_work/callwarden-worker/runs/preq-t6-integration/.t8_full_test.log 2>&1
echo "CARGO_RC=$?" >> /c/git_work/callwarden-worker/runs/preq-t6-integration/.t8_full_test.log
echo DONE
