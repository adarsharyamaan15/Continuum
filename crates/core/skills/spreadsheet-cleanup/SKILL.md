---
name: spreadsheet-cleanup
description: Clean messy spreadsheets and CSVs: fix headers, types, duplicates, blanks and formats, without losing data. Use before any analysis.
---

# Spreadsheet cleanup

## Steps
1. Never overwrite the original: write cleaned files to `outputs/` (or a new sheet).
2. Find the real header row; give columns short, unique, consistent names.
3. Fix types: dates to ISO (YYYY-MM-DD), numbers without currency symbols or thousands separators, booleans consistent.
4. Trim spaces, unify spellings and case for categories.
5. Find duplicates and blanks; report them and decide (drop, fill, flag) explicitly.
6. Keep a log of every change and the row counts before and after.

## Deliver
The clean file, the change log, and a short note on anything that needs a human decision.
