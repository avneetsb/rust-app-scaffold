//! Executable Architectural Fitness Functions enforcing hexagonal boundaries,
//! dependency DAG purity, pooling rules, SQL safety, and observability contracts.

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn workspace_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root")
            .to_path_buf()
    }

    fn cargo_metadata() -> Value {
        let out = Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version=1"])
            .current_dir(workspace_root())
            .output()
            .expect("cargo metadata executes");
        assert!(out.status.success(), "cargo metadata failed");
        serde_json::from_slice(&out.stdout).expect("valid metadata json")
    }

    #[test]
    fn app_core_has_zero_io_or_workspace_dependencies() {
        let meta = cargo_metadata();
        let packages = meta["packages"].as_array().expect("packages array");
        let core = packages
            .iter()
            .find(|p| p["name"] == "app-core")
            .expect("app-core exists");
        let forbidden = [
            "reqwest",
            "sqlx",
            "sea-orm",
            "redis",
            "deadpool-redis",
            "async-nats",
            "axum",
        ];
        for dep in core["dependencies"].as_array().expect("deps") {
            let name = dep["name"].as_str().unwrap_or("");
            assert!(
                !forbidden.contains(&name),
                "app-core must stay zero-IO; forbidden dep found: {name}"
            );
            assert!(
                dep["path"].is_null(),
                "app-core must have zero internal workspace deps; found: {name}"
            );
        }
    }

    #[test]
    fn crates_never_depend_on_services_and_services_never_cross_import() {
        let meta = cargo_metadata();
        let packages = meta["packages"].as_array().expect("packages array");

        for pkg in packages {
            let manifest = pkg["manifest_path"].as_str().unwrap_or("");
            let pkg_name = pkg["name"].as_str().unwrap_or("");
            let is_crate = manifest.contains("/crates/");
            let is_service = manifest.contains("/services/");

            for dep in pkg["dependencies"].as_array().expect("deps") {
                let dep_path = dep["path"].as_str().unwrap_or("");
                if is_crate {
                    assert!(
                        !dep_path.contains("/services/"),
                        "crate '{pkg_name}' must never depend on service path '{dep_path}'"
                    );
                }
                if is_service {
                    assert!(
                        !dep_path.contains("/services/"),
                        "service '{pkg_name}' must never import another service '{dep_path}'"
                    );
                }
            }
        }
    }

    #[test]
    fn http_services_wire_observe_router_and_dump_openapi() {
        let root = workspace_root();
        let Ok(entries) = fs::read_dir(root.join("services")) else {
            return;
        };
        let mut checked = 0usize;
        for entry in entries.flatten() {
            let cargo_toml = entry.path().join("Cargo.toml");
            let main_rs = entry.path().join("src/main.rs");
            if !cargo_toml.is_file() || !main_rs.is_file() {
                continue;
            }
            let manifest = fs::read_to_string(&cargo_toml).expect("read service Cargo.toml");
            if !manifest.contains("utoipa-axum") {
                continue;
            }
            checked += 1;
            let svc = entry.file_name().to_string_lossy().to_string();
            let src = fs::read_to_string(&main_rs).expect("read main.rs");
            assert!(
                src.contains("observe_router"),
                "service '{svc}' must attach app_http::observe_router"
            );
            assert!(
                src.contains("require_auth"),
                "service '{svc}' must enforce app_auth::require_auth on /api/*"
            );
            assert!(
                src.contains("shutdown_signal"),
                "service '{svc}' must wire app_http::shutdown_signal"
            );
            assert!(
                src.contains("app_telemetry::init") || src.contains("bootstrap_service_config"),
                "service '{svc}' must initialize app_telemetry::init"
            );
            assert!(
                src.contains("--dump-openapi"),
                "service '{svc}' must support --dump-openapi for offline contract export"
            );
            assert!(
                src.contains("/metrics"),
                "service '{svc}' must expose /metrics"
            );
        }
        assert!(checked >= 2, "expected at least 2 HTTP OpenAPI services");

        let worker_rs = root.join("services/event-worker/src/main.rs");
        if worker_rs.exists() {
            let src = fs::read_to_string(&worker_rs).expect("read event-worker main.rs");
            assert!(
                src.contains("shutdown_signal"),
                "event-worker must wire app_http::shutdown_signal"
            );
            assert!(
                src.contains("app_telemetry::init"),
                "event-worker must initialize app_telemetry::init"
            );
        }
    }

    fn is_cfg_test(attrs: &[syn::Attribute]) -> bool {
        use quote::ToTokens;
        attrs.iter().any(|a| {
            a.path().is_ident("cfg") && a.meta.to_token_stream().to_string().contains("test")
        })
    }

    fn expr_is_format_macro(expr: &syn::Expr) -> bool {
        match expr {
            syn::Expr::Macro(em) => em
                .mac
                .path
                .segments
                .last()
                .is_some_and(|s| s.ident == "format"),
            syn::Expr::Reference(r) => expr_is_format_macro(&r.expr),
            syn::Expr::Group(g) => expr_is_format_macro(&g.expr),
            _ => false,
        }
    }

    fn expr_ident(expr: &syn::Expr) -> Option<String> {
        match expr {
            syn::Expr::Path(ep) => ep.path.get_ident().map(ToString::to_string),
            syn::Expr::Reference(r) => expr_ident(&r.expr),
            syn::Expr::Group(g) => expr_ident(&g.expr),
            syn::Expr::MethodCall(mc) if mc.method == "as_str" || mc.method == "clone" => {
                expr_ident(&mc.receiver)
            }
            _ => None,
        }
    }

    #[test]
    fn no_format_sql_injection_in_statement_calls() {
        use quote::ToTokens;
        use syn::visit::{self, Visit};

        struct SqlVisitor<'a> {
            src: &'a str,
            path: &'a Path,
            tainted_vars: Vec<std::collections::HashMap<String, bool>>,
            violations: Vec<String>,
        }

        impl SqlVisitor<'_> {
            fn var_is_allowed(&self, ident: &str) -> Option<bool> {
                self.tainted_vars
                    .iter()
                    .rev()
                    .find_map(|m| m.get(ident).copied())
            }

            fn line_above_allows(&self, needle: &str) -> bool {
                let lines: Vec<&str> = self.src.lines().collect();
                for (idx, line) in lines.iter().enumerate() {
                    if line.contains(needle) {
                        let start = idx.saturating_sub(3);
                        if lines[start..=idx]
                            .iter()
                            .any(|l| l.contains("ARCH_ALLOW_STATIC_SQL:"))
                        {
                            return true;
                        }
                    }
                }
                false
            }
        }

        impl<'ast> Visit<'ast> for SqlVisitor<'_> {
            fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
                if is_cfg_test(&node.attrs) {
                    return;
                }
                visit::visit_item_mod(self, node);
            }

            fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
                if is_cfg_test(&node.attrs) {
                    return;
                }
                self.tainted_vars.push(std::collections::HashMap::new());
                visit::visit_item_fn(self, node);
                self.tainted_vars.pop();
            }

            fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
                if is_cfg_test(&node.attrs) {
                    return;
                }
                self.tainted_vars.push(std::collections::HashMap::new());
                visit::visit_impl_item_fn(self, node);
                self.tainted_vars.pop();
            }

            fn visit_local(&mut self, node: &'ast syn::Local) {
                if let Some(init) = &node.init
                    && expr_is_format_macro(&init.expr)
                {
                    let var_name = match &node.pat {
                        syn::Pat::Ident(pi) => Some(pi.ident.to_string()),
                        syn::Pat::Type(pt) => match &*pt.pat {
                            syn::Pat::Ident(pi) => Some(pi.ident.to_string()),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(name) = var_name {
                        let needle = format!("let {name} =");
                        let allowed = self.line_above_allows(&needle)
                            || self.line_above_allows(&format!("let {name}:"));
                        if let Some(scope) = self.tainted_vars.last_mut() {
                            scope.insert(name, allowed);
                        }
                    }
                }
                visit::visit_local(self, node);
            }

            fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
                if let syn::Expr::Path(ep) = &*node.func {
                    let segs: Vec<String> = ep
                        .path
                        .segments
                        .iter()
                        .map(|s| s.ident.to_string())
                        .collect();
                    let is_stmt_ctor = segs.windows(2).any(|w| {
                        w[0] == "Statement"
                            && (w[1] == "from_sql_and_values" || w[1] == "from_string")
                    });
                    if is_stmt_ctor && let Some(sql_arg) = node.args.iter().nth(1) {
                        let inline_fmt = expr_is_format_macro(sql_arg);
                        let tainted_allowed =
                            expr_ident(sql_arg).and_then(|id| self.var_is_allowed(&id));
                        let violation = if inline_fmt {
                            !self.line_above_allows("Statement::from_")
                        } else {
                            tainted_allowed == Some(false)
                        };
                        if violation {
                            self.violations.push(format!(
                                "Unreviewed format! SQL in {} ({})",
                                self.path.display(),
                                node.to_token_stream()
                            ));
                        }
                    }
                }
                visit::visit_expr_call(self, node);
            }
        }

        let root = workspace_root();
        let mut all_violations = Vec::new();
        for dir in ["crates", "services"] {
            visit_rs(&root.join(dir), &mut |path| {
                let norm = path.to_string_lossy();
                if norm.contains("/crates/arch-tests/") {
                    return;
                }
                let src = fs::read_to_string(path).expect("read rs");
                if let Ok(parsed) = syn::parse_file(&src) {
                    let mut v = SqlVisitor {
                        src: &src,
                        path,
                        tainted_vars: Vec::new(),
                        violations: Vec::new(),
                    };
                    v.visit_file(&parsed);
                    all_violations.extend(v.violations);
                }
                if !norm.contains("/crates/app-migrations/") && !norm.contains("/crates/xtask/") {
                    assert!(
                        !src.contains("execute_unprepared("),
                        "execute_unprepared is restricted to crates/app-migrations/: {}",
                        path.display()
                    );
                }
            });
        }
        assert!(
            all_violations.is_empty(),
            "Potential SQL injection via format!:\n{}",
            all_violations.join("\n")
        );
    }

    #[test]
    fn no_raw_env_var_outside_config() {
        use syn::visit::{self, Visit};

        struct EnvVisitor<'a> {
            path: &'a Path,
            violations: Vec<String>,
        }

        impl EnvVisitor<'_> {
            fn check_use_tree(&mut self, tree: &syn::UseTree, prefix: &str) {
                match tree {
                    syn::UseTree::Path(p) => {
                        let next = if prefix.is_empty() {
                            p.ident.to_string()
                        } else {
                            format!("{prefix}::{}", p.ident)
                        };
                        self.check_use_tree(&p.tree, &next);
                    }
                    syn::UseTree::Name(n) => {
                        let name = n.ident.to_string();
                        if (prefix == "std::env" || prefix == "env")
                            && (name == "var" || name == "var_os")
                        {
                            self.violations.push(format!(
                                "Forbidden import {prefix}::{name} in {}",
                                self.path.display()
                            ));
                        }
                    }
                    syn::UseTree::Group(g) => {
                        for item in &g.items {
                            self.check_use_tree(item, prefix);
                        }
                    }
                    _ => {}
                }
            }
        }

        impl<'ast> Visit<'ast> for EnvVisitor<'_> {
            fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
                if is_cfg_test(&node.attrs) {
                    return;
                }
                visit::visit_item_mod(self, node);
            }

            fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
                if is_cfg_test(&node.attrs) {
                    return;
                }
                visit::visit_item_fn(self, node);
            }

            fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
                self.check_use_tree(&node.tree, "");
                visit::visit_item_use(self, node);
            }

            fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
                if let syn::Expr::Path(ep) = &*node.func {
                    let segs: Vec<String> = ep
                        .path
                        .segments
                        .iter()
                        .map(|s| s.ident.to_string())
                        .collect();
                    let is_env_var = segs
                        .windows(2)
                        .any(|w| w[0] == "env" && (w[1] == "var" || w[1] == "var_os"));
                    if is_env_var {
                        self.violations.push(format!(
                            "Read config via app-config (not {}()) in {}",
                            segs.join("::"),
                            self.path.display()
                        ));
                    }
                }
                visit::visit_expr_call(self, node);
            }
        }

        let root = workspace_root();
        let mut all_violations = Vec::new();
        for dir in ["crates", "services"] {
            visit_rs(&root.join(dir), &mut |path| {
                let norm = path.to_string_lossy();
                if norm.contains("/crates/app-config/")
                    || norm.contains("/crates/xtask/")
                    || norm.contains("/crates/arch-tests/")
                {
                    return;
                }
                let src = fs::read_to_string(path).expect("read rs");
                if let Ok(parsed) = syn::parse_file(&src) {
                    let mut v = EnvVisitor {
                        path,
                        violations: Vec::new(),
                    };
                    v.visit_file(&parsed);
                    all_violations.extend(v.violations);
                }
            });
        }
        assert!(
            all_violations.is_empty(),
            "Raw env::var usage detected outside app-config:\n{}",
            all_violations.join("\n")
        );
    }

    #[test]
    fn no_dangerous_redis_commands() {
        let root = workspace_root();
        for dir in ["crates", "services"] {
            visit_rs(&root.join(dir), &mut |path| {
                let norm = path.to_string_lossy();
                if norm.contains("/crates/arch-tests/") {
                    return;
                }
                let src = fs::read_to_string(path).expect("read rs");
                for banned in ["FLUSHALL", "FLUSHDB", "cmd(\"KEYS\")"] {
                    assert!(
                        !src.contains(banned),
                        "Dangerous Redis command '{banned}' forbidden in {}",
                        path.display()
                    );
                }
            });
        }
    }

    #[test]
    fn all_workspace_crates_set_publish_false() {
        let root = workspace_root();
        for dir in ["crates", "services"] {
            let Ok(entries) = fs::read_dir(root.join(dir)) else {
                continue;
            };
            for entry in entries.flatten() {
                let manifest = entry.path().join("Cargo.toml");
                if manifest.exists() {
                    let src = fs::read_to_string(&manifest).expect("read Cargo.toml");
                    assert!(
                        src.contains("publish = false"),
                        "Internal workspace manifest must set `publish = false`: {}",
                        manifest.display()
                    );
                }
            }
        }
    }

    #[test]
    fn all_migrations_registered_and_reversible() {
        let root = workspace_root();
        let mig_dir = root.join("crates/app-migrations/src");
        let lib_src = fs::read_to_string(mig_dir.join("lib.rs")).expect("read migrations lib.rs");
        let Ok(entries) = fs::read_dir(&mig_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('m') && name.ends_with(".rs") {
                let stem = name.trim_end_matches(".rs");
                assert!(
                    lib_src.contains(&format!("mod {stem};")),
                    "Migration '{name}' is not declared in crates/app-migrations/src/lib.rs"
                );
                assert!(
                    lib_src.contains(&format!("{stem}::Migration")),
                    "Migration '{name}' is not registered in Migrator::migrations()"
                );
                let src = fs::read_to_string(entry.path()).expect("read migration");
                assert!(
                    src.contains("async fn up(") && src.contains("async fn down("),
                    "Migration '{name}' must implement both up() and down()"
                );
            }
        }
    }

    #[test]
    fn compose_env_vars_exist_in_env_example() {
        let root = workspace_root();
        let compose = fs::read_to_string(root.join("compose.yaml")).expect("read compose.yaml");
        let env_example = fs::read_to_string(root.join(".env.example")).expect("read .env.example");
        let mut missing = Vec::new();
        let bytes = compose.as_bytes();
        let mut i = 0;
        while i + 2 < bytes.len() {
            if bytes[i] == b'$' && bytes[i + 1] == b'{' {
                let mut j = i + 2;
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                if j > i + 2 {
                    let var = String::from_utf8_lossy(&bytes[i + 2..j]).to_string();
                    let pat = format!("{var}=");
                    let present = env_example.lines().any(|l| {
                        let t = l.trim();
                        t.starts_with(&pat)
                            || t.strip_prefix('#')
                                .is_some_and(|c| c.trim().starts_with(&pat))
                    });
                    if !present && !missing.contains(&var) {
                        missing.push(var);
                    }
                }
                i = j;
            } else {
                i += 1;
            }
        }
        assert!(
            missing.is_empty(),
            ".env.example is missing variables referenced by compose.yaml: {}",
            missing.join(", ")
        );
    }

    #[test]
    fn all_library_crates_contain_unit_tests() {
        let root = workspace_root();
        let Ok(entries) = fs::read_dir(root.join("crates")) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("app-")
                || name == "app-migrations"
                || name == "app-testkit"
                || name == "app-telemetry"
            {
                continue;
            }
            let mut has_test = false;
            visit_rs(&entry.path().join("src"), &mut |path| {
                let src = fs::read_to_string(path).expect("read rs");
                if src.contains("#[cfg(test)]") {
                    has_test = true;
                }
            });
            assert!(
                has_test,
                "Library crate '{name}' must contain unit tests (#[cfg(test)])"
            );
        }
    }

    #[test]
    fn ui_components_do_not_call_raw_fetch() {
        fn visit_ui(dir: &Path, f: &mut impl FnMut(&Path)) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    visit_ui(&p, f);
                } else if p.extension().is_some_and(|e| e == "tsx" || e == "ts") {
                    f(&p);
                }
            }
        }
        let root = workspace_root();
        visit_ui(&root.join("ui/src/components"), &mut |p| {
            let src = fs::read_to_string(p).expect("read ts/tsx");
            let has_raw_fetch = src.match_indices("fetch(").any(|(pos, _)| {
                pos == 0
                    || !src.as_bytes()[pos - 1].is_ascii_alphanumeric()
                        && src.as_bytes()[pos - 1] != b'_'
                        && src.as_bytes()[pos - 1] != b'.'
            });
            assert!(
                !has_raw_fetch,
                "UI component must use typed ui/src/lib/api.ts instead of raw fetch(): {}",
                p.display()
            );
        });
    }

    #[test]
    fn ui_api_client_imports_generated_openapi_types() {
        let root = workspace_root();
        let api_ts = fs::read_to_string(root.join("ui/src/lib/api.ts")).expect("read api.ts");
        assert!(
            api_ts.contains("@/generated/"),
            "ui/src/lib/api.ts must import DTO types from @/generated/ instead of duplicating them"
        );
    }

    #[test]
    fn env_example_covers_all_app_config_fields() {
        let root = workspace_root();
        let cfg_src = fs::read_to_string(root.join("crates/app-config/src/lib.rs"))
            .expect("read app-config lib.rs");
        let env_example = fs::read_to_string(root.join(".env.example")).expect("read .env.example");

        let start = cfg_src
            .find("pub struct AppConfig {")
            .expect("AppConfig struct found");
        let body = &cfg_src[start..];
        let end = body.find('}').expect("AppConfig closing brace found");
        let struct_body = &body[..end];

        let mut missing = Vec::new();
        for line in struct_body.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("pub ")
                && let Some((field, _ty)) = rest.split_once(':')
            {
                let field_name = field.trim();
                // SERVICE_NAME is injected per container by Compose (`environment:`), not stored in .env.
                if field_name == "service_name" {
                    continue;
                }
                // SCAFFOLD_DEMO_NAME is stripped from .env.example by scripts/remove-demo.sh --apply.
                if field_name == "scaffold_demo_name"
                    && !root.join("services/scaffold-demo").is_dir()
                {
                    continue;
                }
                let env_key = field_name.to_ascii_uppercase();
                let active_pat = format!("{env_key}=");
                let present = env_example.lines().any(|l| {
                    let t = l.trim();
                    t.starts_with(&active_pat)
                        || t.strip_prefix('#')
                            .is_some_and(|c| c.trim().starts_with(&active_pat))
                });
                if !present {
                    missing.push(env_key);
                }
            }
        }
        assert!(
            missing.is_empty(),
            ".env.example is missing AppConfig keys: {}",
            missing.join(", ")
        );
    }

    #[test]
    fn factory_anchors_exist_in_all_target_files() {
        let root = workspace_root();
        let required: &[(&str, &[&str])] = &[
            ("Cargo.toml", &["FACTORY_ANCHOR:workspace_members"]),
            (
                "crates/app-migrations/src/lib.rs",
                &[
                    "FACTORY_ANCHOR:migration_mods",
                    "FACTORY_ANCHOR:migration_list",
                ],
            ),
            (
                "crates/app-db/src/lib.rs",
                &["FACTORY_ANCHOR:db_modules", "FACTORY_ANCHOR:db_reexports"],
            ),
            ("crates/app-jobs/src/lib.rs", &["FACTORY_ANCHOR:job_mods"]),
            (
                "services/event-worker/src/main.rs",
                &[
                    "FACTORY_ANCHOR:worker_job_registrations",
                    "FACTORY_ANCHOR:worker_scheduled_jobs",
                ],
            ),
            (
                "services/api-gateway/src/main.rs",
                &[
                    "FACTORY_ANCHOR:gateway_mods",
                    "FACTORY_ANCHOR:gateway_openapi_schemas",
                    "FACTORY_ANCHOR:gateway_routes",
                ],
            ),
            (
                "ui/src/lib/api.ts",
                &["FACTORY_ANCHOR:api_types", "FACTORY_ANCHOR:api_methods"],
            ),
            (
                "ui/src/App.tsx",
                &[
                    "FACTORY_ANCHOR:ui_imports",
                    "FACTORY_ANCHOR:ui_tabs",
                    "FACTORY_ANCHOR:ui_tab_contents",
                ],
            ),
            ("compose.yaml", &["FACTORY_ANCHOR:compose_services"]),
            ("infra/ingress/Caddyfile", &["FACTORY_ANCHOR:caddy_routes"]),
            (
                "infra/observability/prometheus/prometheus.yml",
                &["FACTORY_ANCHOR:prometheus_scrape"],
            ),
            ("docs/MIGRATION.md", &["FACTORY_ANCHOR:migrations_table"]),
            (
                "docs/context/PROJECT_CONTEXT.md",
                &["FACTORY_ANCHOR:context_services"],
            ),
        ];

        for (rel, anchors) in required {
            let src = fs::read_to_string(root.join(rel)).expect("read anchor target");
            for anchor in *anchors {
                assert!(
                    src.contains(anchor),
                    "Required anchor '{anchor}' missing from {rel}"
                );
            }
        }
    }

    #[test]
    fn all_example_specs_are_valid_schema_documents() {
        let root = workspace_root();
        let schema_raw =
            fs::read_to_string(root.join("specs/schema.json")).expect("read specs/schema.json");
        let schema: serde_json::Value =
            serde_json::from_str(&schema_raw).expect("specs/schema.json must be valid JSON");
        assert_eq!(
            schema.get("$schema").and_then(|v| v.as_str()),
            Some("https://json-schema.org/draft/2020-12/schema")
        );

        let examples_dir = root.join("specs/examples");
        let entries = fs::read_dir(&examples_dir).expect("read specs/examples");
        let mut count = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "yaml" || e == "yml") {
                count += 1;
                let content = fs::read_to_string(&path).expect("read example spec");
                assert!(
                    content.contains("version: 1") && content.contains("entity:"),
                    "Example spec must declare version: 1 and entity: {}",
                    path.display()
                );
            }
        }
        assert!(count >= 2, "Expected at least 2 example YAML specs");
    }

    #[test]
    fn evals_suite_has_minimum_tasks_and_pitfall_traps() {
        let root = workspace_root();
        let raw = fs::read_to_string(root.join("evals/tasks.json")).expect("read evals/tasks.json");
        let tasks: Vec<serde_json::Value> =
            serde_json::from_str(&raw).expect("evals/tasks.json must be valid JSON array");
        assert!(
            tasks.len() >= 15,
            "Expected >= 15 eval tasks, got {}",
            tasks.len()
        );
        let mut ids = std::collections::HashSet::new();
        let mut trap_count = 0usize;
        for t in &tasks {
            let id = t.get("id").and_then(|v| v.as_str()).expect("task id");
            assert!(ids.insert(id.to_string()), "Duplicate eval task id: {id}");
            if t.get("tier").and_then(|v| v.as_str()) == Some("trap") {
                trap_count += 1;
            }
        }
        assert!(
            trap_count >= 4,
            "Expected >= 4 pitfall trap tasks, got {trap_count}"
        );
    }

    #[test]
    fn harnesses_mcp_config_is_valid_json() {
        let root = workspace_root();
        let raw =
            fs::read_to_string(root.join(".harnesses/mcp.json")).expect("read .harnesses/mcp.json");
        let doc: serde_json::Value =
            serde_json::from_str(&raw).expect(".harnesses/mcp.json must be valid JSON");
        assert!(
            doc.get("mcpServers")
                .and_then(|m| m.get("rust-software-factory"))
                .is_some(),
            ".harnesses/mcp.json must define mcpServers.rust-software-factory"
        );
    }

    #[test]
    fn every_utoipa_path_handler_is_wired_into_router() {
        use syn::visit::{self, Visit};

        struct UtoipaFnCollector {
            handlers: Vec<String>,
        }

        impl<'ast> Visit<'ast> for UtoipaFnCollector {
            fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
                let has_utoipa = node.attrs.iter().any(|a| {
                    let segs: Vec<String> = a
                        .path()
                        .segments
                        .iter()
                        .map(|s| s.ident.to_string())
                        .collect();
                    segs == ["utoipa", "path"]
                });
                if has_utoipa {
                    self.handlers.push(node.sig.ident.to_string());
                }
                visit::visit_item_fn(self, node);
            }
        }

        let root = workspace_root();
        let Ok(services) = fs::read_dir(root.join("services")) else {
            return;
        };
        for entry in services.flatten() {
            let src_dir = entry.path().join("src");
            if !src_dir.is_dir() {
                continue;
            }
            let mut combined = String::new();
            let mut collector = UtoipaFnCollector {
                handlers: Vec::new(),
            };
            visit_rs(&src_dir, &mut |path| {
                let src = fs::read_to_string(path).expect("read service rs");
                combined.push_str(&src);
                combined.push('\n');
                if let Ok(parsed) = syn::parse_file(&src) {
                    collector.visit_file(&parsed);
                }
            });
            for h in collector.handlers {
                assert!(
                    combined.contains(&format!("routes!({h}"))
                        || combined.contains(&format!(", {h}"))
                        || combined.contains(&format!("({h},"))
                        || combined.contains(&format!(" {h})"))
                        || combined.contains(&format!(" {h},")),
                    "utoipa handler '{h}' in {} does not appear to be wired into routes!(...)",
                    entry.path().display()
                );
            }
        }
    }

    #[test]
    fn no_unbounded_select_star_without_limit() {
        let root = workspace_root();
        for crate_name in ["app-db", "app-jobs"] {
            let src_dir = root.join("crates").join(crate_name).join("src");
            visit_rs(&src_dir, &mut |path| {
                let src = fs::read_to_string(path).expect("read rs");
                let prod = src.split("#[cfg(test)]").next().unwrap_or(&src);
                let upper = prod.to_ascii_uppercase();
                for (pos, _) in upper.match_indices("SELECT * FROM") {
                    let window_end = (pos + 240).min(upper.len());
                    let window = &upper[pos..window_end];
                    assert!(
                        window.contains("LIMIT") || window.contains("WHERE "),
                        "Unbounded SELECT * FROM without WHERE/LIMIT in {}",
                        path.display()
                    );
                }
            });
        }
    }

    #[test]
    fn compose_test_uses_tmpfs_and_isolated_ports() {
        let root = workspace_root();
        let src =
            fs::read_to_string(root.join("compose.test.yaml")).expect("read compose.test.yaml");
        assert!(
            src.contains("tmpfs:"),
            "compose.test.yaml must back test containers with tmpfs"
        );
        assert!(
            !src.contains("8080:"),
            "compose.test.yaml must not bind host port 8080"
        );
    }

    #[test]
    fn compose_prod_hardens_resources_and_profiles() {
        let root = workspace_root();
        let src =
            fs::read_to_string(root.join("compose.prod.yaml")).expect("read compose.prod.yaml");
        assert!(
            src.contains("limits:"),
            "compose.prod.yaml must define container resource limits"
        );
        assert!(
            src.contains("tailnet") && src.contains("public"),
            "compose.prod.yaml must define both opt-in tailnet and public profiles"
        );
        assert!(
            src.contains("APP_ENV: production"),
            "compose.prod.yaml must enforce APP_ENV: production"
        );
        assert!(
            src.contains("prod-config.hcl")
                && src.contains("https://openbao:8200")
                && src.contains("OPENBAO_CA_CERT_PATH"),
            "compose.prod.yaml must wire persistent OpenBao Raft+TLS (prod-config.hcl, https://openbao:8200, OPENBAO_CA_CERT_PATH)"
        );
        let bao_cfg = fs::read_to_string(root.join("infra/openbao/prod-config.hcl"))
            .expect("read infra/openbao/prod-config.hcl");
        assert!(
            bao_cfg.contains("storage \"raft\"")
                && bao_cfg.contains("tls_cert_file")
                && bao_cfg.contains("tls_key_file")
                && !bao_cfg.contains("disable_mlock"),
            "infra/openbao/prod-config.hcl must enable Raft+TLS and never set disable_mlock"
        );
        assert!(
            !src.contains("scaffold-demo"),
            "compose.prod.yaml must not reference throwaway scaffold-demo"
        );

        let env_example = fs::read_to_string(root.join(".env.example")).expect("read .env.example");
        let bytes = src.as_bytes();
        let mut i = 0;
        let mut missing = Vec::new();
        while i + 2 < bytes.len() {
            if bytes[i] == b'$' && bytes[i + 1] == b'{' {
                let mut j = i + 2;
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                if j > i + 2 {
                    let var = String::from_utf8_lossy(&bytes[i + 2..j]).to_string();
                    let pat = format!("{var}=");
                    let present = env_example.lines().any(|l| {
                        let t = l.trim();
                        t.starts_with(&pat)
                            || t.strip_prefix('#')
                                .is_some_and(|c| c.trim().starts_with(&pat))
                    });
                    if !present && !missing.contains(&var) {
                        missing.push(var);
                    }
                }
                i = j;
            } else {
                i += 1;
            }
        }
        assert!(
            missing.is_empty(),
            ".env.example is missing variables referenced by compose.prod.yaml: {}",
            missing.join(", ")
        );
    }

    #[test]
    fn prod_caddyfile_enforces_hsts_and_forward_auth() {
        let root = workspace_root();
        let src = fs::read_to_string(root.join("infra/ingress/Caddyfile.prod"))
            .expect("read Caddyfile.prod");
        assert!(
            src.contains("Strict-Transport-Security"),
            "Caddyfile.prod must enforce HSTS"
        );
        assert!(
            src.contains("forward_auth"),
            "Caddyfile.prod must gate ops endpoints via forward_auth"
        );
        assert!(
            !src.contains("/demo/"),
            "Caddyfile.prod must not expose throwaway /demo/ routes"
        );
    }

    #[test]
    fn studio_compose_binds_localhost_only_and_excluded_from_prod() {
        let root = workspace_root();
        let studio =
            fs::read_to_string(root.join("compose.studio.yaml")).expect("read compose.studio.yaml");
        assert!(
            studio.contains("profiles: [\"studio\"]"),
            "compose.studio.yaml must be opt-in under --profile studio"
        );
        assert!(
            studio.contains("127.0.0.1:"),
            "compose.studio.yaml must bind strictly to 127.0.0.1"
        );
        assert!(
            !studio.contains("docker.sock"),
            "compose.studio.yaml must never mount docker.sock"
        );
        let prod =
            fs::read_to_string(root.join("compose.prod.yaml")).expect("read compose.prod.yaml");
        let prod_caddy = fs::read_to_string(root.join("infra/ingress/Caddyfile.prod"))
            .expect("read Caddyfile.prod");
        assert!(
            !prod.contains("factory-control"),
            "compose.prod.yaml must exclude factory-control"
        );
        assert!(
            !prod_caddy.contains("factory-control") && !prod_caddy.contains("/studio-api/"),
            "Caddyfile.prod must exclude factory-control and /studio-api/"
        );
    }

    #[test]
    fn factory_control_refuses_production_env() {
        let root = workspace_root();
        let src = fs::read_to_string(root.join("services/factory-control/src/main.rs"))
            .expect("read factory-control main.rs");
        assert!(
            src.contains("app_env == \"production\""),
            "factory-control must explicitly refuse APP_ENV=production"
        );
    }

    #[test]
    fn pwa_manifest_and_service_worker_exist_and_bypass_api() {
        let root = workspace_root();
        let manifest_raw = fs::read_to_string(root.join("ui/public/manifest.webmanifest"))
            .expect("read manifest.webmanifest");
        let manifest: serde_json::Value =
            serde_json::from_str(&manifest_raw).expect("manifest must be valid JSON");
        assert!(manifest.get("name").is_some());
        let sw = fs::read_to_string(root.join("ui/public/sw.js")).expect("read sw.js");
        assert!(
            sw.contains("/api/"),
            "service worker must explicitly bypass /api/ routes"
        );
        let html = fs::read_to_string(root.join("ui/index.html")).expect("read index.html");
        assert!(
            html.contains("manifest.webmanifest"),
            "ui/index.html must link manifest.webmanifest"
        );
    }

    #[test]
    fn audit_migration_m0006_is_reversible_and_documented() {
        let root = workspace_root();
        let mig =
            fs::read_to_string(root.join("crates/app-migrations/src/m0006_create_audit_logs.rs"))
                .expect("read m0006");
        assert!(mig.contains("async fn up(") && mig.contains("async fn down("));
        let doc = fs::read_to_string(root.join("docs/MIGRATION.md")).expect("read MIGRATION.md");
        assert!(
            doc.contains("m0006"),
            "docs/MIGRATION.md must document m0006"
        );
    }

    #[test]
    fn docker_and_toolchain_versions_match() {
        let root = workspace_root();
        let tc = fs::read_to_string(root.join("rust-toolchain.toml")).expect("read toolchain");
        let channel_line = tc
            .lines()
            .find(|l| l.trim_start().starts_with("channel"))
            .expect("channel line present");
        let version = channel_line
            .split('"')
            .nth(1)
            .expect("quoted version in rust-toolchain.toml");
        let mut parts = version.split('.');
        let major = parts.next().expect("major");
        let minor = parts.next().expect("minor");
        let expected_rust_df = format!("FROM rust:{major}.{minor}-slim-bookworm");
        let expected_tools_df = format!("FROM rust:{major}.{minor}-bookworm");
        let rust_df = fs::read_to_string(root.join("infra/docker/Dockerfile.rust"))
            .expect("read Dockerfile.rust");
        let tools_df = fs::read_to_string(root.join("infra/docker/Dockerfile.tools"))
            .expect("read Dockerfile.tools");
        assert!(
            rust_df.contains(&expected_rust_df),
            "Dockerfile.rust must contain '{expected_rust_df}' matching rust-toolchain.toml ({version})"
        );
        assert!(
            tools_df.contains(&expected_tools_df),
            "Dockerfile.tools must contain '{expected_tools_df}' matching rust-toolchain.toml ({version})"
        );
    }

    #[test]
    fn github_rulesets_and_hooks_enforce_worktree_pr_flow() {
        let root = workspace_root();

        let main_rs_raw = fs::read_to_string(root.join("infra/github/main-ruleset.json"))
            .expect("read main-ruleset.json");
        let main_rs: serde_json::Value =
            serde_json::from_str(&main_rs_raw).expect("main-ruleset.json valid JSON");
        assert_eq!(main_rs["target"], "branch");
        assert_eq!(main_rs["enforcement"], "active");
        assert_eq!(
            main_rs["bypass_actors"]
                .as_array()
                .expect("bypass_actors array")
                .len(),
            0,
            "main ruleset must enforce zero bypass actors"
        );
        assert!(
            main_rs_raw.contains("CI Gate")
                && main_rs_raw.contains("Dependency, Secret & Posture Audit")
                && main_rs_raw.contains("PR Hygiene & Guardrail Check")
                && main_rs_raw.contains("code_scanning")
                && main_rs_raw.contains("CodeQL")
                && main_rs_raw.contains("squash"),
            "main ruleset must require CI Gate, Security, PR Hygiene, CodeQL code_scanning, and squash-only merges"
        );

        let security_yml = fs::read_to_string(root.join(".github/workflows/security.yml"))
            .expect("read security.yml");
        assert!(
            security_yml.contains("exit-code: \"1\""),
            "security.yml must enforce blocking Trivy exit-code: \"1\""
        );

        let tag_rs_raw = fs::read_to_string(root.join("infra/github/tag-ruleset.json"))
            .expect("read tag-ruleset.json");
        let tag_rs: serde_json::Value =
            serde_json::from_str(&tag_rs_raw).expect("tag-ruleset.json valid JSON");
        assert_eq!(tag_rs["target"], "tag");
        assert_eq!(tag_rs["enforcement"], "active");
        assert!(tag_rs_raw.contains("refs/tags/v*"));

        let pre_commit =
            fs::read_to_string(root.join(".githooks/pre-commit")).expect("read pre-commit");
        assert!(
            pre_commit.contains("ALLOW_MAIN_COMMIT") && pre_commit.contains("policy-proxy.sh"),
            "pre-commit must block direct commits to main unless ALLOW_MAIN_COMMIT=1"
        );

        let pre_push = fs::read_to_string(root.join(".githooks/pre-push")).expect("read pre-push");
        assert!(
            pre_push.contains("refs/heads/main") && pre_push.contains("policy-proxy.sh"),
            "pre-push must reject direct pushes to main and invoke policy-proxy.sh"
        );

        let pr_hygiene = fs::read_to_string(root.join(".github/workflows/pr-hygiene.yml"))
            .expect("read pr-hygiene.yml");
        assert!(
            pr_hygiene.contains("PR Hygiene & Guardrail Check")
                && pr_hygiene.contains("Guardrail-Change:"),
            "pr-hygiene.yml must expose exact status check context and guardrail enforcement"
        );

        let policy_proxy =
            fs::read_to_string(root.join("scripts/policy-proxy.sh")).expect("read policy-proxy.sh");
        assert!(
            policy_proxy.contains(".githooks/*")
                && policy_proxy.contains("infra/github/*")
                && policy_proxy.contains("crates/arch-tests/src/lib.rs")
                && policy_proxy.contains("ls-files --others"),
            "policy-proxy.sh must protect hooks/rulesets/arch-tests and inspect untracked files"
        );
    }

    #[test]
    fn justfile_and_makefile_core_targets_stay_in_parity() {
        let root = workspace_root();
        let make_src = fs::read_to_string(root.join("Makefile")).expect("read Makefile");
        let just_src = fs::read_to_string(root.join("justfile")).expect("read justfile");
        for target in [
            "bootstrap-github",
            "install-hooks",
            "up-studio",
            "up-ghcr",
            "up-prod-tailnet",
            "up-prod-public",
            "cut-release",
            "restore-drill",
            "deploy-solo",
            "check-migrations",
            "new-app-instance",
            "tx-status",
            "tx-pr",
            "tx-sync",
            "tx-gc",
        ] {
            assert!(
                make_src.contains(&format!("{target}:")),
                "Makefile missing target '{target}'"
            );
            assert!(
                just_src.contains(&format!("{target}:"))
                    || just_src.contains(&format!("{target} ")),
                "justfile missing target '{target}'"
            );
        }
    }

    #[test]
    fn evals_suite_has_at_least_twenty_tasks_and_mcp_exposes_fourteen_tools() {
        let root = workspace_root();
        let evals_raw =
            fs::read_to_string(root.join("evals/tasks.json")).expect("read evals/tasks.json");
        let tasks: serde_json::Value =
            serde_json::from_str(&evals_raw).expect("evals/tasks.json valid JSON");
        let arr = tasks.as_array().expect("tasks array");
        assert!(
            arr.len() >= 20,
            "expected >= 20 eval tasks in evals/tasks.json, found {}",
            arr.len()
        );
        for t in arr {
            let id = t["id"].as_str().unwrap_or("?");
            let cmd = t["assert_cmd"].as_str().unwrap_or("");
            assert!(
                !cmd.trim().is_empty(),
                "eval task '{id}' must declare a non-empty behavioral assert_cmd"
            );
        }

        let mcp_src = fs::read_to_string(root.join("crates/xtask/src/mcp.rs")).expect("read mcp");
        for tool in [
            "factory_context",
            "factory_verify",
            "factory_validate_spec",
            "factory_generate",
            "factory_doctor",
            "factory_pitfall_record",
            "factory_tx_status",
            "factory_check_migrations",
            "factory_env_sync",
            "factory_openapi_export",
            "factory_policy_check",
            "factory_tx_begin",
            "factory_tx_pr",
            "factory_tx_abort",
            "factory_tx_sync",
            "factory_tx_gc",
            "factory_graph",
            "factory_scaffold_job",
            "factory_scaffold_service",
            "factory_snapshot",
        ] {
            assert!(
                mcp_src.contains(&format!("\"{tool}\"")),
                "mcp.rs missing tool '{tool}'"
            );
        }

        let root_mcp_raw = fs::read_to_string(root.join(".mcp.json")).expect("read root .mcp.json");
        let root_mcp: serde_json::Value =
            serde_json::from_str(&root_mcp_raw).expect("root .mcp.json valid JSON");
        assert!(
            root_mcp
                .get("mcpServers")
                .and_then(|m| m.get("rust-software-factory"))
                .is_some(),
            "root .mcp.json must define mcpServers.rust-software-factory"
        );
    }

    #[test]
    fn github_community_automerge_and_release_governance_are_complete() {
        let root = workspace_root();

        for rel in [
            "LICENSE",
            "LICENSE-APACHE",
            "CODE_OF_CONDUCT.md",
            "CONTRIBUTING.md",
            "SECURITY.md",
            ".github/SUPPORT.md",
            ".github/PULL_REQUEST_TEMPLATE.md",
            ".github/ISSUE_TEMPLATE/bug_report.md",
            ".github/ISSUE_TEMPLATE/feature_request.md",
            ".github/ISSUE_TEMPLATE/config.yml",
            ".github/release.yml",
            "docs/templates/RELEASE_NOTES_TEMPLATE.md",
            "infra/github/repo-settings.json",
            "infra/github/labels.json",
            "infra/github/automerge-policy.json",
            ".github/workflows/pr-automerge.yml",
            ".github/workflows/repo-bootstrap.yml",
            "scripts/bootstrap-github-repo.sh",
        ] {
            let p = root.join(rel);
            assert!(
                p.is_file(),
                "missing required community/governance file: {rel}"
            );
            let len = fs::metadata(&p).expect("stat file").len();
            assert!(len > 50, "required file is unexpectedly empty: {rel}");
        }

        let license = fs::read_to_string(root.join("LICENSE")).expect("read LICENSE");
        assert!(
            license.starts_with("MIT License"),
            "LICENSE must start with 'MIT License' so GitHub detects SPDX MIT"
        );
        let coc = fs::read_to_string(root.join("CODE_OF_CONDUCT.md")).expect("read CoC");
        assert!(
            coc.contains("Contributor Covenant"),
            "CODE_OF_CONDUCT.md must follow Contributor Covenant 2.1"
        );

        let settings: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(root.join("infra/github/repo-settings.json"))
                .expect("read repo-settings.json"),
        )
        .expect("valid repo-settings.json");
        assert!(
            settings["is_template"].is_boolean(),
            "infra/github/repo-settings.json must explicitly set boolean is_template"
        );
        assert_eq!(settings["allow_auto_merge"], true);
        assert_eq!(settings["allow_squash_merge"], true);
        assert_eq!(settings["allow_merge_commit"], false);
        assert_eq!(settings["allow_rebase_merge"], false);
        assert_eq!(settings["delete_branch_on_merge"], true);

        let labels: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(root.join("infra/github/labels.json")).expect("read labels.json"),
        )
        .expect("valid labels.json");
        let label_names: Vec<&str> = labels
            .as_array()
            .expect("labels array")
            .iter()
            .filter_map(|l| l["name"].as_str())
            .collect();
        for required in [
            "auto-merge",
            "do-not-merge",
            "allow-guardrail-change",
            "breaking-change",
        ] {
            assert!(
                label_names.contains(&required),
                "infra/github/labels.json missing '{required}'"
            );
        }

        let policy: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(root.join("infra/github/automerge-policy.json"))
                .expect("read automerge-policy.json"),
        )
        .expect("valid automerge-policy.json");
        assert_eq!(policy["merge_method"], "squash");
        assert_eq!(policy["allow_fork_prs"], false);
        assert_eq!(policy["allow_draft_prs"], false);

        let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("read ci.yml");
        assert!(
            !ci.contains("rust-app-scaffold/"),
            "ci.yml must not hardcode rust-app-scaffold/ image names"
        );
        let cleanup = fs::read_to_string(root.join(".github/workflows/ghcr-cleanup.yml"))
            .expect("read ghcr-cleanup.yml");
        assert!(
            !cleanup.contains("rust-app-scaffold/"),
            "ghcr-cleanup.yml must not hardcode rust-app-scaffold/ image names"
        );

        let has_demo = root.join("services/scaffold-demo").is_dir();

        let release = fs::read_to_string(root.join(".github/workflows/release.yml"))
            .expect("read release.yml");
        assert!(
            release.contains("release:")
                && release.contains("types: [published]")
                && release.contains("RELEASE_NOTES_TEMPLATE.md")
                && release.contains("OCI_SOURCE=https://github.com/")
                && release.contains("ubuntu-24.04-arm"),
            "release.yml must trigger on tag+release, enforce template notes, set dynamic OCI_SOURCE, and build native arm64"
        );
        if has_demo {
            assert!(
                release.contains("DEMO_BEGIN") && release.contains("scaffold-demo"),
                "release.yml must publish scaffold-demo inside DEMO markers while services/scaffold-demo exists"
            );
            let ghcr_compose =
                fs::read_to_string(root.join("compose.ghcr.yaml")).expect("read compose.ghcr.yaml");
            assert!(
                ghcr_compose.contains("DEMO_BEGIN")
                    && ghcr_compose.contains("DEMO_END")
                    && ghcr_compose.contains("scaffold-demo"),
                "compose.ghcr.yaml must include scaffold-demo inside DEMO markers"
            );
            assert!(
                cleanup.contains("DEMO_BEGIN")
                    && cleanup.contains("DEMO_END")
                    && cleanup.contains("scaffold-demo"),
                "ghcr-cleanup.yml must include scaffold-demo inside DEMO markers"
            );
        }
        let remove_demo =
            fs::read_to_string(root.join("scripts/remove-demo.sh")).expect("read remove-demo.sh");
        assert!(
            remove_demo.contains("compose.ghcr.yaml")
                && remove_demo.contains(".github/workflows/release.yml")
                && remove_demo.contains(".github/workflows/rollback.yml")
                && remove_demo.contains(".github/workflows/ghcr-cleanup.yml"),
            "scripts/remove-demo.sh must strip scaffold-demo markers from compose.ghcr.yaml, release.yml, rollback.yml, and ghcr-cleanup.yml"
        );
    }

    #[test]
    fn v12_security_guardrail_and_infra_invariants() {
        let root = workspace_root();

        let policy_sh =
            fs::read_to_string(root.join("scripts/policy-proxy.sh")).expect("read policy-proxy.sh");
        let hygiene = fs::read_to_string(root.join(".github/workflows/pr-hygiene.yml"))
            .expect("read pr-hygiene.yml");
        for protected in [
            "crates/xtask/src/main.rs",
            "crates/xtask/src/tx.rs",
            "crates/xtask/Cargo.toml",
        ] {
            assert!(
                policy_sh.contains(protected),
                "policy-proxy.sh must protect {protected}"
            );
            assert!(
                hygiene.contains(protected),
                "pr-hygiene.yml must protect {protected}"
            );
        }

        let caddy_prod = fs::read_to_string(root.join("infra/ingress/Caddyfile.prod"))
            .expect("read Caddyfile.prod");
        assert!(
            caddy_prod.contains("# FACTORY_ANCHOR:caddy_routes") && caddy_prod.contains(":8080"),
            "Caddyfile.prod must include FACTORY_ANCHOR:caddy_routes and :8080 health listener"
        );

        let ui_caddy = fs::read_to_string(root.join("ui/Caddyfile")).expect("read ui/Caddyfile");
        assert!(
            ui_caddy.contains("persist_config off"),
            "ui/Caddyfile must disable persist_config for read_only containers"
        );

        let alerts = fs::read_to_string(root.join("infra/observability/prometheus/alerts.yml"))
            .expect("read alerts.yml");
        assert!(
            alerts.contains(r#"tier!="studio""#),
            "alerts.yml must exclude tier=\"studio\" from ServiceDown"
        );

        let compose = fs::read_to_string(root.join("compose.yaml")).expect("read compose.yaml");
        assert!(
            compose.contains("http://127.0.0.1:3200/ready"),
            "compose.yaml tempo service must carry a /ready healthcheck"
        );

        for name in [
            "compose.yaml",
            "compose.prod.yaml",
            "compose.llm.yaml",
            "compose.backup.yaml",
            "compose.test.yaml",
        ] {
            let content = fs::read_to_string(root.join(name)).expect("read compose file");
            for (idx, line) in content.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.starts_with("image:") {
                    assert!(
                        !trimmed.ends_with(":latest") && !trimmed.ends_with(":stable"),
                        "{name}:{} must pin an immutable version tag instead of floating tag: {trimmed}",
                        idx + 1
                    );
                }
            }
        }
    }

    fn visit_rs(dir: &Path, f: &mut impl FnMut(&Path)) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                visit_rs(&p, f);
            } else if p.extension().is_some_and(|e| e == "rs") {
                f(&p);
            }
        }
    }
}
