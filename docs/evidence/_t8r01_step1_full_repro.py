# -*- coding: utf-8 -*-
"""T8-R-01 step#1：全量并行复现脚本（含崩溃现场日志留存）

机制：
1. RUST_BACKTRACE=full —— 崩溃时 rust 栈全量落盘
2. cargo test 输出 unbuffered 直写日志（agent 长任务缓冲丢失教训）
3. 每 10s 采样 cargo/test 进程树内存（RSS）—— 资源竞争型 hang 的关键现场
4. 进程退出（含崩溃）或超时自动保存现场：日志尾部 + 内存曲线 + 进程快照
"""
import subprocess, threading, time, os, sys, json, datetime

ROOT = r'C:\git_work\callwarden\rust_ext'
LOG = r'C:\git_work\callwarden\docs\evidence\t8r01-step1-full-parallel-run1.log'
MEM = r'C:\git_work\callwarden\docs\evidence\t8r01-step1-memsample-run1.jsonl'
SCENE = r'C:\git_work\callwarden\docs\evidence\t8r01-step1-crash-scene-run1'
TIMEOUT_SEC = 7200  # 2h 上限

os.makedirs(os.path.dirname(LOG), exist_ok=True)

env = dict(os.environ)
env['RUST_BACKTRACE'] = 'full'

proc = subprocess.Popen(
    ['cargo', 'test', '--lib'],
    cwd=ROOT, env=env,
    stdout=open(LOG, 'w', buffering=1, encoding='utf-8', errors='replace'),
    stderr=subprocess.STDOUT,
)

mem_samples = []
stop_flag = threading.Event()

def sample_mem():
    while not stop_flag.is_set():
        try:
            out = subprocess.run(
                ['powershell', '-NoProfile', '-Command',
                 "Get-Process cargo,rustc,cw-daemon -ErrorAction SilentlyContinue | "
                 "Select-Object Id,ProcessName,@{n='rss_mb';e={[math]::Round($_.WorkingSet64/1MB,1)}} | "
                 "ConvertTo-Json -Compress"],
                capture_output=True, text=True, timeout=15)
            rec = {'ts': time.time(), 'procs': json.loads(out.stdout) if out.stdout.strip() else []}
        except Exception as e:
            rec = {'ts': time.time(), 'err': str(e)[:100]}
        mem_samples.append(rec)
        with open(MEM, 'a', encoding='utf-8') as f:
            f.write(json.dumps(rec, ensure_ascii=False) + '\n')
        stop_flag.wait(10)

t0 = time.time()
sampler = threading.Thread(target=sample_mem, daemon=True)
sampler.start()

try:
    rc = proc.wait(timeout=TIMEOUT_SEC)
except subprocess.TimeoutExpired:
    proc.kill()
    rc = 'TIMEOUT_KILLED'

elapsed = time.time() - t0
stop_flag.set()
sampler.join(timeout=5)

# 崩溃/hang 现场留存
scene = {
    'exit_code': rc,
    'elapsed_sec': round(elapsed, 1),
    'finished_at': datetime.datetime.now().isoformat(),
    'log_lines': sum(1 for _ in open(LOG, encoding='utf-8', errors='replace')),
    'mem_samples': len(mem_samples),
    'peak_rss_mb': max(
        (p.get('rss_mb', 0) for s in mem_samples for p in (s.get('procs') or []) if isinstance(p, dict)),
        default=0),
}
if rc not in (0,):
    # 非零退出 = 崩溃/失败：保存日志尾部 + 内存曲线尾部
    with open(LOG, encoding='utf-8', errors='replace') as f:
        tail = f.readlines()[-200:]
    scene['log_tail'] = ''.join(tail)
with open(SCENE + '.json', 'w', encoding='utf-8') as f:
    json.dump(scene, f, ensure_ascii=False, indent=1)

print(json.dumps(scene, ensure_ascii=False, indent=1))
