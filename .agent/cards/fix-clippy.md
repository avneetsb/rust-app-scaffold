# Micro-Card: Fix Common Clippy Errors Fast
- `unwrap_used` / `expect_used`: replace with `?` + `.map_err(|e| AppError::Internal(e.to_string()))` or `ok_or_else(...)`.
- `unnecessary_sort_by`: use `sort_by_key(|x| std::cmp::Reverse(x.field))`.
- `type_complexity`: extract a `pub type Alias = ...;`.
- `missing_docs`: add `///` doc comments to all `pub` items and `//!` to crate roots.
