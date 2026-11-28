# MCP 工具 identity 装配缺失 — 流程图（R1）

- **feature**: mcp-identity-wiring
- **阶段**: R1（流程图；结构与 R0/R2 结论一致）
- **生成时间**: 2026-11-29 +0800
- **依据 HEAD**: `dbc9994`

## 1. 现状（缺陷路径，必须先看这张才知道要修什么）

```mermaid
flowchart TD
    A["executor: mcp__callwarden__lease_acquire<br/>task_id, role, agent_id, session_id, model_id"] --> B{"tools_lease.lease_acquire<br/>组 params"}
    B -->|"扁平: {task_id, role, agent_id, session_id, model_id, ttl_seconds}<br/>无 identity 键"| C["route_rpc('lease.acquire', PROTECTED_MUTATION)<br/>仅注入 request_id + workspace"]
    C --> D["daemon handle_lease_acquire<br/>task_collab_lease.rs:1209"]
    D --> E{"parse_action_identity(params)<br/>task_collab_shared.rs:108"}
    E -->|"params['identity'] 不存在 → Ok(None)"| F["identity.as_ref().ok_or_else<br/>task_collab_lease.rs:1296"]
    F --> G["❌ E_IDENTITY_INCOMPLETE<br/>'acquire lease 需要 identity'"]
    G --> H["executor 重试 / 换参数 / 放弃<br/>（110 分钟空转，0/1，异常退出）"]

    A2["同一任务 CLI: cw lease acquire"] --> B2["cli/main.py:16597<br/>identity = {**identity, 'role': role}"]
    B2 --> C2["payload: {task_id, role, identity, ttl_seconds}"]
    C2 --> D
    E -->|"identity 命中且四字段齐备"| OK["✅ lease_id + token + fencing_counter"]

    style G fill:#fdd,stroke:#c00
    style H fill:#fdd,stroke:#c00
    style OK fill:#dfd,stroke:#0a0
```

**读图要点**：同一 daemon 入口，两条上游路径形状不同 → 一条通、一条堵。缺陷在 B（工具壳），不在 E/F（daemon 校验）。

## 2. 目标流程（修复后，含全部异常分支）

```mermaid
flowchart TD
    A["MCP lease_acquire<br/>task_id, role, agent_id, session_id, model_id,<br/>agent_instance_id(新增可选), ttl_seconds"] --> B["C1 helper _lease_identity<br/>原值装配，不填默认值"]
    B --> B1{"agent_instance_id 非空?"}
    B1 -->|"是"| B2["identity 含 agent_instance_id 键"]
    B1 -->|"否"| B3["identity 不含该键<br/>（与 CLI --agent-instance-id 同语义）"]
    B2 --> C["params = {task_id, role, identity, ttl_seconds}"]
    B3 --> C
    C --> D["route_rpc('lease.acquire')<br/>注入 request_id（幂等）"]
    D --> E{"daemon 可达?"}
    E -->|"否"| X5["DaemonUnavailableError 上抛<br/>❌ 不下沉本地 SQLite（X5）"]
    E -->|"是"| F{"parse_action_identity"}
    F -->|"identity 缺失"| X1["❌ E_IDENTITY_INCOMPLETE（X1）"]
    F -->|"四字段任一为空"| X1
    F -->|"四字段齐备"| G{"权威时钟注入?"}
    G -->|"否"| X6["❌ E_LEASE_CLOCK_UNAVAILABLE（X6）"]
    G -->|"是"| H{"已有 active lease 且未过期?"}
    H -->|"holder 心跳新鲜"| X3["❌ E_LEASE_ACTIVE_EXISTS（X3）"]
    H -->|"holder 注册缺失/停用/心跳 stale"| H1["同事务 append 'expire' 事件<br/>回收 orphan lease"]
    H -->|"无 active / 已过期"| I["计算 fencing_counter = MAX+1"]
    H1 --> I
    I --> J{"INSERT 唯一索引冲突?"}
    J -->|"是"| X4["❌ E_LEASE_ALREADY_ACTIVE（X4）"]
    J -->|"否"| K["append 'acquire' 事件（append-only）"]
    K --> L["✅ {lease_id, token(raw 一次), fencing_counter, acquired_at, expires_at}"]
    L --> M["executor 持 token 继续受保护写<br/>append_evidence / task_report_step ..."]

    M --> N{"下游写 RPC 的 identity 形状"}
    N -->|"T1 已修：lease.renew/release"| OK2["holder 校验生效（X2 可命中）"]
    N -->|"T2 待修：evidence.append"| X1b["❌ E_IDENTITY_REQUIRED（同型缺陷 #2）"]
    N -->|"T2 待修：remediation/step.resolve"| W["⚠ holder 校验被跳过（静默弱化）"]

    style X1 fill:#fdd,stroke:#c00
    style X1b fill:#fdd,stroke:#c00
    style W fill:#ffe,stroke:#c90
    style L fill:#dfd,stroke:#0a0
    style OK2 fill:#dfd,stroke:#0a0
```

**异常分支覆盖对账**：X1（X1 节点）、X2（OK2/X2 路径）、X3、X4、X5、X6、X7（dedup 在 D 节点 request_id）、X8（形状漂移由 X1 节点双保险）→ 8 类全覆盖，与 `contracts.md` §2 一一对应。

## 3. 未受影响路径（对照组，防止误改）

```mermaid
flowchart LR
    a["submit_verdict<br/>tools_collab.py:236-243"] -->|"已嵌套 identity"| ok1["✅ verdict.submit"]
    b["assignment_create<br/>tools_lease.py:181"] -->|"扁平，daemon 认扁平<br/>admin_handlers.rs:710-730"| ok2["✅ admin.assignment_create"]
    c["task_report_step / task_apply / task_close<br/>work_next_job(claim)"] -->|"identity: dict +<br/>agent_instance_id 合并"| ok3["✅ 正常"]
    d["agent.register"] -->|"嵌套/扁平双路径<br/>task_collab.rs:3072-3137"| ok4["✅ 正常"]
```

**约束**：这四条路径**不得**在本卡被"顺手统一"改动（AC-03-2）。
