#!/bin/bash
# T11 snapshot_state 定向诊断
cd /c/git_work/callwarden-worker/runs/preq-t6-integration/rust_ext || exit 9
export PATH="$HOME/.cargo/bin:/c/Program Files/Microsoft Visual Studio/2022/Community/VC/Tools/MSVC/14.44.35207/bin/Hostx64/x64:/c/Program Files/Git/cmd:/c/Program Files/Git/mingw64/bin:/c/Windows/System32:/c/Windows:/c/Python314"
export CARGO_TARGET_DIR=../cw_t11_target
cargo test --lib -- snapshot_state > /c/git_work/callwarden-worker/runs/preq-t6-integration/.t11_snapshot_diag.log 2>&1
echo "CARGO_RC=$?" >> /c/git_work/callwarden-worker/runs/preq-t6-integration/.t11_snapshot_diag.log
echo DONE
