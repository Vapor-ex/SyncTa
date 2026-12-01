"""End-to-end test of a running SyncTa server, acting like an Apple device.

Talks HTTPS with strict certificate checking against SyncTa's own CA, exactly as iOS/macOS would
(Python 3.13+ also enforces the Authority Key Identifier and other RFC 5280 rules).

Usage:  python tests/e2e.py [path\\to\\SyncTa.exe]
Env:    SYNCTA_E2E_HOST   host to connect to (default: localhost; use <pc>.local to test name resolution)
        SYNCTA_E2E_SKIP_CLIPBOARD=1   skip clipboard checks (headless CI sessions may have no clipboard)
"""
import hashlib
import json
import os
import ssl
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
import uuid

EXE = sys.argv[1] if len(sys.argv) > 1 else os.path.join("target", "release", "SyncTa.exe")
cfg = json.load(open(os.path.join(os.environ["APPDATA"], "SyncTa", "config.json"), encoding="utf-8"))
host = os.environ.get("SYNCTA_E2E_HOST", "localhost")
base = f"https://{host}:{cfg['https_port']}/api/v1"
work = tempfile.mkdtemp(prefix="syncta-e2e-")

der = urllib.request.urlopen(f"http://127.0.0.1:{cfg['setup_port']}/ca.cer").read()
ca_pem = os.path.join(work, "ca.pem")
open(ca_pem, "w").write(ssl.DER_cert_to_PEM_cert(der))
ctx = ssl.create_default_context(cafile=ca_pem)
ctx.verify_flags |= ssl.VERIFY_X509_STRICT


def call(method, path, data=None, headers=None, token=None):
    h = {"Authorization": "Bearer " + (cfg["token"] if token is None else token), **(headers or {})}
    req = urllib.request.Request(base + path, data=data, method=method, headers=h)
    try:
        with urllib.request.urlopen(req, context=ctx, timeout=30) as r:
            return r.status, r.read(), dict(r.headers)
    except urllib.error.HTTPError as e:
        return e.code, e.read(), dict(e.headers)


failed = []


def check(name, cond, detail=""):
    print(f"  {'PASS' if cond else 'FAIL'}  {name}  {detail}")
    if not cond:
        failed.append(name)


print(f"server: {base}")
print("connection")
s, body, _ = call("GET", "/ping")
check("ping over strict TLS", s == 200 and json.loads(body).get("app") == "syncta", body.decode()[:80])
check("missing token rejected", call("GET", "/ping", token="")[0] == 401)
check("wrong token rejected", call("GET", "/ping", token="wrong")[0] == 401)

print("clipboard")
if os.environ.get("SYNCTA_E2E_SKIP_CLIPBOARD") == "1":
    print("  SKIP  clipboard checks (SYNCTA_E2E_SKIP_CLIPBOARD=1)")
else:
    # Save the user's clipboard text first and always restore it: this test is also run on real machines.
    s, saved_clip, _ = call("GET", "/clipboard")
    saved_clip = saved_clip if s == 200 else None
    try:
        text = "Hello from iPhone 你好 ✨ café\nline 2"
        s, body, _ = call("POST", "/clipboard", text.encode("utf-8"), {"Content-Type": "text/plain; charset=utf-8"})
        if s == 500:
            print(f"  SKIP  clipboard unavailable in this session: {body.decode()[:80]}")
        else:
            check("phone -> Windows (text body)", s == 204, f"[{s}]")
            s, body, _ = call("GET", "/clipboard")
            check("Windows -> phone, identical Unicode", body.decode("utf-8").replace("\r\n", "\n") == text)
            body = json.dumps({"text": "json ✓"}).encode()
            s, _, _ = call("POST", "/clipboard", body, {"Content-Type": "application/json"})
            check("phone -> Windows (JSON body)", s == 204 and call("GET", "/clipboard")[1].decode() == "json ✓")
    finally:
        if saved_clip is not None:
            call("POST", "/clipboard", saved_clip, {"Content-Type": "text/plain; charset=utf-8"})
            print("  (clipboard text restored)")
        else:
            print("  (clipboard held no shareable text before the test; it now holds test text)")

print("files")
payload = os.urandom(300_000)
boundary = uuid.uuid4().hex
form = (
    f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="syncta-e2e-照片.bin"\r\n'
    "Content-Type: application/octet-stream\r\n\r\n"
).encode() + payload + f"\r\n--{boundary}--\r\n".encode()
s, body, _ = call("POST", "/files", form, {"Content-Type": f"multipart/form-data; boundary={boundary}"})
res = json.loads(body) if s == 200 else {}
saved = [os.path.join(res.get("folder", ""), n) for n in res.get("saved", [])]
check("multipart upload", s == 200 and len(saved) == 1, json.dumps(res.get("saved"), ensure_ascii=False))
if saved:
    check("content intact", hashlib.sha256(open(saved[0], "rb").read()).digest() == hashlib.sha256(payload).digest())
s, body, _ = call("POST", "/files?name=../../escape-test.txt", b"raw body")
res2 = json.loads(body) if s == 200 else {}
check("raw upload, traversal neutralised", res2.get("saved") == ["escape-test.txt"], str(res2.get("saved")))
heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic" + os.urandom(2048)
s, body, _ = call("POST", "/files?name=IMG_E2E", heic, {"Content-Type": "application/octet-stream"})
res3 = json.loads(body) if s == 200 else {}
check("photo without extension gets .heic", res3.get("saved") == ["IMG_E2E.heic"], str(res3.get("saved")))
s, body, _ = call("POST", "/files?name=empty.jpg", b"")
check("empty upload rejected", s == 400, f"[{s}] {body.decode()[:40]}")
for r in (res2, res3):
    saved += [os.path.join(r.get("folder", ""), n) for n in r.get("saved", [])]
for f in saved:
    os.remove(f)

print("queue")
name = "e2e-報告.txt"
src = os.path.join(work, name)
open(src, "w", encoding="utf-8").write("queued from Windows ✓")
subprocess.run([EXE, "send", src], check=True)
s, body, _ = call("GET", "/queue")
check("listed", name in [i["name"] for i in json.loads(body)])
s, body, _ = call("GET", "/queue/" + urllib.parse.quote(name))
check("download", s == 200 and body.decode("utf-8") == "queued from Windows ✓")
check("delete", call("DELETE", "/queue/" + urllib.parse.quote(name))[0] == 204)
check("gone after delete", name not in [i["name"] for i in json.loads(call("GET", "/queue")[1])])
check("traversal blocked", call("GET", "/queue/" + urllib.parse.quote("..\\..\\config.json"))[0] == 404)

print("FAILED: " + ", ".join(failed) if failed else "ALL PASSED")
sys.exit(1 if failed else 0)
