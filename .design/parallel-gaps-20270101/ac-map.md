# 逐项验收

## REQ-01 DEP T-1798797677382-87ace90f

- AC-DEP.1 核旧 PREQ 合同与现有判定、声明写入、claim 和投影。仅以已冻结 G3/E2E 等形状为样例，记录公开建单路径、能力开关和当前证据能证明的边界。
- AC-DEP.2 在私有临时 daemon 用合成 ID 运行 D1–D6，区分描述、合同数组、实际依赖声明和状态投影。保留建单、领取、前后事件与状态差异，用既有隔离 Rust 门禁测试做正反控。
- AC-DEP.3 唯一报告按版本列明实际结果，区分 applied 与 closed，逐项解释可领取与实际领取差异，给出最小修复位置、兼容及回滚方案。独立复现并验明真实任务零写。未复现实验不得以猜测结案。

原件索引 evidence/ParallelGaps/DEP/<run>/manifest.json

## REQ-02 EV T-1798797677383-9bd1bdb7

- AC-EV.1 实现 --manifest、--expected-sha256、--json 输入协议，绑定可信外部摘要并严格适配 inputs.json 三种 schema。校验计数、长度、路径、重复键及歧义，拒绝不支持格式。
- AC-EV.2 只读逐项流式比对原始 SHA256 与已声明字节数，缺文件、错哈希、链接逃逸、并发变化逐项归类。仅标准输出给出稳定无秘密的 JSON，退出状态按 E1–E4 区分，绝不写回。
- AC-EV.3 同文件自测或树外自动测试完成 E1–E4，独立实现交叉检查三份清单共 362 个声明项。按历史补录另列说明，原清单上的不符不得刷成通过。输入及证据树前后无变动。

原件索引 evidence/ParallelGaps/EV/<run>/manifest.json

## REQ-03 B6-BIN T-1798797677384-33ee4a33

- AC-B6-BIN.1 重算原 345 项中 14 个 skip 与 354 项集合的逐名映射。精确冻结 13 个在用节点，退役的历史审计报告测试单列。核实五个测试文件的二进制发现路径和隔离前置。
- AC-B6-BIN.2 在独立工作树构建同版私有二进制并证明实际加载，执行 B1–B3 的收集与逐名 pytest，保留 JUnit、日志、版本与资源隔离回执。任何失败、跳过或偏离均阻塞该项。
- AC-B6-BIN.3 机器解析并独立复核 required=collected=executed=passed 的 13 个唯一节点。报告逐项绑定命令、产物与证据，列明剩余历史缺口，确认 E06 与共享进程未受影响，禁将当前结果回填历史。

原件索引 evidence/ParallelGaps/B6-BIN/<run>/manifest.json

DEP 按 D1–D6，EV 按 E1–E4，B6-BIN 按 B1–B3 执行，见 test-plan.md。每条 AC 单独映射步骤、命令、产物和验收结论。
