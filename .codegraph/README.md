# CodeGraph Directory

Local AST knowledge graph indices live under `.codegraph/` and are gitignored.
Always initialize and query CodeGraph inside the containerized toolchain before adding code:

```bash
make codegraph-init
make codegraph-status
docker compose -f compose.yaml -f compose.tools.yaml --profile tools run --rm tools codegraph query "<symbol>"
docker compose -f compose.yaml -f compose.tools.yaml --profile tools run --rm tools codegraph impact "<symbol>"
```
