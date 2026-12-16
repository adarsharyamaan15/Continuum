---
name: data-scripts
description: Writes reliable data-processing scripts (Python with pandas/polars or Node) for cleaning, transforming, joining and exporting files, with validation, logging and reproducible runs. Use for one-off and repeatable data jobs on CSV, JSON or Excel files.
---

# Data scripts

## Steps
1. Inspect inputs first: shape, columns, types, nulls, sample rows (`df.info()`, `df.head()`, `df.describe()`).
2. Write a script with a `main()` that takes input/output paths as arguments; never overwrite inputs.
3. Clean explicitly: types, trimming, date parsing with formats, deduplication keys, unit normalization.
4. Validate: row counts before/after each step, key uniqueness, value ranges; fail loudly on surprises.
5. Output to a new file (CSV/Parquet/XLSX) plus a short summary of what changed.
6. Make it rerunnable and fast on the full data (vectorized operations, polars for large files).

## Checks
- Running it twice produces the same output.
- A summary lists rows dropped and why.
