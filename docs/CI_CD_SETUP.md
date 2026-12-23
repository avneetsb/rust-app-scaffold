# CI/CD Setup

GitHub Actions workflows live in `.github/workflows/`:
- **`ci.yml`:** Runs architecture/docs/lifecycle enforcement, `rustfmt`, `clippy -D warnings`, workspace tests, `cargo-deny` OSS license/advisory audit, and builds all 4 microservice Docker images.
- **`release.yml`:** Triggered on `v*` tags; executes full validation and release build.
