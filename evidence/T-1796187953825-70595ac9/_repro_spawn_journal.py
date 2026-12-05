"""脱离 pytest 的独立 spawn 复现：8 进程 x 50 次 append（journal_store 搬移后）。"""
import os
import sys
import multiprocessing as mp


def worker(db_path, wid, count):
    sys.path.insert(0, r"C:\git_work\callwarden")
    import _editable_rebind
    _editable_rebind.rebind_callwarden_mapping()
    from callwarden.cli.journal import append_event
    for i in range(count):
        append_event(event="claim_ok", run_id=f"run-w{wid:02d}",
                     task_id=f"T-{wid:02d}-{i:03d}",
                     detail=f"worker {wid} item {i}", db_path=db_path)


if __name__ == "__main__":
    sys.path.insert(0, r"C:\git_work\callwarden")
    import _editable_rebind
    _editable_rebind.rebind_callwarden_mapping()
    db = os.path.join(os.environ["TEMP"], "journal-repro", "run-journal.db")
    if os.path.exists(db):
        os.remove(db)
    procs = [mp.Process(target=worker, args=(db, w, 10)) for w in range(8)]
    for p in procs:
        p.start()
    for p in procs:
        p.join(60)
    print("exitcodes:", [p.exitcode for p in procs])
    from callwarden.cli.journal import list_events
    rows = list_events(db_path=db)
    print("rows:", len(rows))
