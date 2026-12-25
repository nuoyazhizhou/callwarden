"""把 03_replacement_block.py 精确拼接到原测试文件副本，产出待落地文件与 diff。"""
import ast
import difflib
import hashlib
from pathlib import Path

CANDIDATE = Path(r"C:/Users/wanpi/.codex/worktrees/obs003-4ed6f6f4/callwarden")
EV = Path(r"C:/Users/wanpi/obs003-4ed6f6f4/evidence/T-1797386768943-4ed6f6f4/executor")

orig = (CANDIDATE / "tests" / "test_architecture_doc.py").read_text(encoding="utf-8")
block = (EV / "03_replacement_block.py").read_text(encoding="utf-8")
start = orig.index("def test_doc_mcp_tool_count_consistent():")
end = orig.index("def test_doc_archived_files_documented():")
new = orig[:start] + block + orig[end:]
assert new != orig
assert "assert str(actual_count) in text" not in new
ast.parse(new)
(EV / "04_staged_test_architecture_doc.py").write_text(new, encoding="utf-8")
(EV / "04_staged_diff.patch").write_text(
    "".join(
        difflib.unified_diff(
            orig.splitlines(True),
            new.splitlines(True),
            fromfile="a/tests/test_architecture_doc.py",
            tofile="b/tests/test_architecture_doc.py",
        )
    ),
    encoding="utf-8",
)
print("orig sha256:", hashlib.sha256(orig.encode("utf-8")).hexdigest())
print("staged sha256:", hashlib.sha256(new.encode("utf-8")).hexdigest())
print("orig lines:", len(orig.splitlines()), "staged lines:", len(new.splitlines()))
