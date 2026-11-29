# 结构思维导图（R1）—— daemon-workspace-test-hang

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R1
- **生成时间**: 2026-11-29 21:20 +0800
- **依据 HEAD**: `e0c1ff3`
- **追溯唯一落点**: [`task-map.md`](./task-map.md)

```text
daemon::workspace 并行测试 hang
├── 表征（已实测，见 requirements-brief §2）
│   ├── 模块级 185 passed / 3117.12s；94 条 ≥60s
│   ├── 全量 2252 passed / 2690.79s；146 条 ≥60s
│   ├── 0 failed、0 崩溃（崩溃成分已被 REQ-RG + T10-01 闭合）
│   └── 内存排除：稳态 63MB / 峰值 552MB
│
├── 定量模型（待 AC-0-4 证实或推翻）
│   ├── 已排除：每测试固定开销（两数据集相差 10 倍，互相矛盾）
│   └── 待验：共享资源争用 + 争用放大（模块级 16 worker 全压 → 吞吐低 14×）
│
├── 候选主因 H1–H4（符号锚定见 symbol-anchor.md）
│   ├── H1 文件系统 IO / AV 实时扫描
│   │   ├── A3 init_conn（PRAGMA WAL，:678–679）
│   │   ├── A4 open / A5 open_in_memory
│   │   └── A11 get_or_init_resources（一次 ≥6 文件 ≥18 对象）
│   ├── H2 conn Mutex 排队（D2 未覆盖 :memory: 分支）
│   │   ├── A1 conn:Mutex / read_conn:Mutex<Option>（:585 / :595）
│   │   └── A2 read_conn :703–705 内存库回退 Primary → 读仍排写锁
│   ├── H3 属主 SID 探测（定位卡未列，本轮新增）
│   │   ├── A6/A7 validate_owned_path(_any)
│   │   ├── A8 check_path_owner :1450–1542
│   │   ├── A9 probe_admin_membership :1652–1699（CheckTokenMembership，无缓存）
│   │   └── A10 get_file_owner_sid :1548
│   └── H4 跨文件 fixture 全局串行点
│       └── workspace.rs 内已静态排除（无 static/OnceLock/lazy）
│           └── 若归因「其他」>20% 则升级为 open（U-03）
│
├── 观测手段（step#0）
│   ├── 三锚点计时插桩（C1，默认关闭，热路径无锁）
│   ├── 缩放实验 R = wall(1thr)/wall(16thr)（三模型预冻结判定）
│   ├── 反事实实验（临时目录移出实时扫描 → 只测不修）
│   └── fresh baseline（本 revision 重测，不用 3117s 绝对锚）
│
├── 修复（step#1，C3）
│   ├── 只动主因那一个锚点
│   ├── 语义保持：:memory: 回退 / busy_timeout / WAL / 属主判定方向
│   └── 若缓存：键必须是进程令牌身份，绝不能是路径或时间
│
├── 验收（step#2 / step#3）
│   ├── 护栏清单（C4，固定 6 项）
│   ├── 模块级：0 条 ≥60s（主判据）+ 降幅 ≥2.5× + 计数闭合
│   └── 全量：0 filtered out + 计数闭合 + 降幅 ≥2× + 解锁证据三要素
│
└── 边界
    ├── 不修死锁（不存在：两次运行均 exit 0）
    ├── 不复验内存泄漏（只产出解锁前提）
    ├── 不做环境级"修复"（N4 否决）
    └── 不改 t8r01-* 原件、不碰 last-gasp 在途改动
```
