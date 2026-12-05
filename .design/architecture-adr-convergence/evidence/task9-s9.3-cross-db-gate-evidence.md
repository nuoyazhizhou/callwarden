# T-1796109792551-129f25d4 step#2（tasks.md 9.3）证据：跨库 SQL 静态扫描门禁

- 任务：T-1796109792551-129f25d4（[ADR-S2] 阶段 2：双库运行语义）
- 步骤：S-1796109792563-1355c94c（step#2 / 9.3）
- 目标文件：`scripts/ci/check_cross_db_sql.py`（新增，step 白名单）
- Requirements：4.7（不使用跨库事务——静态门禁半边；运行时半边见 9.1 graph_access）

## 交付内容

### 扫描语义

- **表分类单一真相源**：动态解析 `rust_ext/src/daemon/migration/table_classification.rs`
  的 `pub const LAYER_<G|K|H|O>_<NAME>: &[&str] = &[...]` 常量块（G/K 非空校验
  fail-closed），Python 侧零硬编码清单，与 7.2 分类同步不漂移；
- **SQL 字面量提取**：字符级状态机——普通 `"..."`（含 `\` 转义/`\n` 计行）、
  raw `r#"..."#`（任意 `#` 数）、行/块注释跳过、字符字面量跳过；
- **违例判定**：同一 SQL 字面量内同时词边界命中 G 层表名与 K 层表名 → 跨库
  SQL（单连接/跨 ATTACH 场景下诱导跨库事务，Req 4.7）；
- **豁免登记**（`ALLOWED_CROSS_DB`，逐文件+理由；未登记违例 → exit 1）：
  - **A 类（测试 fixture / 非执行，9 文件含既有 migration/graph_access）**：
    测试在临时单库建混合表（CREATE/INSERT 种子）与 `sqlite_master IN (...)`
    存在性探测——G+K 同库是测试形态，非运行时跨库事务；
  - **B 类（单库时代运行时查询遗留，2 文件）**：
    - `fs_handlers.rs`（write_grants JOIN file_instances）
    - `query_compat_handlers.rs`（symbols JOIN workspaces/file_instances 等 5 处）
    旧权威单库 callwarden.db 中 G/K 同库 JOIN 合法；阶段 2+ 须拆分为两库查询
    并经 9.2 resolve 归并——**登记追踪，待办交 Planner**（Req 4.7 收敛目标，
    非本任务 scope）；
- 内置 `--self-test`：字面量提取/跨库判定/注释忽略/豁免匹配全套小样本断言。

## 首扫结果（2026-12-02）

- 扫描 SQL 字面量 3164；豁免 32（A 类 8 文件 22 处 + migration/graph_access 既有 +
  B 类 2 文件 6 处）；**未登记违例 0**，exit 0。
- self-test OK。

## 披露（交 Planner）

1. B 类 2 文件（fs_handlers.rs / query_compat_handlers.rs）为运行时跨库查询
   遗留——阶段 2+ 需拆分为治理/图谱两库查询（经 resolve_workspace 归并），
   建议立独立任务（涉及 handler 重写 + RPC 返回形态，超出 9.3 门禁 scope）；
2. 豁免为**前缀级**（文件粒度）——文件内新增跨库 SQL 不会自动被拦；后续可
   收紧为行级登记（line 精确），当前按合同「未登记的即失败」以文件登记起步。
