# REQ-15 · 组合验收前并行整改

Role=Team Lead / RuntimeRole=内部规划 / Task=见 task-map.md / Skill=requirements-cw、cw-planner-architect、callwarden-alm。
Allowed=核定范围、冻结合同、建立三张独立卡和人读交接。Forbidden=代领、代评审、代裁决、上线或改历史。Handoff=用户分别触发三个现场主理人。

用户确认三个 must 目标及并行派工。Call Warden master 1a95b3f777abda7b893e1e6f0dbd43f11df94dbc，cw-alm main da5fc6f6e56945a237bb49dd311cd85269ac20f2。这是现有系统整改，无新技术栈。三项无代码依赖，按用户指定的三卡组织，同卡内部每步一文件串行，禁止三个 agent 共用工作树、进程身份、target 或证据目录。最高风险是重放时重复写、测试客户端误入生产、凭据或证据遭覆盖。技术选择仅覆盖本版，不作部署授权。

R4 T-1797389661962-e4366da8 继续 HOLD，严禁领取。旧卡 T-1797389569363-54e74f60、T-1797687893522-d0b512d9 只读。三个现场主理人只负责各自单卡四棒闭环，统一交回原主理人，按 client → R2 → cw-alm 串行验收、集成、归档和回收，合并冲突或语义变化即停。组合验收后另核维护窗口、产物、回滚和真实数据路由及旧库写入守卫，再决定切换。禁止借此改变锁策略、MCP 写路径、权威规则或提前部署。
