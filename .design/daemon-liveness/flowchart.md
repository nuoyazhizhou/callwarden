# daemon 反复被回收 — 流程图（R0）

- **feature**: daemon-liveness
- **阶段**: R0（现状链 + 修复链）
- **生成时间**: 2026-11-29 08:20 +0800
- **依据 HEAD**: `d5eef90`

---

## 1. 现状链：daemon 为何被连坐（H1 机制链）

```
[worker/CLI 会话启动]
  └─ 宿主把会话进程放入 job object（kill-on-close，无 BREAKAWAY_OK）
       └─ daemon 死亡 → 下一个 worker 探活失败
            └─ spawn_http_daemon (server/daemon_autostart.py:545)
                 ├─ manifest 判活：死 ✗
                 ├─ host 互斥：取得 ✓
                 ├─ _popen_detached_win32 (:76)
                 │    ├─ Popen(flags=DETACHED|NEW_GROUP|NO_WINDOW|BREAKAWAY)
                 │    │    └─ ✗ OSError winerror=5   ← 部署证据 07:22 实锤本机存在
                 │    ├─ logger.warning（随父进程退出丢失）
                 │    └─ Popen(flags=无 breakaway)   ← 静默降级
                 │         └─ daemon 加入调用方 job ← 连坐根因
                 ├─ register_process（registry 记「启动」）
                 └─ health 就绪 ✓
                      └─ [调用方会话/进程退出] → job 关闭（kill-on-close）
                           └─ daemon 被杀（无退出码/无日志/无记录）
                                └─ registry 只在下一次启动时标 stale（死亡是推断）
                                     └─ 循环 ← 44s 中位间隔 = 短命会话更替节奏
```

安静期解释：长命会话（agent 会话）持有 job 数小时 → daemon 活 4000s+；会话结束才死，但死时无活动 → 无新启动 → registry 无痕迹。

## 2. 修复链（方案 A：中介去 job 化）

```
spawn_http_daemon
  └─ _popen_detached_win32（改造）
       ├─ Popen(breakaway) 成功 → 脱离 job（F6 路径保留）
       ├─ winerror=801（无 job）→ 降级重试 + C1 落盘降级事件（行为不变，观测补齐）
       ├─ winerror=5（job 拒绝）→ C2 _spawn_via_broker_win32
       │    ├─ WMI Win32_Process.Create → WmiPrvSE 代启（不在调用方 job）✓
       │    ├─ WMI 不可用 → schtasks /run 代启
       │    └─ 均失败 → 结构化 OSError（fail-closed，绝不静默降级）
       └─ 其他 OSError → 原样抛出（不变）
            └─ register_process → health 等待（既有流程）
                 └─ [调用方会话退出] → job 关闭 → daemon 不在 job 中 → 存活 ✓
```

## 3. 实验链（E1/E2，隔离三件套：USERPROFILE / DB / endpoint）

```
E1 哑进程（机制层）
  ├─ job(无 BREAKAWAY_OK) + 降级 spawn → 关 job → 子进程死   （预期，证实 H1）
  └─ job(有 BREAKAWAY_OK) + breakaway spawn → 关 job → 存活   （对照）
E2 真实 daemon（端到端，临时 USERPROFILE → 独立 manifest/锁；6399；临时 DB）
  ├─ (a) 无 BREAKAWAY_OK job 内降级启动 → 宿主退出 → daemon 死（修复前复现）
  └─ (b) 中介启动 → 宿主退出 → daemon 存活 ≥300s + health ok（修复后验收）
E3 被动观察（共享实例，只读）
  └─ 轮询 pid 33172 存活 + registry 快照 diff → 死亡时点记录
```

## 4. 观测链（step#1 后）

```
daemon 进程
  ├─ stderr/stdout → 持久日志文件（不再 DEVNULL）
  ├─ panic hook → last-gasp（退出原因/pid/时间）
  └─ 降级事件 → degrade-events.jsonl（父进程侧，持久）
registry
  └─ reconcile_stale → died_detected_at + lifetime_seconds
       └─ 死亡三分类：last-gasp 有 → H3；last-gasp 无 + job 关闭时序 → H1；
          last-gasp 无 + 无 job 关闭时序 → H2（外部杀）
```
