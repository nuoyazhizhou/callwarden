import json
import ssl
import time
import urllib.request

ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
ctx.check_hostname = False
ctx.verify_mode = ssl.CERT_NONE
r = urllib.request.urlopen(
    urllib.request.Request("https://127.0.0.1:6374/health"), timeout=5, context=ctx)
d = json.loads(r.read())
print(json.dumps({
    "pid": d.get("pid"),
    "endpoint": d.get("endpoint"),
    "schema_version": d.get("schema_version"),
    "at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
}, ensure_ascii=False))
