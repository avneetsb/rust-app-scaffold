# Development

Open an interactive shell inside the containerized toolchain (`tools` service):

```bash
make shell
```

Inside the container you have `cargo`, `rustfmt`, `clippy`, `cargo-deny`, `codegraph`, `bd` (Beads), `shellcheck`, `yamllint`, and `sqlfluff`.

Use the optional dev overlay when you need localhost access to internal services:
```bash
make up-dev
```
