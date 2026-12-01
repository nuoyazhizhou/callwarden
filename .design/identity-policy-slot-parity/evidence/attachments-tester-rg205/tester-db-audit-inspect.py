# inspect the single row whose payload contains unquoted substring identity_policies
import sqlite3, json

p = r'C:/Users/wanpi/.callwarden/callwarden.db'
db = sqlite3.connect(f'file:{p}?mode=ro', uri=True)
rows = db.execute(
    'SELECT task_id, revision, envelope_payload FROM task_contract_revisions '
    'WHERE envelope_payload LIKE ?',
    ('%identity_policies%',),
).fetchall()
for task_id, rev, payload in rows:
    idx = payload.find('identity_policies')
    print('task_id:', task_id, 'revision:', rev)
    print('context:', payload[max(0, idx-120):idx+180])
    parsed = json.loads(payload)
    keys = sorted(parsed.keys()) if isinstance(parsed, dict) else type(parsed).__name__
    print('top-level keys:', keys)
    has_key = isinstance(parsed, dict) and 'identity_policies' in parsed
    print('has top-level identity_policies JSON key:', has_key)
