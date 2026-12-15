#!/bin/bash
# T11 capture_diff 单测日志落盘脚本
cd /c/git_work/callwarden-worker/runs/preq-t6-integration/rust_ext || exit 9
export PATH="$HOME/.cargo/bin:/c/Program Files/Microsoft Visual Studio/2022/Community/VC/Tools/MSVC/14.44.35207/bin/Hostx64/x64:/c/Windows/System32:/c/Windows:/c/Python314"
export CARGO_TARGET_DIR=../cw_t11_target
cargo test --lib -- capture_diff_dry_run_is_read_only_and_apply_is_atomic > /c/git_work/callwarden-worker/runs/preq-t6-integration/.t11_capture_diff_single.log 2>&1
echo "CARGO_RC=$?" >> /c/git_work/callwarden-worker/runs/preq-t6-integration/.t11_capture_diff_single.log
tail -45 /c/git_work/callwarden-worker/runs/preq-t6-integration/.t11_capture_diff_single.log
