# daemon-autostart followups — F-3/F-4 备查项转执行登记

- **来源**: daemon-liveness 卡 `T-1795912295988-d2241a30`（closed/completed，终审 PASS，verdict V-30fefc75）
  终审 findings F-3（低）/ F-4（低），均不阻断、备查；主理人 2026-11-29 排期指令「逐个做1 2 3」第 3 项转执行。
- **依据 HEAD**: `3c3cb14`（立项时 master）
- **性质**: 两张独立小卡，均限 `server/daemon_autostart.py` 相邻面 + 测试，纯 Python，不需要 runtime 刷新。

## F-3 — `_WIN32_BREAKAWAY_FALLBACK_ERRORS` 收窄 {801}

- 位置: `server/daemon_autostart.py:75`（:170 C3 中介分支已前置拦截 5，:185 降级分支实际只服务 801）
- 终审原文: `evidence/T-1795912295988-d2241a30/final-review-20261129.md` §F-3
- 卡 ID: `T-1795947803585-13de2d74`（2026-11-29 建，open，2 步）

## F-4 — WMI 中介 cmd 包装多层引号边界测试加固

- 位置: Python 侧 `server/daemon_autostart.py:419` 与 PS 侧 `scripts/refresh_shared_runtime.ps1:569` 同源包装
- 终审原文: 同上 §F-4（含空格路径已 E2 3/3 验证；& ^ % 中文 / 尾随反斜杠未穷举；CRT 引用 + base64 注入已覆盖主要注入面）
- 卡 ID: `T-1795947804163-364dfa60`（2026-11-29 建，open，3 步）

## 建卡方式

`python payloads/_create_f3f4_cards.py`（subprocess 传参规避 PS 5.1 多行拆断；workspace-id=1）。
建卡回执与卡 ID 回填本文件后一并提交。
