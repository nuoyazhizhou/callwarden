# -*- coding: utf-8 -*-
"""G-2 复现实验：WAL 模式下 autocommit 读 vs BEGIN IMMEDIATE 读是否相悖

模拟 T10 场景：
- conn_daemon（模拟 daemon 单连接，WAL + busy_timeout，长期存活）
- conn_writer（模拟 tester/Python 侧写入 task.report，落 WAL 不 checkpoint）
- 观测：writer 提交后，daemon 连接 autocommit 读 vs BEGIN IMMEDIATE 读是否一致
"""
import sqlite3, os, tempfile, sys

DB = os.path.join(tempfile.gettempdir(), 'g2_repro.db')
for suffix in ('', '-wal', '-shm'):
    if os.path.exists(DB + suffix):
        os.remove(DB + suffix)

# 初始化（模拟 daemon 启动：WAL + busy_timeout）
daemon = sqlite3.connect(DB, timeout=5)
daemon.execute('PRAGMA journal_mode=WAL')
daemon.execute('PRAGMA busy_timeout=5000')
daemon.execute('CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT)')
daemon.execute("INSERT INTO tasks VALUES ('T1', 'in_progress')")
daemon.commit()
print('init: journal_mode =', daemon.execute('PRAGMA journal_mode').fetchone()[0])

def read_autocommit(conn, label):
    v = conn.execute("SELECT status FROM tasks WHERE id='T1'").fetchone()[0]
    print(f'  [{label}] autocommit read -> {v}')
    return v

def read_immediate(conn, label):
    cur = conn.cursor()
    cur.execute('BEGIN IMMEDIATE')
    v = cur.execute("SELECT status FROM tasks WHERE id='T1'").fetchone()[0]
    cur.execute('COMMIT')
    print(f'  [{label}] BEGIN IMMEDIATE read -> {v}')
    return v

# ---- 场景 1：writer 提交后（无前置读） ----
print('\n== 场景 1: daemon 无前置读，writer 直接写 ==')
writer = sqlite3.connect(DB, timeout=5)
writer.execute('PRAGMA journal_mode=WAL')
writer.execute("UPDATE tasks SET status='review' WHERE id='T1'")
writer.commit()
writer.close()
print('writer committed (WAL, no checkpoint)')
read_autocommit(daemon, 's1')
read_immediate(daemon, 's1')

# ---- 场景 2：daemon 先做一次读（模拟 check_dedup/workspace 解析），writer 再写 ----
print('\n== 场景 2: daemon 先读一次，writer 写，daemon 再读 ==')
daemon.execute("UPDATE tasks SET status='in_progress' WHERE id='T1'")
daemon.commit()
read_autocommit(daemon, 's2-before')
writer = sqlite3.connect(DB, timeout=5)
writer.execute('PRAGMA journal_mode=WAL')
writer.execute("UPDATE tasks SET status='review' WHERE id='T1'")
writer.commit()
writer.close()
print('writer committed')
read_autocommit(daemon, 's2-after')
read_immediate(daemon, 's2-after')

# ---- 场景 3：daemon 挂起读事务（游标未消费）时 writer 写 ----
print('\n== 场景 3: daemon 挂起未消费游标，writer 写，daemon BEGIN IMMEDIATE ==')
daemon.execute("UPDATE tasks SET status='in_progress' WHERE id='T1'")
daemon.commit()
pending = daemon.execute("SELECT status FROM tasks WHERE id='T1'")
print('  pending cursor fetched one row:', pending.fetchone())
writer = sqlite3.connect(DB, timeout=5)
writer.execute('PRAGMA journal_mode=WAL')
writer.execute("UPDATE tasks SET status='review' WHERE id='T1'")
writer.commit()
writer.close()
print('writer committed (pending cursor NOT reset)')
try:
    read_immediate(daemon, 's3')
except sqlite3.OperationalError as e:
    print('  [s3] BEGIN IMMEDIATE error:', e)
pending.close()
read_autocommit(daemon, 's3-after-reset')

# ---- 场景 4：显式读事务挂起（BEGIN 然后 SELECT 不提交），writer 写 ----
print('\n== 场景 4: daemon 显式读事务挂起，writer 写 ==')
daemon.execute("UPDATE tasks SET status='in_progress' WHERE id='T1'")
daemon.commit()
cur = daemon.cursor()
cur.execute('BEGIN')
cur.execute("SELECT status FROM tasks WHERE id='T1'").fetchone()
print('  read tx open (snapshot pinned)')
writer = sqlite3.connect(DB, timeout=5)
writer.execute('PRAGMA journal_mode=WAL')
writer.execute("UPDATE tasks SET status='review' WHERE id='T1'")
writer.commit()
writer.close()
print('writer committed')
try:
    cur.execute("SELECT status FROM tasks WHERE id='T1'")
    print('  [s4] read tx (pinned snapshot) ->', cur.fetchone()[0])
except sqlite3.OperationalError as e:
    print('  [s4] read tx error:', e)
try:
    cur.execute('COMMIT')
except Exception:
    pass
read_immediate(daemon, 's4-after')

daemon.close()
print('\nDONE')
