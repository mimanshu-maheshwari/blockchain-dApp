# Prometheus configuration

`prometheus.yml` configures local metrics scraping for the Besu development network. Prometheus data is runtime state and is intentionally ignored.

Prerequisites: Docker with the repository Compose files.

```bash
./setup.sh init
./setup.sh up
./setup.sh status
```

The generated Compose file includes Prometheus and generates scrape targets for every validator and RPC node. Validate it with `docker compose -f compose.generated.yaml config --quiet`.

Keep `prometheus-data/` local; do not commit metric databases or logs.
