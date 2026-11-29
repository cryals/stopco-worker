# Deployment

The reference mesh contains five nodes, but the config supports other sizes. Quorum is calculated as `floor(total / 2) + 1`. Five nodes require three votes.

## Network layer

1. Configure WireGuard on every node.
2. Assign each node a unique `/32` in `AllowedIPs`.
3. Open `8787` only to WireGuard peers.
4. Do not publish the listener on `0.0.0.0`.
5. Add redundant links through PL and SE if DE may be blocked by the operator's network.

A public `IP:8787` listener is not required. The listener should look like this:

```text
LISTEN 10.200.0.1:8787
```

## systemd

The `deploy/stopco-worker-worker.service` unit includes:

- `User=stopco-worker` and `Group=stopco-worker`;
- empty `CapabilityBoundingSet` and `AmbientCapabilities`;
- `NoNewPrivileges=true`;
- `ProtectSystem=strict`, `ProtectHome=true`, and `PrivateTmp=true`;
- `RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6`;
- `SystemCallFilter=@system-service`;
- `TasksMax=96`, `MemoryMax=128M`, and `CPUQuota=50%`.

Credentials are loaded through `LoadCredential`. Config and credentials are owned by `stopco-worker` and have `0600` permissions.

## Rollout

When upgrading the gossip or commands protocol, stop all workers while replacing files. Mixing incompatible versions in one mesh is unsafe.

```bash
# On each node
sudo systemctl stop stopco-worker

# Install the signed binary
sudo ./deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials ./stopco-worker.sig
```

The installer restarts the service. After all nodes are running, wait for a new leader term and check `/status`.

## Rollback

Before upgrading, save:

```bash
sudo cp -a /usr/local/bin/stopco-worker /root/stopco-worker.previous
sudo cp -a /etc/systemd/system/stopco-worker.service /root/stopco-worker.service.previous
sudo cp -a /etc/stopco-worker /root/stopco-worker-config.previous
```

To roll back, restore the files, run `systemctl daemon-reload`, and restart the service. Election state can be retained: a higher term is safer than an old one.

## Mesh verification

```bash
# On each node
systemctl is-active stopco-worker
systemctl is-enabled stopco-worker
sha256sum /usr/local/bin/stopco-worker
ss -ltnp | grep ':8787'

# From each node to every target
curl --cacert ca.pem --cert client-cert.pem --key client-key.pem \
  https://10.200.0.3:8787/health
```

To verify the identity boundary, also send an ingest request:

- own certificate and own `node`: `200`;
- another node's certificate with the source node's own IP: `403`;
- own certificate with another node's `node`: `403`;
- no certificate or an untrusted certificate: TLS error.

## Failover check

Stop the leader, wait for a new `became leader` event, then start the old node. The higher-priority node should reclaim leadership through preemption. After the test, all services should be active and enabled.
