# M2-TC：toolchain 数据迁移独立库 + toolchain_db_path 切换（CG-D3 前置缺口）

- 卡：`T-1796787491999-45783a50`
- 步骤：step 1 `S-1796787492018-46993bdc`
- 执行时间：2026-12-09 11:46:01（Asia/Shanghai）
- 脚本：`cgd3gap_m2tc_migrate.py`
- 决策依据：`cgd1p-gov1-decision.md` 方案 B P6 相邻缺口 M2-TC

## 目的

toolchain 数据（4 表）历史上落在主库 callwarden.db（`toolchain_db_path` 默认 =
`default_authority_task_db_path()`，即 callwarden.db，历史口径）。这与 `toolchain.rs`
L18-27 的设计意图（独立 `toolchain.db`，与 CasStore / WorkspaceRegistry 对称）不符，
也是 D3 移库（callwarden.db 退休）前必须补齐的相邻缺口：若不先迁出，D3 停写/移库后
toolchain 数据将随主库一起消失。

## 执行摘要

| 项目 | 值 |
| --- | --- |
| A 侧（旧） | `C:\Users\wanpi\.callwarden\callwarden.db`（只读打开：`mode=ro` + `PRAGMA query_only=1`） |
| B 侧（新） | `C:\Users\wanpi\.callwarden\toolchain.db`（迁移前不存在，脚本新建） |
| 迁移计数 | toolchains: source=1, inserted=1, skipped=0；workspace_toolchains / workspace_build_contexts / resolved_edges: 全 0 |
| integrity_check | ok（`PRAGMA integrity_check`） |
| 配置备份 | `C:\Users\wanpi\.callwarden\backups\m2tc-20261209_114601\daemon.json` |
| daemon.json sha256 | before `54d4f534…` → after `726b6340…`（唯一变化：`toolchain_db_path`） |
| daemon PID | before 49760 → after 9192（ready=true, attempts=1） |
| callwarden.db sha256 | before `a03ba6c9…` = after `a03ba6c9…`（字节级未变） |
| 耗时 | 16.9 s |

## 迁移细节

- 仅复制，不删除：4 表整表 `INSERT OR IGNORE`（保留原 id，只增不删，幂等可重跑）。
- DDL 与 `rust_ext/src/daemon/toolchain.rs:TOOLCHAIN_SCHEMA_DDL` 逐字一致
  （4 表 + 7 索引）。
- B 侧连接：`busy_timeout=15000` + `PRAGMA journal_mode=WAL`。
- 唯一迁移行：`toolchains` 表 `s2-probe-gcc`（id=1，fingerprint `fp-s2-probe`，
  G-D1 矩阵探针 fixture）。

## 验收核对（check items）

1. ✅ A 侧只读（`mode=ro` + `query_only`），B 侧幂等只增不删（`INSERT OR IGNORE`，
   迁移计数 inserted=1 / skipped=0）。
2. ✅ daemon.json 备份后仅改 `toolchain_db_path`（`callwarden.db` → `toolchain.db`），
   其余字段与红线路径（`graph_db_path`/`audit_db_path`/`data_root`/`registry_db_path`/
   `task_db_path`）零改动。
3. ✅ 重启后 `cw toolchain list` 返回迁移行 s2-probe-gcc，toolchains 表行数一致
   （1 = 1）。
4. ✅ callwarden.db 未删除、未改写（sha256 前后一致 `a03ba6c9…`）。
5. ✅ 失败自动还原配置并重启（脚本内置：任一环节失败 → 还原 daemon.json → 重启）。

## 红线核对

- 未删除任何库 / 数据行（旧库 callwarden.db 完整保留，4 表数据仅复制）。
- 未改 `graph_db_path`/`audit_db_path`/`data_root`/`registry_db_path`/`task_db_path`。
- 未执行 `cw refresh --all`。
- 未触碰 EPIC 与 CG-D1/D2 卡。
- 未吸收 3 个无关 untracked `deliverables/software-company/*.md`。

## 回滚路径

若新库异常：`cw task report` 前可直接用备份 `m2tc-20261209_114601/daemon.json`
还原 `toolchain_db_path` 并重启 daemon（旧库 callwarden.db 数据未动，回退零损失）。
