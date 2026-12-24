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
        for svc in ["api-gateway", "ml-service", "scaffold-demo"] {
            let main_rs = root.join("services").join(svc).join("src/main.rs");
            if !main_rs.exists() {
                continue;
            }
            let src = fs::read_to_string(&main_rs).expect("read main.rs");
            assert!(
                src.contains("observe_router"),
                "service '{svc}' must attach app_http::observe_router"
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
    }

    #[test]
    fn no_format_sql_injection_in_statement_calls() {
        let root = workspace_root();
        for dir in ["crates", "services"] {
            visit_rs(&root.join(dir), &mut |path| {
                let src = fs::read_to_string(path).expect("read rs");
                assert!(
                    !src.contains(
                        "Statement::from_sql_and_values(\n            backend,\n            format!"
                    ),
                    "Potential SQL injection via format! in {}",
                    path.display()
                );
            });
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
