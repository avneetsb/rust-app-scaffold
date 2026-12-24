//! Non-blocking async structured logging pool, OpenTelemetry OTLP distributed tracing,
//! and Prometheus metrics exporter.

use app_config::AppConfig;
use app_core::{AppError, AppResult};
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use opentelemetry::KeyValue;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::WithExportConfig;
use opentelemetry_sdk::{Resource, trace::SdkTracerProvider};
use std::io;
use tracing_appender::non_blocking::{NonBlockingBuilder, WorkerGuard};
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

/// RAII handle keeping the bounded async log writer thread and OTel trace exporter alive
/// until graceful shutdown.
pub struct LogPoolGuard {
    _guard: WorkerGuard,
    tracer_provider: Option<SdkTracerProvider>,
    /// Prometheus scrape handle for `/metrics`.
    pub metrics: PrometheusHandle,
}

impl Drop for LogPoolGuard {
    fn drop(&mut self) {
        if let Some(provider) = self.tracer_provider.take()
            && let Err(err) = provider.shutdown()
        {
            tracing::warn!(error = ?err, "opentelemetry tracer shutdown returned error");
        }
    }
}

/// Initialize the non-blocking structured logging pool, optional OpenTelemetry OTLP trace
/// exporter (when `OTEL_EXPORTER_OTLP_ENDPOINT` is configured), and Prometheus metrics recorder.
///
/// Always keep the returned [`LogPoolGuard`] alive for the lifetime of `main()` so buffered
/// logs and trace spans are flushed cleanly on shutdown.
pub fn init(service_name: &str, config: &AppConfig) -> AppResult<LogPoolGuard> {
    let (non_blocking, guard) = NonBlockingBuilder::default()
        .buffered_lines_limit(config.app_log_buffer_lines)
        .lossy(config.app_log_lossy)
        .thread_name("app-log-pool")
        .finish(io::stdout());

    let env_filter =
        EnvFilter::try_new(&config.app_log_level).unwrap_or_else(|_| EnvFilter::new("info"));

    let mut tracer_provider: Option<SdkTracerProvider> = None;
    let otel_layer = if let Some(endpoint) = config.otel_exporter_otlp_endpoint.as_deref()
        && !endpoint.trim().is_empty()
    {
        match build_otlp_provider(
            service_name,
            &config.project_name,
            &config.app_env,
            endpoint,
        ) {
            Ok(provider) => {
                let tracer = provider.tracer(service_name.to_string());
                tracer_provider = Some(provider);
                Some(tracing_opentelemetry::layer().with_tracer(tracer))
            }
            Err(err) => {
                // Keep service resilient if collector endpoint is temporarily invalid
                // while surfacing configuration issue explicitly.
                return Err(err);
            }
        }
    } else {
        None
    };

    let init_res = if config.app_log_format.eq_ignore_ascii_case("pretty") {
        tracing_subscriber::registry()
            .with(env_filter)
            .with(otel_layer)
            .with(fmt::layer().pretty().with_writer(non_blocking))
            .try_init()
    } else {
        tracing_subscriber::registry()
            .with(env_filter)
            .with(otel_layer)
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

    metrics::gauge!("app_service_info", "service" => service_name.to_string(), "project" => config.project_name.clone(), "env" => config.app_env.clone()).set(1.0);

    tracing::info!(
        service = service_name,
        project = %config.project_name,
        env = %config.app_env,
        log_buffer_lines = config.app_log_buffer_lines,
        otel_enabled = tracer_provider.is_some(),
        "telemetry pool initialized"
    );

    Ok(LogPoolGuard {
        _guard: guard,
        tracer_provider,
        metrics,
    })
}

fn build_otlp_provider(
    service_name: &str,
    project_name: &str,
    env: &str,
    endpoint: &str,
) -> AppResult<SdkTracerProvider> {
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_endpoint(endpoint)
        .build()
        .map_err(|e| AppError::Config(format!("invalid OTLP exporter config: {e}")))?;

    let resource = Resource::builder()
        .with_service_name(service_name.to_string())
        .with_attributes([
            KeyValue::new("project.name", project_name.to_string()),
            KeyValue::new("deployment.environment", env.to_string()),
        ])
        .build();

    Ok(SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource)
        .build())
}

/// Record a standardized counter increment for pool/service observability.
pub fn record_event(metric: &'static str, label_key: &'static str, label_val: String) {
    metrics::counter!(metric, label_key => label_val).increment(1);
}
