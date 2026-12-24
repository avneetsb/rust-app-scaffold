# Micro-Card: Add an Entity (Hexagonal)
1. Add reversible migration `crates/app-migrations/src/m000N_<name>.rs` (`up` + `down`) and register in `lib.rs`.
2. Add SeaORM model + Repository in `crates/app-db` backed ONLY by `app_pools::DbPool`.
3. Add DTOs deriving `Serialize, Deserialize, utoipa::ToSchema` and register in `#[openapi(components(schemas(...)))]`.
4. Add unit test + run `cargo factory verify`.
