# CG-D1-3 backup：graph.db 指纹与备份校验

- 任务：`T-1796779655930-cb5fc214`
- 步骤：`S-1796779655957-ccfb3dec`（backup，序号 1）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1`
- 时间：2026-12-09 09:29:32
- 脚本：`evidence/cgd13_backup.py`（停 daemon → `shutil.copy2` → sha256 双向校验 → 重启 daemon）
- 写入范围：仅 `~/.callwarden/backups/`（新增备份文件）；`graph.db` 本体未改动，legacy/治理库零写入

## 1. 指纹与备份结果

| 项 | 值 |
| --- | --- |
| graph.db 路径 | `C:\Users\wanpi\.callwarden\graph.db` |
| size（备份前） | `29122560` 字节（27.8 MB） |
| sha256（备份前） | `660b87040f266bf084db7fa89ebc80b7e130232e2ec4bf74b83ba29b129c611a` |
| daemon pid（备份前 → 后） | `42436` → `44052` |
| 备份路径 | `C:\Users\wanpi\.callwarden\backups\graph.db.pre-gd13-20261209_092932` |
| size（备份） | `29122560` 字节 |
| sha256（备份） | `660b87040f266bf084db7fa89ebc80b7e130232e2ec4bf74b83ba29b129c611a` |
| **哈希一致** | **true** |
| daemon 重启就绪 | true（ping 通过） |

- 附带事实：`~/.callwarden/graph.db-wal` / `-shm` 不存在（单文件，无未落盘 WAL），
  停 daemon 后整文件复制即为一致快照。

## 2. 回滚步骤（A5 可复现）

```powershell
# 1) 停 daemon
Get-Process cw-daemon -ErrorAction SilentlyContinue | ForEach-Object { Stop-Process -Id $_.Id -Force }
# 2) 覆盖回备份
Copy-Item -Force "$HOME\.callwarden\backups\graph.db.pre-gd13-20261209_092932" "$HOME\.callwarden\graph.db"
# 3) 校验哈希（必须等于 660b8704...c611a）
(Get-FileHash "$HOME\.callwarden\graph.db" -Algorithm SHA256).Hash.ToLower()
# 4) 重启
cd c:\git_work\callwarden; python cw.py daemon start; python cw.py daemon ping
```

- 等价的脚本化回滚：删除 `graph.db` 后把备份复制回原路径（同 `evidence/cgd13_rebuild.py` 的
  restore 模式），再重启 daemon 并 `ping`。

## 3. 本步结论

- 备份可用、哈希一致、daemon 已恢复运行；满足进入 rebuild 的前置条件。
