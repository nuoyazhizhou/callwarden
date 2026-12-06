"""共享任务写入路由的 daemon 单轨契约测试。

T-20.6（删除 Python 本地直连模式）后 ``route_task_write`` 只有 2 参
daemon 单轨签名：无 local fallback、无 ``CW_TASK_WRITE_POLICY`` 分桶，
连接失败一律 fail-closed 抛 ``DaemonUnavailableError``。原 local 语义
三个测试（``test_local_task_write_requires_shared_daemon`` /
``test_local_task_write_can_be_explicitly_isolated`` /
``test_non_task_local_write_is_not_blocked``）与 subprocess 退出码测试
（``test_cli_shared_task_write_has_nonzero_exit_code``）随 local 分支
删除，历史实现见 git 历史。

subprocess 测试删除理由：local 模式现在真连 HTTP，无端点 override 环境变量
可强制确定性失败，且存在 spawn 真实 daemon 的风险；daemon 不可用的
fail-closed 退出码由单测层（test_task_create_parent_governance 等）覆盖。

保留的 ``test_task_write_uses_daemon_autostart`` 验证 route_task_write
经 ``_get_rpc_client_for_route`` 命中 ``call_with_autostart`` 自动拉起 seam。
"""

import os

from callwarden.server.daemon_client import route_task_write


def test_task_write_uses_daemon_autostart(monkeypatch):
    monkeypatch.setenv("CW_DAEMON_MODE", "auto")
    calls = []

    class FakeRpc:
        """RPC client 替身：区分裸 call 与 call_with_autostart 两条 seam。"""

        def call(self, method, params):
            calls.append(("call", method, params))
            if method == "mcp.daemon_client.inject_workspace_id":
                # _inject_workspace_id 期望 daemon 回包 {"params": {...}}
                return {"params": params["params"]}
            return {}

        def call_with_autostart(self, method, params):
            calls.append(("autostart", method, params))
            return {"task_id": "T-1"}

    fake = FakeRpc()
    # HTTP transport 优先，必须替身 _get_rpc_client_for_route 才能让
    # route_task_write 走 daemon 自动拉起 seam。
    monkeypatch.setattr(
        "callwarden.server.daemon_client._get_rpc_client_for_route",
        lambda: fake,
    )
    result = route_task_write("task.create", {"title": "x"})
    assert result["task_id"] == "T-1"
    autostart_calls = [(m, p) for kind, m, p in calls if kind == "autostart"]
    assert [m for m, _ in autostart_calls] == ["task.create"]
    assert autostart_calls[0][1]["title"] == "x"
