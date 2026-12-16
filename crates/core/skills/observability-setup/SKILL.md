---
name: observability-setup
description: Sets up observability: structured logs, metrics, traces (OpenTelemetry), error tracking, dashboards and alerts tied to user-facing symptoms. Use when launching a service or when production issues are hard to diagnose.
---

# Observability

## Steps
1. Structured logs (JSON) with level, timestamp, request id, user id (not personal data), and a consistent message.
2. Errors to an error tracker chosen by the user, with releases and source maps.
3. Metrics: RED for services (rate, errors, duration) and USE for resources; business metrics (sign-ups, orders).
4. Traces with OpenTelemetry auto-instrumentation for HTTP and database calls; propagate trace ids.
5. Dashboards: one per service with the key metrics.
6. Alerts on symptoms (error rate, latency p95, queue backlog) with runbook links, not on every CPU blip.

## Checks
- Logs never contain secrets, tokens or full card numbers.
