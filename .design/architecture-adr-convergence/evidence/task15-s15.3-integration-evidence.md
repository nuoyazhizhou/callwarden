# 任务 15.3 交付证据：跨仓库解析集成测试（CP-22 守卫）

- 任务：T-1796110370698-aedb3f24（[ADR-S3] 阶段 3：跨仓库调用解析）
- 步骤：S-1796110370721-55d5d0e8（15.3 集成测试，tasks.md 标 [可选]*）
- 提交：61e8628（feat(daemon): K 层影响半径 + 跨仓库解析集成测试）
- 日期：2026-12-03
- 需求：Req 8.1/8.3/19.6；CP-22（design.md L1539-1543）；tasks.md L462-464

## 交付物

- `rust_ext/tests/scope_resolver_integration.rs`（新增，白名单内）
- `rust_ext/src/daemon/graph_store/scope_resolver.rs`（import 候选增加 .h→.c
  伴生映射，白名单外补充语义，result 披露——15.1 已提交文件上的增量改动）

## 实现内容

1. **多仓库 C fixture**：engine repo（`src/main.c`，含 main/util_fn 符号，
   import "hal/uart.h"，调用 util_fn/uart_send/helper）+ unit repo（`hal/uart.c`
   含 uart_send、`hal/helper.c` 含 helper）；
2. **测试 1 `cross_repo_call_with_import_evidence_is_resolved`**：
   uart_send 边 = `import_resolved`（hal/uart.h 经 .h→.c 伴生映射命中
   hal/uart.c）、util_fn 边 = `exact`（同文件）、helper 边 = `name_only`
   （无任何 import 指向 hal/helper.c，跨成员同名）；
3. **测试 2 `every_evidenced_cross_repo_edge_has_import_row`（CP-22 守卫）**：
   构建 parse→repo 映射（`blob_parses` JOIN `snapshot_entries` JOIN `snapshots`），
   遍历全部 `resolved_edges`，断言跨 repo 非 exact 边的 caller parse 存在对应
   import 行——即 ∀ import_resolved 跨 repo 边，caller 所在 parse 的 imports 中
   存在解析到 callee 所在 repo 与路径的证据（CP-22 精确表述）；
4. **测试 3 `name_only_edge_excluded_from_impact_by_default`**：
   helper（name_only）默认 blast_radius total=1（只剩源符号），开启
   include_name_only 后 total=2；uart_send（import_resolved）默认 total=2；
5. **.h→.c 伴生映射**：`resolve_call` 步骤 2 中每个 import 生成候选列表
   `[原文本, .h→.c 变体]`——C 惯例声明在 .h、定义在 .c，tasks.md 15.3 fixture
   （hal/uart.h → hal/uart.c）依赖此语义。

## 语义边界披露

- 15.1 证据提交（28adc3b）后，scope_resolver.rs 新增 .h→.c 伴生映射；该改动
  与 15.2/15.3 同提交（61e8628）交付，在此披露；
- helper 定义在 hal/uart.c 时会被 hal/uart.h→hal/uart.c 的 import 证据覆盖
  解析为 import_resolved（正确 resolver 语义），fixture 因此把 helper 移到未被
  import 的 hal/helper.c 以获得 name_only 场景；
- CP-22 的「import 解析到 callee 所在 repo 与路径」由测试 2 的守卫断言：
  import_resolved 边 ⇒ caller parse 必有匹配 import 行。

## 验收

- `cargo test -p callwarden-core --test scope_resolver_integration`：
  3/3 passed, 0 failed；
- `cargo test -p callwarden-core --lib graph_store::scope_resolver`：10/10
  （.h→.c 改动无回归）；
- `cargo test -p callwarden-core --lib daemon::impact`：5/5；
- `rustfmt` 通过（四个改动文件均已格式化）。

## 测试覆盖（3 例）

跨仓库 import 证据解析（uart_send import_resolved / helper name_only /
util_fn exact 三值断言）、CP-22 全边守卫（跨 repo 边必有 import 行）、
name_only 默认排除影响半径（默认 total=1 / 开启 total=2）。
