---
name: performance-profiling
description: Finds and fixes performance problems with measurement: profilers per language (Chrome DevTools, node --prof/clinic, py-spy, cargo flamegraph, pprof), benchmarks before and after, and targeted optimizations. Use when something is slow or uses too much memory.
---

# Performance profiling

## Steps
1. Define the metric and target (p95 latency, page load, memory, CPU) and a reproducible workload.
2. Measure the baseline three times; record it.
3. Profile:
   - Web: Chrome DevTools Performance and Lighthouse; React Profiler.
   - Node: `node --cpu-prof` or clinic.js.
   - Python: `py-spy record -o profile.svg -- python app.py`.
   - Rust: `cargo flamegraph`; Go: `pprof`.
   - Databases: `EXPLAIN ANALYZE` (see `sql-query-tuning`).
4. Fix the top hotspot only (algorithm, N+1 queries, unnecessary work, missing cache, large payloads).
5. Re-measure; keep the change only if it moves the metric.

## Checks
- Before/after numbers in the report; no correctness tests broken.
