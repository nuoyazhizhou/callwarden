# AC2 验收证据：项目配置 ruff check 通过（db/ 遗留明示）

- task: T-1798224762221-d28a77dc
- 复验版本: 64f89e8721a3a57bb5aa1e6632655c214f069254（基线 a95b9ae2）
- 复验人: wb-test-t1798224-r1（独立 tester，同版复验）

## 命令与输出

```
$ python -m ruff check server/ pyproject.toml
All checks passed!
$ python -m ruff check tests/
7 errors（E402×1 / F821×3 / F841×3，全部既有债务）
```

## tests/ 7 条既有债务逐条归因（均非 F401、非本卡引入）

| 规则 | 位置 | 归因 |
|---|---|---|
| E402 | tests/test_cli_journal.py:25 | 本卡未触碰文件（可编辑绑定 rebind 时序导入） |
| F821×3 | tests/test_d2_concurrent_read_during_long_write.py:139/142/148 | 基线 git show HEAD 同规则集 4 errors → 本版 3 errors（本卡删 1 条 F401 后净减 1，未新增） |
| F841×3 | tests/test_req15_receipt_isolated.py:741/841/863 | 本卡未触碰文件 |

## db/ 遗留明示

- db/db_base.py F401×20：按 pyproject.toml 原批注留待其任务收口，本卡零触碰。
- db/db_lsp.py F401 豁免保留（pylsp 探测导入），注释注明理由。

## 判定：PASS

涉事范围（server/、pyproject.toml）项目配置 ruff check 全绿；tests/ 仅剩 7 条
基线既有非 F401 债务（归属其他账目卡）；db/ 遗留按卡面要求明示。
