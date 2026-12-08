# deploy

Production on the shared server. What runs and how is `CONF.md`; how a change gets here is `GIT.md`.

| Path | What | Installed by |
| --- | --- | --- |
| `setup/server.sh` | Root, once: the `peerku` user, its key, linger, the firewall rule for 7443 | `just server-root` |
| `setup/user.sh` | The peerku side: secrets and certificates once, then config, quadlets, units and `deploy.sh` every run | `just server-setup` |
| `certs/gen-prod-certs.sh` | The gateway CA and certificate, the internal CA and leaves | `setup/user.sh` |
| `quadlet/` | Every container, volume and the network | `setup/user.sh` |
| `haproxy/haproxy.cfg` | The public endpoint | `setup/user.sh` |
| `postgres/pg_hba.conf` | Passwords on every connection | `setup/user.sh` |
| `backup/` | Nightly dump, the R2 copy, failure alerts | `setup/user.sh` |
| `deploy.sh` | The only thing CI's key can run: builds the images from a commit and rolls them out | `setup/user.sh` (mode 500) |

Nothing here is changed on the server by a deploy: a pull request that edits these files reaches production only when someone runs `just server-setup`.
