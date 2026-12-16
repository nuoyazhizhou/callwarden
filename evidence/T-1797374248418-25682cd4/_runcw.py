# -*- coding: utf-8 -*-
"""以 canonical 仓库为 cwd 运行 cw.py（绕开 Bash 工作目录重置问题）。"""
import os
import runpy
import sys

os.chdir(r"C:/git_work/callwarden")
sys.argv = ["cw.py"] + sys.argv[1:]
runpy.run_path(r"C:/git_work/callwarden/cw.py", run_name="__main__")
