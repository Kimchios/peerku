# Deployment

## Local stack (Docker Compose)

`just up` builds the images and starts everything in [`infra/compose/compose.yaml`](../../infra/compose/compose.yaml):

```mermaid
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#FBE4DE','primaryBorderColor':'#D9482B','primaryTextColor':'#1B1B1F','lineColor':'#4A4A52','secondaryColor':'#FAF7F2','tertiaryColor':'#FAF7F2'}}}%%
flowchart TB
    host[host :7443 / :7444 / :5432 / :9090 / :3000]
    subgraph net [compose network]
        subgraph atlas [atlas]
            gwa[gateway-atlas] --- vola[(volume edge-atlas)] --- eda[edge-atlas]
        end
        subgraph droplet [droplet]
            gwd[gateway-droplet] --- vold[(volume edge-droplet)] --- edd[edge-droplet]
        end
        gwa <-.-> gwd
        eda & edd --> identity & keys & conversations & messaging
        identity & keys & conversations & messaging --> postgres[(postgres)]
        prom[prometheus] -.-> gwa & gwd & identity
        graf[grafana] --> prom
        otel[otel-collector]
    end
    host --> gwa & gwd
```

- The two gateway nodes form one Erlang cluster (`gateway@atlas`, `gateway@droplet`) and share device presence through `pg`.
- A gateway and its edge-agent communicate through a **named volume** holding the Unix socket. Both images run as uid `10001` so file permissions line up.
- Only gateway ports (`7443`, `7444`) and loopback-bound Postgres, Prometheus and Grafana are published. The Rust services are reachable only on the compose network, over mTLS.
- `just up-obs` adds Prometheus, Grafana (dashboard "Peerku overview") and an OpenTelemetry Collector, and turns on trace export.

Everything in the stack uses development credentials from `infra/compose/.env.example`. None of them are secrets.

## Production

Production runs on one shared server with the same shape: two gateway nodes with their edge-agents, the four services and Postgres, plus HAProxy on the public port and Prometheus and Grafana on the loopback. Every fact about it (users, ports, quadlets, certificates, deploys, backups, operations) is in `CONF.md` at the repo root.
