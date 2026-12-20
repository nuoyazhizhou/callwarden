# ALM-EVIDENCE · 实施与验收

仅共用源及测试。临时 HOME、临时宿主、无效模拟标记，检查 argv、stdout/stderr、事件、回执和持久文件。模拟标记及前缀不可进入被禁止通道。正例覆盖同进程获取使用释放、Stage A 和 Stage B 两个原件分别复算。反例要能真实触发失败。源码与临时投影均核验。用相邻 Call Warden 的只读副本满足 check_packages 相对路径，不改真实宿主。

基线和候选分别固定版本与输出。按符号、AC 和源码测试反查，执行前冻结必测集。必测 collected=required、逐名全过、无失败/忽略/xfail、rc=0，禁止遮蔽、重试刷绿或重写原件。全库另列既有失败和忽略，逐名对照。

python tools/check_packages.py 和 python -m pytest tests/ -q --junitxml=<树外路径>，单列临时演练和真实治理回执。禁止安装。

## 异常矩阵

- X1 凭据写盘阻断
- X2 命令回显或前缀泄漏阻断
- X3 过期不得续用旧 token
- X4 中断先回读
- X5 证据覆盖或漂移阻断
- X6 漏跑阻断
- X7 缺 reviewer_pass 或 accepted 阻断
- X8 同身份跨棒阻断
- X9 临时投影不一致阻断
