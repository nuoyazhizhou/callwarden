#!/bin/bash
# decompress 单测诊断（cw_t11_target）
cd /c/git_work/callwarden-worker/runs/preq-t6-integration/rust_ext || exit 9
export PATH="$HOME/.cargo/bin:/c/Program Files/Microsoft Visual Studio/2022/Community/VC/Tools/MSVC/14.44.35207/bin/Hostx64/x64:/c/Program Files/Git/cmd:/c/Program Files/Git/mingw64/bin:/c/Windows/System32:/c/Windows:/c/Python314"
export CARGO_TARGET_DIR=../cw_t11_target
cargo test --lib -- test_decompress_gz_bounded_rejects_decompression_bomb > /c/git_work/callwarden-worker/runs/preq-t6-integration/.t11_decompress_diag.log 2>&1
echo "CARGO_RC=$?" >> /c/git_work/callwarden-worker/runs/preq-t6-integration/.t11_decompress_diag.log
echo DONE
