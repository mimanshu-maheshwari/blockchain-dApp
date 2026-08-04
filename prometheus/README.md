# Prometheus configuration

`prometheus.yml` configures local metrics scraping for the Besu development network. Prometheus data is runtime state and is intentionally ignored.

Prerequisites: Docker with the repository Compose files.

```bash
docker compose config --quiet
# when the monitoring service is enabled:
docker compose up -d prometheus
```

Keep `prometheus-data/` local; do not commit metric databases or logs.
