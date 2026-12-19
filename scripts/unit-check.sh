#!/usr/bin/env bash
# Checks deploy/'s systemd units on a real systemd, in Docker: that they
# verify, that kite starts its fetch service and fetches through it, that
# stopping kite stops it, and that the fetch service's wall holds: with
# private addresses allowed in kite, it still can't reach this machine or
# a private network, while the same binary outside the unit can.
#
#   deploy/build.sh && scripts/unit-check.sh ./kite
#
# It needs a privileged container (systemd runs inside it), so it isn't
# part of check.sh.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bin="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
name=kite-unit-check
docker rm -f "$name" >/dev/null 2>&1 || true
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT

docker run -d --name "$name" --privileged \
    -v "$bin":/b/kite:ro -v "$root/deploy":/d:ro redhat/ubi9-init >/dev/null
sleep 5
docker exec -i "$name" bash -s <<'IN'
set -uo pipefail
ok() { echo "ok   $1"; }
fail() { echo "FAIL $1"; journalctl -u kite -u kite-fetch --no-pager -o cat | tail -20; exit 1; }

useradd --system --no-create-home --shell /sbin/nologin kite
useradd --system --no-create-home --shell /sbin/nologin kite-fetch
useradd --system --no-create-home --shell /sbin/nologin stranger
install -m 755 /b/kite /usr/local/bin/kite
install -m 644 /d/kite.service /d/kite-fetch.service /etc/systemd/system/
install -d /etc/systemd/system/kite.service.d /etc/kite
install -m 644 /d/kite.service.d/fetch.conf /etc/systemd/system/kite.service.d/
# systemd in a container can't hand kite its credential, so the test reads
# the secret straight from a file kite owns.
printf '[Service]\nEnvironment=KITE_OWNER=me\nLoadCredential=\nEnvironment=KITE_PROXY_SECRET_FILE=/etc/kite/proxy-secret\n' \
    >/etc/systemd/system/kite.service.d/test.conf
chmod 644 /etc/systemd/system/kite.service.d/test.conf
openssl rand -hex 32 >/etc/kite/proxy-secret 2>/dev/null || head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' >/etc/kite/proxy-secret
chmod 600 /etc/kite/proxy-secret
chown -R kite:kite /etc/kite
secret=$(cat /etc/kite/proxy-secret)

systemd-analyze verify /etc/systemd/system/kite.service /etc/systemd/system/kite-fetch.service \
    && ok "the units verify" || fail "the units verify"
systemctl daemon-reload
systemctl start kite
sleep 2
systemctl is-active --quiet kite && ok "kite starts" || fail "kite starts"
systemctl is-active --quiet kite-fetch && ok "starting kite starts its fetch service" || fail "the fetch service starts"
[[ $(stat -c '%a %U:%G' /run/kite-fetch/fetch.sock) == "660 kite-fetch:kite-fetch" ]] \
    && ok "its socket is open to its group only" || fail "socket mode: $(stat -c '%a %U:%G' /run/kite-fetch/fetch.sock)"
journalctl -u kite --no-pager -o cat | grep -q "fetching through kite's fetch service" \
    && ok "kite fetches through it" || fail "kite fetches through it"

python3 -m http.server 8080 --bind 127.0.0.1 >/dev/null 2>&1 &
sleep 1
cat >/tmp/ask.py <<'PY'
import json, socket, sys
s = socket.socket(socket.AF_UNIX); s.settimeout(10)
s.connect(sys.argv[1])
s.sendall((json.dumps({"url": sys.argv[2], "max_bytes": 2000, "timeout_ms": 3000,
                       "max_redirects": 0, "private": True}) + "\n").encode())
out = b""
while (b := s.recv(65536)):
    out += b
r = json.loads(out)
print("ok" if "Ok" in r else r["Err"])
PY
runuser -u stranger -- python3 /tmp/ask.py /run/kite-fetch/fetch.sock http://127.0.0.1:8080/ >/dev/null 2>&1 \
    && fail "another user can use the socket" || ok "another user can't use the socket"
for u in http://127.0.0.1:8080/ "http://[::1]:8080/" http://10.0.0.1/ http://100.100.100.100/ \
         http://172.16.0.1/ http://192.168.1.1/ http://169.254.169.254/; do
    # As kite, which joins the kite-fetch group in its unit.
    r=$(runuser -u kite -G kite-fetch -- python3 /tmp/ask.py /run/kite-fetch/fetch.sock "$u") \
        || fail "kite couldn't ask the fetch service"
    [[ -n $r && $r != ok ]] && ok "walled off, private allowed or not: $u ($r)" || fail "reached $u"
done
/usr/local/bin/kite fetch --socket /tmp/open.sock >/dev/null 2>&1 &
sleep 1
[[ $(python3 /tmp/ask.py /tmp/open.sock http://127.0.0.1:8080/) == ok ]] \
    && ok "the same binary outside the unit reaches it" || fail "the control fetch"

api() { curl -s -X "$1" "http://127.0.0.1:8002$2" -H "X-Kite-Proxy-Secret: $secret" \
    -H "X-Tessera-User: me" -H "X-Tessera-Scope: read-write" -H 'content-type: application/json' ${3:+-d "$3"}; }
api PATCH /api/settings '{"http.private_addresses": true, "http.timeout_seconds": 3}' | grep -q '"settings"' \
    || fail "settings: $(api PATCH /api/settings '{}')"
id=$(api POST /api/sources '{"kind": "rss", "name": "Inside", "config": {"url": "http://127.0.0.1:8080/"}}' \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])')
msg=$(api POST "/api/sources/$id/run" | python3 -c 'import json,sys; l=json.load(sys.stdin)["last"]; print(l["ok"], l["message"])')
[[ $msg == "False "* ]] && ok "a kite source on this machine stays unread: $msg" || fail "kite read it: $msg"

systemctl stop kite
sleep 1
systemctl is-active --quiet kite-fetch && fail "stopping kite stops the fetch service" \
    || ok "stopping kite stops the fetch service"
systemctl start kite
sleep 2
systemctl is-active --quiet kite-fetch && ok "starting kite again starts it again" || fail "restart"
IN
