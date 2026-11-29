# step#4 test 证据 — E2 结果与回归结论登记（C5 / AC-3-1）

- task: T-1795945067436-04adf1c4
- step: #4 (test), Step ID S-1795945067445-0532778c
- executor: executor-lastgasp-01 (inst-lastgasp-20261129-01)
- 基线 HEAD: 0d5aded（step#3 提交后；登记时 HEAD 已被并行线推进，不影响本卡工件）
- 日期: 2026-11-29

## 改动

**新建 `.design/daemon-lastgasp/experiment-results.md`**（220 行）：

1. E2 三场景实测结果表 + `payloads/e2-lastgasp-results.json` 全文嵌入
   （JSON 文件本身按 daemon-liveness 先例留作未跟踪证据）。
2. 结论：AC-2-2 (a)(b)(c) 全 PASS、AC-2-3 由 (b)+源码断言承载、AC-3-2 PASS
   （共享 daemon health 前后一致、pid 14316 未变）。
3. cargo check 全量通过（Finished dev 16.77s）；
   `cargo test --lib last_gasp` 4 passed / 0 failed（AC-2-1）；
   `cargo test --lib daemon:: -- --skip daemon::workspace --skip daemon::snapshot_state`
   → **1517 passed / 0 failed**（65.19s，无新红）。
4. 全量基线引用：daemon-workspace-test-hang 卡（T-1795956932379-8a5cda68）在
   **HEAD e0c1ff3（含本卡全部 Rust 改动）** 实测全量套件
   `2252 passed; 0 failed; 1 ignored; finished in 2690.79s`——workspace/snapshot_state
   慢测试为既有独立问题（CPU 密集夹具，非死锁），与本卡无关。
5. 遗留与边界：强杀无记录（设计边界，registry 口径兜底）、启动早期失败不写
   （daemon-stderr.log 承载）、debug 构建、unix 侧对称未实机验证。

## 验证

- experiment-results.md 已提交（7949e95，仅白名单 1 文件，220 insertions）。
- 文中所有数字均来自本轮实测原始输出（e2-lastgasp-results.json、cargo 输出）。

## 风险

- 无新增。全卡 5 步闭环。
