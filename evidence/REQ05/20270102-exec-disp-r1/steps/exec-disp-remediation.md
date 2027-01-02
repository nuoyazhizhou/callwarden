# REQ-05 fix_defect 整改（方案 A：解耦 PyPI/npm 首发与 GitHub Release 验证）

- dispatch_id: `D-REQ05-3DF94E58-EXEC-DISP-001`；task_id: `T-1798817233287-3df94e58`；step_id: `S-aa05cb515b47fdd42e146c3e`
- source_verdict_id: `V-00299e1c2000c0092e80a9c2`；source_handoff_event_id: `he-7ec0476fd60a902379031d0e`（`adjudicator_returned`，Finding ADJ-R2-1 `owner_route=executor`）
- 基线 HEAD: `704fe48f43d0dfc32c79f65a3d701c3746affbf5`；分支 `alm/req05-T-1798817233287-3df94e58`；本人全新身份 `agent_id=dsh-req05-exec-3df94e58-disp`，`agent_instance_id=dsh-req05-exec-3df94e58-disp-inst-a1dd5e466605`。
- 改动白名单：`.github/workflows/release.yml`、`docs/daemon-release-assets.md`（仅 §6 补一条手动 dispatch 参数说明）及本证据目录。
- `release.yml` 纯 CRLF 保留（bare LF=0），SHA-256 `2a146c361288c7805143bfa80143831f3b4baba86325e4e8ab83f70c801e3875`。

## 实现内容

1. `on.workflow_dispatch.inputs` 新增 `release_tag`（string，required=false，default=''）与 `publish_registries`（boolean，required=false，default=false）。
2. 仅给上传步骤加守卫（job 级无 `if`，不引入 `always()`）：
   - `Publish to PyPI` / `Publish to npm`：`if: startsWith(github.ref, 'refs/tags/v') || inputs.publish_registries`。
   - 默认手动 dispatch（`publish_registries=false`）时两个上传步骤 skipped，而 `publish-pypi` 与 `build-npm` job 本身仍 success，`github-release`（`needs: [publish-pypi, build-npm, build-daemon-assets]`）不被连带 skip。
   - `dist/*` 由 `github-release` 直接从 `build-wheels` 上传的 `wheels-*` artifact 下载得到，不依赖 PyPI 上传，因此 Release 资产完整且非伪造；`build-wheels` 与 `build-daemon-assets` 未改。
3. `Create Release` `if` 保持不变，`with` 新增 `tag_name: ${{ inputs.release_tag || github.ref_name }}`：tag push 回退 `github.ref_name`（行为不变），分支手动 dispatch 用 `release_tag` 指定 tag（空则回退 `ref_name`）。
4. `Verify daemon assets and write SHA-256SUMS`（`newline="\n"`、`lstrip("*")`）逐字未变；无 macOS runner。

## 验证（全部本地通过）

- `yaml.safe_load`（`on`/`True` 兼容）与全部结构断言、7 个 `uses:` 全 40-hex SHA pin、guard needle `macos-latest|macos-1[0-9]` 0 命中（负探针检出 `macos-latest` 与 `macos-14`）。
- 表达式真值矩阵 5 场景全部 PASS：tag push（无 inputs / 显式 false）→ PyPI/npm/Release 全 true、`tag_name=v0.3.28`；dispatch `publish_registries=false` → PyPI/npm step false、Release true、`tag_name=release_tag`（空 tag 回退 `ref_name` 亦验证）；dispatch `publish_registries=true` → PyPI/npm true。
- 内联 Python 与完整 Git Bash Verify `run` 块回归：2 组正例（`-t` 旁车+Linux 旁车、原始默认 `*` 旁车）rc=0 且 `SHA-256SUMS` 原始字节 CR=0/LF=3、`sha256sum -c --status` 通过；9/9 负例全部 inline rc=1、完整 Git Bash rc≠0、`::error::` 且无 Traceback。

## 边界与限制

- 未推送分支/tag、未触发远端 workflow_dispatch、未发布远端 Release；AC-05 真实远端发布与 Tester 下载/校验/放置/`daemon ping` 验收由后续获准链路执行。
- Finding ADJ-R2-2（`owner_route=planner`：PyPI/npm 外部 404 与版本号偏差）按要求只复查、不改代码；未触碰 `pyproject.toml`/`package.json`/`ci.yml`。
