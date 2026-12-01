# tester replay of control query for AC-6 (read-only)
import sqlite3

p = r'C:/Users/wanpi/.callwarden/callwarden.db'
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
c_single = db.execute(
    'SELECT COUNT(*) FROM task_contract_revisions '
    'WHERE envelope_payload LIKE ?',
    ('%"identity_policy"%',),
).fetchone()[0]
c_array_like = db.execute(
    'SELECT COUNT(*) FROM task_contract_revisions '
    'WHERE envelope_payload LIKE ?',
    ('%identity_policies%',),
).fetchone()[0]
print('control rows containing singular identity_policy key:', c_single)
print('control rows containing substring identity_policies (unquoted):', c_array_like)
