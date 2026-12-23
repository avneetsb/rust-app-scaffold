//! Non-blocking async structured logging pool and Prometheus metrics exporter.

use app_config::AppConfig;
use app_core::{AppError, AppResult};
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use std::io;
use tracing_appender::non_blocking::{NonBlockingBuilder, WorkerGuard};
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

/// RAII handle keeping the bounded async log writer thread alive until graceful shutdown.
pub struct LogPoolGuard {
    _guard: WorkerGuard,
    /// Prometheus scrape handle for `/metrics`.
    pub metrics: PrometheusHandle,
}

/// Initialize the non-blocking structured logging pool and Prometheus metrics recorder.
///
/// Always keep the returned [`LogPoolGuard`] alive for the lifetime of `main()` so buffered
/// log events are flushed cleanly on shutdown.
pub fn init(service_name: &str, config: &AppConfig) -> AppResult<LogPoolGuard> {
    let (non_blocking, guard) = NonBlockingBuilder::default()
        .buffered_lines_limit(config.app_log_buffer_lines)
        .lossy(config.app_log_lossy)
        .thread_name("app-log-pool")
        .finish(io::stdout());

    let env_filter =
        EnvFilter::try_new(&config.app_log_level).unwrap_or_else(|_| EnvFilter::new("info"));

    let init_res = if config.app_log_format.eq_ignore_ascii_case("pretty") {
        tracing_subscriber::registry()
            .with(env_filter)
            .with(fmt::layer().pretty().with_writer(non_blocking))
            .try_init()
    } else {
        tracing_subscriber::registry()
            .with(env_filter)
            .with(
                fmt::layer()
                    .json()
                    .with_current_span(true)
                    .with_span_list(true)
                    .with_writer(non_blocking),
            )
            .try_init()
    };

    if let Err(err) = init_res {
        return Err(AppError::Internal(format!("tracing init failed: {err}")));
    }

    let metrics = PrometheusBuilder::new()
        .install_recorder()
        .map_err(|e| AppError::Internal(format!("metrics recorder init failed: {e}")))?;

    tracing::info!(
        service = service_name,
        env = %config.app_env,
        log_buffer_lines = config.app_log_buffer_lines,
        log_lossy = config.app_log_lossy,
        "telemetry pool initialized"
    );

    Ok(LogPoolGuard {
        _guard: guard,
        metrics,
    })
}

/// Record a standardized counter increment for pool/service observability.
pub fn record_event(metric: &'static str, label_key: &'static str, label_val: String) {
    metrics::counter!(metric, label_key => label_val).increment(1);
}
