"""只读预检待落地测试模块：直接调用全部 test_* 函数，不写入候选树。"""
import importlib.util
import sys
from pathlib import Path

CANDIDATE = Path(r"C:/Users/wanpi/.codex/worktrees/obs003-4ed6f6f4/callwarden")
STAGED = Path(r"C:/Users/wanpi/obs003-4ed6f6f4/evidence/T-1797386768943-4ed6f6f4/executor/04_staged_test_architecture_doc.py")

sys.path.insert(0, str(CANDIDATE))
spec = importlib.util.spec_from_file_location("staged_arch_doc_tests", str(STAGED))
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
mod.ARCH_DOC = str(CANDIDATE / "docs" / "architecture.md")
mod.ABI_CONTRACT_RS = str(CANDIDATE / "rust_ext" / "src" / "abi_contract.rs")
mod.DB_PY = str(CANDIDATE / "db" / "db.py")

tests = [(n, f) for n, f in vars(mod).items() if n.startswith("test_") and callable(f)]
for name, fn in tests:
    fn()
    print("PASS:", name)
print("STAGED_PRECHECK:", len(tests), "passed /", len(tests))
