---
name: shell-script-safety
description: Writes robust shell scripts: strict mode, quoting, argument parsing, temp files, traps, idempotence and shellcheck-clean code, safe on macOS and Linux. Use when creating or fixing bash/zsh scripts and automation.
---

# Shell script safety

## Steps
1. Start with `#!/usr/bin/env bash` and `set -euo pipefail`; set `IFS=$'\n\t'` when looping over lines.
2. Quote every variable (`"$var"`), use arrays for argument lists, `--` before user-provided paths.
3. Parse arguments with `getopts` or a simple `case`; print usage on `-h`.
4. Temp files with `mktemp` and `trap 'rm -rf "$tmp"' EXIT`.
5. Make it idempotent: check before creating, use `mkdir -p`, don't append duplicates.
6. Portability: BSD vs GNU differences (`sed -i ''` on macOS, `date`, `readlink -f`).
7. Run `shellcheck` if installed and fix warnings.

## Avoid
- `rm -rf $DIR/` with unquoted or possibly empty variables; `eval` of user input; parsing `ls` output.
