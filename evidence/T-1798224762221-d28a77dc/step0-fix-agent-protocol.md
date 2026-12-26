# Step #0 证据：fix server/agent_protocol.py

- task: T-1798224762221-d28a77dc（LEFTOVER5-R1 pyproject F401 豁免收口）
- step: S-1798224762227-d2da7c3c（#0 fix server/agent_protocol.py）
- 基线 HEAD: a95b9ae212fb92055eb9dea1bda2c0361c97976c

## 变更

删除 `server/agent_protocol.py:39` 的 `import subprocess`。

## 分类依据（五分类：②真实未用导入）

- `subprocess` 在该文件中仅出现于 import 行（全文件 grep 仅 1 处），
  无任何调用/引用，也不在 try/except 探测块内（顶层普通 import）。
- ruff 0.17 判定 `[*] subprocess imported but unused`（safe fix 类）。

## 验证

```
$ python -m ruff check --isolated --select F401 server/agent_protocol.py
All checks passed!   (exit=0)
$ python -c "import ast; ast.parse(...)"
syntax OK
```

- snapshot: e1edc9a198a73205（snapshot.publish 现场返回，workspace 4baea3ff12c2ea5c）
