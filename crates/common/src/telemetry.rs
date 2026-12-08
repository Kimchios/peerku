//! Structured logs, OpenTelemetry traces and a Prometheus `/metrics` endpoint.

use anyhow::Context;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::{SpanExporter, WithExportConfig};
use opentelemetry_sdk::{Resource, trace::SdkTracerProvider};
use tracing_subscriber::{EnvFilter, Layer, layer::SubscriberExt, util::SubscriberInitExt};

use crate::Settings;

/// Keeps the tracer provider alive; dropping it flushes pending spans.
pub struct Guard {
    provider: Option<SdkTracerProvider>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(p) = self.provider.take() {
            let _ = p.shutdown();
        }
    }
}

/// Installs the global tracing subscriber and starts the metrics listener.
/// Call once, at the top of `main`, inside a Tokio runtime.
pub fn init(settings: &Settings) -> anyhow::Result<Guard> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let fmt_layer = if settings.log_json {
        tracing_subscriber::fmt::layer().json().boxed()
    } else {
        tracing_subscriber::fmt::layer().boxed()
    };

    let provider = match &settings.otlp_endpoint {
        Some(endpoint) => {
            let exporter = SpanExporter::builder()
                .with_tonic()
                .with_endpoint(endpoint.clone())
                .build()
                .context("building OTLP span exporter")?;
            let mut resource = Resource::builder().with_service_name(settings.service);
            if let Some(node) = &settings.node_codename {
                resource = resource
                    .with_attribute(opentelemetry::KeyValue::new("peerku.node", node.clone()));
            }
            Some(
                SdkTracerProvider::builder()
                    .with_batch_exporter(exporter)
                    .with_resource(resource.build())
                    .build(),
            )
        }
        None => None,
    };

    let otel_layer = provider
        .as_ref()
        .map(|p| tracing_opentelemetry::layer().with_tracer(p.tracer(settings.service)));

    tracing_subscriber::registry()
        .with(filter)
        .with(fmt_layer)
        .with(otel_layer)
        .try_init()
        .context("installing tracing subscriber")?;

    metrics_exporter_prometheus::PrometheusBuilder::new()
        .with_http_listener(settings.metrics_addr)
        .install()
        .context("starting Prometheus exporter")?;

    tracing::info!(
        service = settings.service,
        node = settings.node_codename.as_deref().unwrap_or("-"),
        metrics = %settings.metrics_addr,
        "telemetry initialised"
    );
    Ok(Guard { provider })
}
