#!/bin/bash
# Makes this Linux host, one that can be spared, a virtax cluster of a single node.
set -euo pipefail
releases=https://storage.googleapis.com/virtax-releases
export VIRTAX_VERSION=${VIRTAX_VERSION:-$(curl -fsSL $releases/releases/latest)}
mkdir -p ~/.ssh && chmod 700 ~/.ssh && chmod go-w ~
ssh-keygen -q -t ed25519 -N '' -f ~/.ssh/id_ed25519
cat ~/.ssh/id_ed25519.pub >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys
sudo systemctl start ssh
ip=$(ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p')
dev=$(ip -4 route get 1.1.1.1 | sed -n 's/.* dev \([^ ]*\).*/\1/p')
IP=$ip DEV=$dev
ssh-keyscan "$ip" >> ~/.ssh/known_hosts 2>/dev/null
ssh -o BatchMode=yes "$USER@$ip" 'sudo -n true && echo ssh ok'
curl -fsSL https://storage.googleapis.com/virtax-releases/install-vx.sh | sh
curl -fsSL https://storage.googleapis.com/virtax-releases/install-virtax-install.sh | sh
cat > cluster.toml <<T
[release]
url = "https://storage.googleapis.com/virtax-releases"
version = "$VIRTAX_VERSION"
[cluster]
ssh = "$USER@$IP"
at = "$IP"
name_servers = ["1.1.1.1", "8.8.8.8"]
[[cluster.ranges]]
name = "ports"
use = "ports"
blocks = ["$IP/32"]
only = [{ from = 30000, to = 32767 }]
[[cluster.ranges]]
name = "hosts"
use = "hosts"
blocks = ["$IP/32"]
[cluster.worker]
outside = "$DEV"
[[control]]
name = "ctl-0"
[[worker]]
name = "worker-0"
[worker.storage.pools.local]
file = "${POOL:-/var/lib/virtax/pool.img}"
size = "${POOL_SIZE:-20GiB}"
[[ingress]]
name = "ingress-0"
addresses = ["$IP"]
T
./virtax-install up cluster.toml
echo "$IP" > .virtax-state/at
# Docker's firewall lets nothing through unless told.
if sudo iptables -L DOCKER-USER >/dev/null 2>&1; then
    sudo iptables -I DOCKER-USER -s 10.64.0.0/10 -j ACCEPT
    sudo iptables -I DOCKER-USER -d 10.64.0.0/10 -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT
fi
