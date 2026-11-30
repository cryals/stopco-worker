# Simple setup

This page is for a first installation. You do not need to build Rust code or understand every internal term. You need a Linux server with Ubuntu 22.04 or newer, root access, and about 15 minutes.

If something goes wrong, start with [common errors](#common-errors).

## What we are setting up

One `stopco-worker` will monitor the server, send Telegram messages, and run a daily Speedtest. For a multi-node network, use the same file format and add more `[[nodes]]` blocks.

## Step 1. Download the release

On the server:

```bash
VERSION=v0.6.1
curl -fLO "https://github.com/cryals/stopco-worker/releases/download/${VERSION}/stopco-worker"
curl -fLO "https://github.com/cryals/stopco-worker/releases/download/${VERSION}/stopco-worker.sig"
chmod +x stopco-worker
```

Check that the binary runs:

```bash
./stopco-worker --version
```

Expected output:

```text
stopco-worker 0.6.1
```

## Step 2. Download the installer and public key

```bash
git clone https://github.com/cryals/stopco-worker.git
cd stopco-worker
git checkout "$VERSION"
cd ..
```

Verify the binary signature:

```bash
openssl pkeyutl -verify -pubin \
  -inkey stopco-worker/deploy/release-signing.pub -rawin \
  -in stopco-worker -sigfile stopco-worker.sig
```

You should see `Signature Verified Successfully`.

## Step 3. Create certificates

Certificates let nodes trust each other. Run:

```bash
./stopco-worker/deploy/generate-pki.sh /root/stopco-pki
```

The command creates:

- `ca.pem`: the public certificate authority certificate;
- `ca.key`: the secret CA key, never share it;
- `clients/HOME-1`, `clients/HOME-2`, and other node certificate directories.

Use `HOME-1` for the first node and `HOME-2` for the second.

## Step 4. Get Telegram IDs

Message a bot that reports user and chat IDs, such as `@RawDataBot`, and send `/start`.

You need two numbers:

- `chat_id`: your private chat ID. It is usually the same as `user_id` in a private chat.
- `user_id`: your personal ID.

In a group, `chat_id` is negative. `/speedtest` permission is still checked per user, so an allowed group does not grant command access to every member.

Do not send tokens, passwords, or private keys to the bot.

## Step 5. Copy the minimal config

```bash
cp stopco-worker/deploy/config.minimal.toml config.toml
```

Open it:

```bash
nano config.toml
```

Fill in the required values:

```toml
node_name = "HOME-1"
public_api_url = "https://xray.example.com/api/v1/public/proxies"
alert_chat_id = 123456789
authorized_chat_ids = [123456789]
authorized_user_ids = [123456789]

[[nodes]]
key = "HOME-1"
ip = "203.0.113.10"
wg_ip = "10.8.0.1"
client_cert_sha256 = "1111111111111111111111111111111111111111111111111111111111111111"
priority = 10

[updates]
enabled = true
```

Meaning of each line:

| Line | What to enter |
| --- | --- |
| `node_name` | This node's key. Keep `HOME-1` for the first node |
| `public_api_url` | Your Xray Checker API URL. It must start with `https://` |
| `alert_chat_id` | Chat that receives incident alerts |
| `authorized_chat_ids` | Chat allowed to use `/status` and `/speedtest` |
| `authorized_user_ids` | Your personal Telegram ID |
| `ip` | Server public IP |
| `wg_ip` | Private WireGuard IP, for example `10.8.0.1` |
| `client_cert_sha256` | Fingerprint of this node's certificate |
| `priority` | Unique number. Lower values become leader first |

You can omit `node_ip`, `coordinator_url`, and `listen_addr`. Worker derives them from the local node's `ip` and `wg_ip`.

## Step 6. Paste the fingerprint

A fingerprint is a 64-character certificate identifier. For the first node:

```bash
openssl x509 \
  -in /root/stopco-pki/clients/HOME-1/client-cert.pem \
  -outform DER | sha256sum
```

Copy the long string without the trailing `-` and replace `1111...`:

```toml
client_cert_sha256 = "your_fingerprint"
```

Do not hash the PEM file. The DER certificate is required.

## Step 7. Check the config before installation

```bash
./stopco-worker check --config config.toml
```

A valid config prints:

```text
Configuration OK
Node: HOME-1 (...)
Listen address: 10.8.0.1:8787
Mesh nodes: 1
Automatic updates: enabled
Telegram access: 1 chat(s), 1 user(s)
```

The command does not start anything or change files. It only validates the config.

If Worker reports an error, fix the named field and run `check` again.

## Step 8. Prepare credentials

```bash
mkdir -p credentials/HOME-1
cp /root/stopco-pki/clients/HOME-1/ca.pem credentials/HOME-1/
cp /root/stopco-pki/clients/HOME-1/client-cert.pem credentials/HOME-1/
cp /root/stopco-pki/clients/HOME-1/client-key.pem credentials/HOME-1/
cp /root/stopco-pki/clients/HOME-1/server-cert.pem credentials/HOME-1/
cp /root/stopco-pki/clients/HOME-1/server-key.pem credentials/HOME-1/
install -m 600 /dev/null credentials/HOME-1/telegram-token
nano credentials/HOME-1/telegram-token
chmod 600 credentials/HOME-1/*
```

Paste the token into the opened file and save it. This keeps the token out of shell history and creates the file with mode `0600` immediately.

`@BotFather` provides `telegram-token` when you create a bot. Do not put the token in `config.toml` or send it in chat.

## Step 9. Install Worker

```bash
sudo ./stopco-worker/deploy/install.sh worker \
  ./stopco-worker ./config.toml ./credentials/HOME-1 ./stopco-worker.sig
```

The installer will:

- verify the binary signature and version;
- validate the config with `check`;
- create the `stopco-worker` user;
- set `0600` permissions;
- start the service and update timer;
- restore the previous version if the health check fails.

## Step 10. Verify the result

```bash
systemctl status stopco-worker --no-pager
systemctl list-timers stopco-worker-update.timer --no-pager
journalctl -u stopco-worker -n 30 --no-pager
```

Look for:

```text
starting coordinator
coordinator mTLS API listening
proxy API refreshed
```

Send `/start` and then `/status` to the bot. If it does not respond, check `telegram-token` and the logs.

## Common errors

### `node_name is not present in [[nodes]]`

`node_name` does not match any `key`. Fix the typo or add the missing `[[nodes]]` block.

### `client_cert_sha256 must contain exactly 64 hexadecimal characters`

You copied the wrong value. Repeat Step 6 and copy the long string after the two spaces.

### `listen_addr must use the local WireGuard IP`

Remove `listen_addr`. Worker will use `wg_ip:8787` automatically.

### `authorized_user_ids is empty`

Add your personal Telegram ID. Chat ID and user ID are separate fields, even when the numbers match in a private chat.

### `public_api_url must be a valid HTTPS URL`

Check the URL. It must start with `https://` and must not contain a username or password.

### `stale_after_secs must be at least heartbeat_interval_secs`

Increase `stale_after_secs` or remove both fields to use the defaults `15` and `45`.

### `without control characters` or `port 0`

An invisible character may have been pasted from a messenger. Delete the line and type it again without copied formatting. For URLs, use a normal port such as `443`, not `0`.

### The service runs but the bot is silent

Check:

1. `telegram-token` exists in credentials and has mode `0600`.
2. The bot is not blocked.
3. You messaged the correct bot.
4. `authorized_user_ids` contains your ID.

## Add a second node

The full WireGuard and join-bundle procedure is in [Add a node](adding-node.md). In short:

1. Create certificates for `HOME-2`.
2. Run `stopco-worker node add`.
3. Copy the updated configs to every node.
4. Configure WireGuard.
5. Restart Worker on every node.
6. Check `/status`.

## Useful defaults

| Field | Value |
| --- | --- |
| `mode` | `worker` |
| `node_ip` | Local node's `ip` |
| `coordinator_url` | `https://<wg_ip>:8787` |
| `listen_addr` | `<wg_ip>:8787` |
| `state_dir` | `/var/lib/stopco-worker` |
| `heartbeat_interval_secs` | `15` |
| `stale_after_secs` | `45` |
| `speedtest_daily_limit` | `20` |
| `speedtest.binary` | `/usr/local/bin/speedtest` |
| `speedtest.nightly_msk` | `true` |
| `updates.enabled` | `true` |
| `services` | `rw-core` process and TCP `127.0.0.1:443` |
| `tunnels` | Empty list |

See [Configuration](configuration.md) for the full reference.
