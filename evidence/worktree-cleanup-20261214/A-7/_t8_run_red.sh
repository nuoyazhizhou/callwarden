#!/bin/bash
# T8 红轮：短路 work_next 派工过滤（破坏 check item 1/2 的目标逻辑）
cd /c/git_work/callwarden-worker/runs/preq-t6-integration/rust_ext || exit 9
export PATH="$HOME/.cargo/bin:/c/Program Files/Microsoft Visual Studio/2022/Community/VC/Tools/MSVC/14.44.35207/bin/Hostx64/x64:/c/Program Files/Git/cmd:/c/Program Files/Git/mingw64/bin:/c/Windows/System32:/c/Windows:/c/Python314"
export CARGO_TARGET_DIR=../cw_t11_target
cargo test --lib -- work_next > /c/git_work/callwarden-worker/runs/preq-t6-integration/.t8_red_test.log 2>&1
echo "CARGO_RC=$?" >> /c/git_work/callwarden-worker/runs/preq-t6-integration/.t8_red_test.log
echo DONE
