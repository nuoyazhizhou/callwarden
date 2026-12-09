# CG-D3 前置缺口收口 — Audit（交付范围、红线核对与相邻缺口登记）

- 卡：`T-1796787491999-45783a50`
- 步骤：step 5 `S-1796787492018-469b956c`
- 日期：2026-12-09

## 1. 交付范围（P6/M3 条款逐条落地）

| 条款 | 交付 | 证据 | 状态 |
| --- | --- | --- | --- |
| M2-TC：toolchain 迁移独立库 | 4 表只读迁移至 `~/.callwarden/toolchain.db` + 切 `toolchain_db_path` + 重启验证 | `cgd3gap-m2tc-switch.md`（step 1，req-0bc7557b644a） | ✅ |
| M2-API：库路径观测面 | `query.status` 新增 `task_db_path`/`toolchain_db_path` 字段 + 4 单测 | `cgd3gap-m2api-impl.md`（step 2，req-7f6851f840ff） | ✅ |
| M2-API 部署 | 新 exe `499bfc04…`（head c11c377）部署 + 重启 + RPC 实测一致 | `cgd3gap-m2api-deploy.md`（step 3，req-48d9ab41f7fd） | ✅ |
| M3：观察期起算 | 起算条件复核 + 基线留痕 + 2026-12-09 起算 / 2026-12-16 满期 | `cgd3gap-m3-observe.md`（step 4，req-bd1c51c7a288） | ✅ |

D1-D5 门禁的客观输出：

- **D1（证据门禁）**：每步 report 均带 `--evidence-path`/`--evidence-hash`，
  step 0 precheck（req-7a7a92935552）先于实现。
- **D2（验证门禁）**：单测 17 passed（metrics_handlers）、迁移 integrity ok、
  callwarden.db 字节级不变（sha256 前后一致）、RPC 实测字段一致。
- **D3（复杂度门禁）**：precheck 先行，scope 冻结（三件事），执行未越界。
- **D4（回滚门禁）**：M2-TC 失败自动还原配置重启；M2-API 旧 exe 备份
  `previous-20261209-122219/` 可回退。
- **D5（审计门禁）**：本文件 + 全部证据文档落盘 `.design/.../evidence/`。

## 2. 红线核对（逐条）

| 红线 | 核对结果 |
| --- | --- |
| 不删除任何库/数据行 | ✅ toolchain 迁移只复制（INSERT OR IGNORE）；callwarden.db 字节级未动（sha256 前后一致）；旧库 4 表数据保留 |
| 不改 graph_db_path/audit_db_path/data_root/registry_db_path/task_db_path | ✅ daemon.json 仅改 toolchain_db_path（M2-TC）；部署脚本零配置改动 |
| 本卡允许改 toolchain_db_path | ✅ 已改（callwarden.db → toolchain.db） |
| 不执行 cw refresh --all | ✅ 未执行 |
| 不触碰 EPIC 与 CG-D1/D2 | ✅ 仅新建本卡 T-1796787491999-45783a50 |
| 不吸收 3 个无关 untracked deliverables/*.md | ✅ 保持 untracked，未提交、未修改 |

## 3. 工作树核对

- tracked modified（1）：`rust_ext/src/daemon/metrics_handlers.rs`
  （M2-API 字段 + helper + 4 单测，allowed_edit_scope 内）。
- untracked（7，本卡证据）：`cgd3gap-precheck.md`、`cgd3gap_m2tc_migrate.py`、
  `cgd3gap-m2tc-switch.md`、`cgd3gap-m2api-impl.md`、`cgd3gap-m2api-deploy.md`、
  `cgd3gap-m3-observe.md`、`cgd3gap-audit.md`（本文件）。
- untracked 未吸收（3）：`deliverables/software-company/*.md`（与本卡无关）。
- 待提交：上述 1 + 7 共 8 个文件（建议一个 commit：代码 + 证据同卡交付）。

## 4. 终态与回滚方式

**终态**：

- daemon：PID 25868，exe `499bfc04…`（head c11c377，含 G-D3-3/3b/4 + M2-API）。
- daemon.json：`task_db_path=governance.db`、`toolchain_db_path=toolchain.db`。
- callwarden.db：归档态（sha256 `a03ba6c9…`，观察期零写入判据见 M3 文档）。
- toolchain.db：运行态（toolchains=1，与旧库数据一致）。

**回滚方式**（按故障类别）：

1. toolchain.db 异常：还原 `backups/m2tc-20261209_114601/daemon.json`
   （toolchain_db_path=callwarden.db）→ 重启 daemon（旧库数据完整，零损失）。
2. 新 exe 异常：停 daemon → 恢复 `runtime/previous-20261209-122219/` 到
   `current/` → 重启（旧 exe sha256 `89cc0d8b…`，无停写拦截与观测字段，
   属回退语义）。
3. 观察期发现 callwarden.db 写入漂移：按 G-D3-4 埋点定位来源 → 触发回退
   评估（不静默接受）。

## 5. 相邻缺口如实登记（不在本卡 scope，后续轮次）

| 缺口 | 现状 | 后续动作 |
| --- | --- | --- |
| CG-D1 全量双读对拍矩阵 | 卡 `T-1796655786003-145dc7b4` in_progress；G-D1-1..5 全 closed、G-D1-6 已剔除；矩阵 test/verify/audit 待执行 | 执行 A+B+C 命令矩阵对拍，全绿后关卡 |
| CG-D2 灰度放量 | 卡 closed 但放量未开始（`codegraph_source: configured=default`） | 每级 ≥3 天零回退逐级放量 |
| CG-D3 移库 | 观察期 2026-12-09 起算，2026-12-16 满期 | 满期零回退 + 回滚演练 + 移 3 文件到 backups + audit |
| G-D3-GRAY（K 层灰度） | 灰度 env 未开启 | 与 D2 放量协同决策 |
| 数据卫生 | CG-B0 存在重复卡（`T-1796709865455-6eefecb0` closed / `T-1796709870507-9c0d7b08` open，晚 4 秒创建） | 单独清理任务，不混入交付卡 |
| M2-API 观测限制 | `--config` OnceLock 私有，自定义配置路径启动时观测面可能偏差 | 后续观测面增强项（低优先级） |

## 6. 结论

本卡 6 步（0-5）全部完成，P6/M3 条款落地，红线零触碰，D1-D5 门禁有客观输出。
D3 退休前的三个相邻缺口（toolchain 迁移、路径观测面、观察期起算）已收口；
剩余 D1 矩阵、D2 放量、D3 观察期+移库为独立后续轮次。
