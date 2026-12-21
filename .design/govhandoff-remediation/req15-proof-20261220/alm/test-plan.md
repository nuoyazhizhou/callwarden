# ALM-VERDICT

先读 ac-map.md 和 gates.json。每个编号的全部断言、输入、失败对照、输出、版本、命令、独立 Tester 证据路径和 SHA256 单列。零缺行、零替代。收集集合按新旧同口径计算，新增与原集交集为空。禁止到裁决阶段再补必测。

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
