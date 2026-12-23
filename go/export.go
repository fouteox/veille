package veille

import (
	"cmp"
	"context"
	"log/slog"

	"go.laravel.com/config"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/exporters/otlp/otlptrace/otlptracehttp"
	"go.opentelemetry.io/otel/sdk/resource"
	sdktrace "go.opentelemetry.io/otel/sdk/trace"
	"go.opentelemetry.io/otel/trace"
)

// newExporter returns the exporter that the OTEL_* variables describe, or nil without any. Laravel builds it itself
// only when the application has no tracer provider, and Veille is one: without this, installing it would silently stop
// the traces that the application sends elsewhere.
func newExporter(cfg *config.Config) (trace.TracerProvider, error) {
	if cfg.Tracing.Endpoint == "" {
		return nil, nil
	}
	exporter, err := otlptracehttp.New(context.Background(),
		otlptracehttp.WithEndpointURL(cfg.Tracing.Endpoint),
		otlptracehttp.WithHeaders(cfg.Tracing.Headers),
	)
	if err != nil {
		return nil, err
	}
	attributes := []attribute.KeyValue{}
	for key, value := range cfg.Tracing.ResourceAttributes {
		attributes = append(attributes, attribute.String(key, value))
	}
	service := cmp.Or(cfg.Tracing.ServiceName, cfg.Tracing.ResourceAttributes["service.name"], cfg.App.Name)
	attributes = append(attributes, attribute.String("service.name", service))
	merged, err := resource.Merge(resource.Default(), resource.NewSchemaless(attributes...))
	if err != nil {
		return nil, err
	}

	return sdktrace.NewTracerProvider(
		sdktrace.WithBatcher(loggedExporter{exporter}),
		sdktrace.WithResource(merged),
		sdktrace.WithSampler(sampler(cfg.Tracing)),
	), nil
}

// loggedExporter logs a failed export as Laravel does. OpenTelemetry would log it for information only.
type loggedExporter struct{ sdktrace.SpanExporter }

func (e loggedExporter) ExportSpans(ctx context.Context, spans []sdktrace.ReadOnlySpan) error {
	if err := e.SpanExporter.ExportSpans(ctx, spans); err != nil {
		slog.WarnContext(ctx, "tracing spans couldn't be exported", "error", err, "spans", len(spans))
	}

	return nil
}

func sampler(cfg config.Tracing) sdktrace.Sampler {
	ratio := sdktrace.TraceIDRatioBased(cfg.SamplerRatio)
	switch cfg.Sampler {
	case "always_on":
		return sdktrace.AlwaysSample()
	case "always_off":
		return sdktrace.NeverSample()
	case "traceidratio":
		return ratio
	case "parentbased_always_off":
		return sdktrace.ParentBased(sdktrace.NeverSample())
	case "parentbased_traceidratio":
		return sdktrace.ParentBased(ratio)
	}

	return sdktrace.ParentBased(sdktrace.AlwaysSample())
}
