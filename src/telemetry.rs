use crate::config::{Config, LogFormat};
use anyhow::{Context, Result};
use opentelemetry::{
    global,
    propagation::{Extractor, Injector},
    trace::TracerProvider as _,
    Context, KeyValue,
};
use opentelemetry_otlp::WithExportConfig;
use opentelemetry_sdk::{propagation::TraceContextPropagator, trace::SdkTracerProvider, Resource};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::time::Duration;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

pub(crate) struct TelemetryGuard {
    provider: Option<SdkTracerProvider>,
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        if let Some(provider) = &self.provider {
            if let Err(error) = provider.shutdown_with_timeout(Duration::from_secs(2)) {
                eprintln!("Failed to shut down OpenTelemetry tracer: {error}");
            }
        }
    }
}

pub(crate) fn init(config: &Config) -> Result<TelemetryGuard> {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let provider = if config.observability.otlp_endpoint.is_empty() {
        None
    } else {
        Some(build_provider(config)?)
    };
    let json = config.observability.log_format == LogFormat::Json;
    let registry = tracing_subscriber::registry().with(filter);

    match (json, provider.as_ref()) {
        (true, Some(provider)) => {
            let tracer = provider.tracer("stopco-worker");
            registry
                .with(
                    tracing_subscriber::fmt::layer()
                        .json()
                        .with_target(false)
                        .with_ansi(false),
                )
                .with(tracing_opentelemetry::layer().with_tracer(tracer))
                .init();
        }
        (true, None) => {
            registry
                .with(
                    tracing_subscriber::fmt::layer()
                        .json()
                        .with_target(false)
                        .with_ansi(false),
                )
                .init();
        }
        (false, Some(provider)) => {
            let tracer = provider.tracer("stopco-worker");
            registry
                .with(
                    tracing_subscriber::fmt::layer()
                        .with_target(false)
                        .with_ansi(false),
                )
                .with(tracing_opentelemetry::layer().with_tracer(tracer))
                .init();
        }
        (false, None) => {
            registry
                .with(
                    tracing_subscriber::fmt::layer()
                        .with_target(false)
                        .with_ansi(false),
                )
                .init();
        }
    }

    if let Some(provider) = &provider {
        global::set_text_map_propagator(TraceContextPropagator::new());
        global::set_tracer_provider(provider.clone());
    }
    Ok(TelemetryGuard { provider })
}

fn build_provider(config: &Config) -> Result<SdkTracerProvider> {
    let endpoint = format!(
        "{}/v1/traces",
        config.observability.otlp_endpoint.trim_end_matches('/')
    );
    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_endpoint(endpoint)
        .with_timeout(Duration::from_secs(3))
        .build()
        .context("build OTLP span exporter")?;
    let resource = Resource::builder()
        .with_service_name("stopco-worker")
        .with_attribute(KeyValue::new(
            "service.version",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_attribute(KeyValue::new("node_id", config.node_name.clone()))
        .build();
    Ok(SdkTracerProvider::builder()
        .with_resource(resource)
        .with_batch_exporter(exporter)
        .build())
}

pub(crate) fn inject_trace_context(
    request: reqwest::RequestBuilder,
) -> reqwest::RequestBuilder {
    let mut headers = HeaderMap::new();
    global::get_text_map_propagator(|propagator| {
        propagator.inject_context(&Context::current(), &mut HeaderInjector(&mut headers));
    });
    request.headers(headers)
}

pub(crate) fn extract_trace_context(headers: &HeaderMap) -> Context {
    global::get_text_map_propagator(|propagator| propagator.extract(&HeaderExtractor(headers)))
}

pub(crate) async fn trace_request(
    request: axum::http::Request<axum::body::Body>,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use tracing::Instrument;
    use tracing_opentelemetry::OpenTelemetrySpanExt;

    let parent = extract_trace_context(request.headers());
    let method = request.method().clone();
    let span = tracing::info_span!("mesh_request", method = %method, otel.kind = "server");
    let _ = span.set_parent(parent);
    next.run(request).instrument(span).await
}

struct HeaderInjector<'a>(&'a mut HeaderMap);

impl Injector for HeaderInjector<'_> {
    fn set(&mut self, key: &str, value: String) {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(key.as_bytes()),
            HeaderValue::from_str(&value),
        ) {
            self.0.insert(name, value);
        }
    }
}

struct HeaderExtractor<'a>(&'a HeaderMap);

impl Extractor for HeaderExtractor<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(|value| value.to_str().ok())
    }

    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(|name| name.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry::trace::{SpanContext, SpanId, TraceFlags, TraceId, TraceState};

    fn remote_context() -> Context {
        let span_context = SpanContext::new(
            TraceId::from_hex("0af7651916cd43dd8448eb211c80319c").expect("trace id"),
            SpanId::from_hex("b7ad6b7169203331").expect("span id"),
            TraceFlags::SAMPLED,
            true,
            TraceState::default(),
        );
        Context::default().with_remote_span_context(span_context)
    }

    #[test]
    fn traceparent_roundtrip_preserves_trace_id() {
        let propagator = TraceContextPropagator::new();
        let context = remote_context();
        let mut headers = HeaderMap::new();
        propagator.inject_context(&context, &mut HeaderInjector(&mut headers));
        assert!(headers.contains_key("traceparent"));

        let extracted = propagator.extract(&HeaderExtractor(&headers));
        let extracted_span = extracted.span().span_context();
        assert!(extracted_span.is_remote());
        assert_eq!(
            extracted_span.trace_id(),
            context.span().span_context().trace_id()
        );
    }

    #[test]
    fn request_injection_uses_the_attached_context() {
        global::set_text_map_propagator(TraceContextPropagator::new());
        let context = remote_context();
        let _guard = context.attach();
        let request = inject_trace_context(reqwest::Client::new().get("https://example.com/"))
            .build()
            .expect("build request");
        assert!(request.headers().contains_key("traceparent"));
    }

    #[test]
    fn otlp_provider_builds_without_exporting() {
        let text = include_str!("../deploy/config.minimal.toml").replace(
            "[[nodes]]",
            "[observability]\notlp_endpoint = \"http://127.0.0.1:4318\"\n\n[[nodes]]",
        );
        let config = Config::parse(&text).expect("parse OTLP config");
        let provider = build_provider(&config).expect("build OTLP provider");
        provider.shutdown().expect("shutdown OTLP provider");
    }
}
