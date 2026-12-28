#!/bin/bash
# Already in a machine made for the occasion, with a small shop database and a shell that was used before. All of it is
# removed at the end. Needs vx and already on the PATH, and VIRTAX_API and VIRTAX_API_KEY.
set -euo pipefail
for needed in vx already; do
    command -v $needed >/dev/null || { echo "$needed is not on the PATH" >&2; exit 1; }
done
: "${VIRTAX_API:?says where the cluster is}" "${VIRTAX_API_KEY:?is needed}"
here=$(mktemp -d)
network='' disk='' machine=''
clean() {
    [ -z "$network" ] || for machine in $(vx machine list --network "$network" | grep -oE 'mch_[0-9a-f]+' | sort -u); do
        vx machine stop "$machine" --force >/dev/null 2>&1 || true
        vx machine remove "$machine" --disks boot >/dev/null 2>&1 || vx machine remove "$machine" >/dev/null 2>&1 || true
    done
    # Its disk, when it never came to a machine; and the points of copies, which are named after the machine they are of.
    [ -z "$disk" ] || vx disk remove "$disk" >/dev/null 2>&1 || true
    [ -z "$machine" ] || for point in $(vx point list | grep -F "$machine-already-" | grep -oE '\b[a-z]+_[0-9a-f]{16,}' | grep -vE '^(mch|dsk|net)_' | sort -u); do
        vx point remove "$point" >/dev/null 2>&1 || true
    done
    [ -z "$network" ] || vx network remove "$network" >/dev/null 2>&1 || true
    rm -rf "$here"
}
trap clean EXIT

echo "Making a machine..."
disk=$(vx disk from-image docker.io/library/python:3.12-slim --name already-try | grep -oE 'dsk_[0-9a-f]+' | head -1)
vx disk wait "$disk" >/dev/null
network=$(vx network create --name already-try | grep -oE 'net_[0-9a-f]+' | head -1)
machine=$(vx machine create "$disk" --name already-try --cpus 2 --memory 1G --net "eth0=$network" -- sleep infinity |
    grep -oE 'mch_[0-9a-f]+' | head -1)
until vx machine exec "$machine" -- true >/dev/null 2>&1; do sleep 0.2; done

cat > "$here/restore.py" <<'E'
import random, sqlite3
db = sqlite3.connect("shop.db"); random.seed(1)
db.execute("drop table if exists orders"); db.execute("create table orders (id integer primary key, cents int, day text)")
db.executemany("insert into orders (cents, day) values (?, ?)",
               ((random.randrange(100, 90000), f"2026-{random.randrange(1, 13):02}-{random.randrange(1, 29):02}") for _ in range(1_000_000)))
db.commit(); print("shop.db restored: 1000000 orders")
E
cat > "$here/migrate.py" <<'E'
import sqlite3
db = sqlite3.connect("shop.db"); vat = lambda cents, day: round(cents * (0.075 if day >= "2026-02" else 0.05))
db.create_function("vat", 2, vat)
db.execute("alter table orders add column vat int"); db.execute("update orders set vat = vat(cents, day)")
for index in ("day", "vat", "cents"): db.execute(f"create index by_{index} on orders ({index}, id)")
db.commit(); db.execute("vacuum")
print("migrated", db.execute("select count(vat) from orders").fetchone()[0], "orders, vat total", db.execute("select sum(vat) from orders").fetchone()[0] / 100)
E
cat > "$here/report.py" <<'E'
import sqlite3
db = sqlite3.connect("shop.db")
for _ in range(6): rows = db.execute("select substr(day, 1, 7) month, count(*), sum(vat) from orders group by month order by month").fetchall()
print("report:", len(rows), "months, best", max(rows, key=lambda row: row[2])[0])
E
for file in restore migrate report; do
    vx machine fs write "$machine" "/root/$file.py" --input "$here/$file.py" >/dev/null
done
printf '%s\n' 'cd /root' 'python3 restore.py' 'python3 migrate.py' 'python3 report.py' 'cd /root' |
    vx machine fs write "$machine" /root/.bash_history >/dev/null
vx machine fs write "$machine" /root/.bashrc >/dev/null <<< 'cd /root; PS1="shop# "'

cat <<'E'

A shop's database is to be restored, migrated and reported on. Wait a few seconds at the prompt: in grey stands the
command you would give next, and how it went. The right arrow takes it, Enter runs it: it has already run.
Any other command works as ever. Ctrl-D ends it, and removes the machine.

E
XDG_STATE_HOME="$here" already "$machine" || true
