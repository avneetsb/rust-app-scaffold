# Micro-Card: Add an HTTP Endpoint
1. Define request/response structs with `#[derive(ToSchema)]` and validate inputs via `app_core::validate_non_empty`.
2. Annotate handler with `#[utoipa::path(...)]` returning `Result<Json<T>, ApiError>` (never `unwrap`/`expect`).
3. Register route in `OpenApiRouter::routes(routes!(...))` and keep `app_http::observe_router` applied.
4. Run `cargo factory verify`.
