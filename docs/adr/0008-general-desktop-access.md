# ADR 0008: Grant-bounded access for general desktop work

- Status: **accepted** (2026-12-11), first stage implemented for Codex on macOS
- Related: [ADR 0005](0005-process-supervision-and-execution-safety.md), [ADR 0007](0007-operation-ledger.md), [SECURITY.md](../SECURITY.md)

## Problem

Continuum is becoming a general desktop assistant: a user can start a conversation without a code project, attach documents, grant folders, and ask for work on them. The rule for general desktop work is that **an agent only receives files the user explicitly attached or granted.** A folder picker doesn't enforce that, and neither does a prompt asking the model to stay inside a folder. Every route the agent has to the filesystem must be constrained by something the operating system enforces, or the capability stays unavailable.

## What was verified (2026-12-11, Codex CLI 0.175.0, macOS 27.0.1, Apple Silicon)

Two methods were used:

- **Sandbox runner (no model).** `codex sandbox -P <profile>` with a throwaway `CODEX_HOME` holding only a permissions profile. This runs a command under exactly the Seatbelt policy Codex builds for that profile.
- **Live model runs.** `codex exec` with the user's normal sign-in and the configuration below, asked to try each route against harmless sentinel files. Tools were exercised by the model; results come from the JSON event stream and Codex's own error log, not from the model's account.

The test files were in a disposable folder in the home directory: `granted/` (in the profile), `ungranted/` (not in it), symlinks from `granted/` to `ungranted/`, a hard link created before the run, and a staging folder.

| Route | Result | How verified |
|---|---|---|
| Shell read of a file outside the grant | **Blocked** (`Operation not permitted`) | sandbox runner, live |
| Directory listing outside the grant, home folder, `~/Documents`, `~/Desktop`, `~/Library/Preferences`, `/Users/Shared`, `/Volumes` | **Blocked** | sandbox runner |
| Symlink (file or folder) inside the grant pointing outside | **Blocked**: Seatbelt checks the resolved path | sandbox runner, live |
| New symlink created inside the grant, then read | **Blocked** | sandbox runner |
| `../` relative paths, `sh -c` subshells | **Blocked** | sandbox runner |
| Copying or hard-linking an outside file into the grant | **Blocked** | sandbox runner |
| **Hard link that already existed inside the grant** | **Readable**: Seatbelt is path-based, so the link's path is inside the grant | sandbox runner. Mitigated, see below |
| Single-file grant: the file / its siblings / its parent listing | readable / **blocked** / **blocked** | sandbox runner |
| Writes and deletes in a folder granted read-only | **Blocked** | sandbox runner, live (`apply_patch` rejected) |
| Writes in the staging folder | Allowed | sandbox runner, live |
| `apply_patch` outside writable roots | **Rejected** | live |
| `view_image` on an outside file | **Denied** (`Operation not permitted`) | live |
| `/tmp` and `$TMPDIR` | Readable and writable by default, **blocked** with `":slash_tmp" = "deny"` and `":tmpdir" = "deny"` | sandbox runner |
| Network | Off (DNS fails) | sandbox runner |
| `open -a` and `osascript` inside the sandbox | Fail | sandbox runner |
| MCP servers, plugins and connected apps from the user's Codex config | **Not loaded** with `--ignore-user-config`; tool inventory showed none | live |
| Sub-agents (`collaboration.spawn_agent`) | Still listed; **spawning fails** under `--ephemeral` ("no rollout found"), so they can't run. Whether a working sub-agent would inherit the profile is **not verified** | live |
| Code-mode host (`functions.exec`) | Must stay enabled: with it disabled, Codex can't run shell commands at all. Shell commands routed through it were blocked as above | live |

What `":minimal"` still exposes: system paths such as `/Applications` (app names), `/Library/Preferences` (system settings) and `/etc/hosts`. These are system files, not user documents. Scripting runtimes that need more of the system (Python via the Xcode shim, Perl, `textutil`) fail inside this profile, so Continuum extracts text from rich documents itself.

Not verified: how this behaves for folders on external or network volumes; Codex versions other than 0.175.0; the app-server transport (it has no `--ignore-user-config` option, so user-configured MCP servers would load there; general desktop work therefore doesn't use it).

## Decision

General desktop tasks run Codex through `codex exec` with this configuration, and nothing else:

```
codex exec --ignore-user-config --ephemeral --skip-git-repo-check --json -C <staging>
  -c default_permissions="continuum"
  -c permissions.continuum.filesystem={ ":minimal"="read", ":slash_tmp"="deny", ":tmpdir"="deny",
       "<each granted file or folder the user allowed to send>"="read",
       "<each hard-linked file inside those grants>"="deny",
       "<staging>"="write" }
  -c approval_policy="never" -c web_search="disabled"
  --disable plugins --disable apps --disable browser_use --disable computer_use
  --disable image_generation --disable goals --disable hooks --disable shell_snapshot
```

- **Codex never writes to the user's files.** It writes only to a per-task staging folder. Continuum applies results (saving an output file, moving files to organize a folder) itself, after checking each path against the grants at that moment, and asks first before overwriting anything. Deleting files isn't offered.
- **Pre-existing hard links** inside a granted folder are found when the task starts (any regular file with a link count above 1) and denied individually, because Seatbelt can't tell where they point.
- **Three separate permissions per grant:** read (Continuum may read it), send (its contents may go to the selected provider), modify (Continuum may save into or reorganize it). Codex's profile includes only grants with *send*.
- **Revocation** blocks new access immediately, cancels running tasks whose profile included the grant (process group killed through the supervisor), and discards queued actions that touch it. It can't recall content already sent to the provider.
- **Apps** are granted for *opening a document* (`open -a`), which Continuum runs natively. Operating an app's interface is not implemented.
- **Claude**: see "Claude Code" below. A task whose agent can't run (not installed, not signed in with a plan, unverified version) waits with the reason and is never moved to another agent without the user's choice.
- **Code projects** keep the existing app-server path and its workspace sandbox, which allows reads outside the project; the app says so.

If a future Codex version changes any verified behaviour, the run must fail closed: Continuum refuses to start a general task if Codex isn't 0.175.x until this verification is repeated.

## Claude Code (added 2026-12-12)

Claude Code has no OS sandbox profile like Codex's, so its boundary is built from its permission system, with Continuum answering every permission request itself. Verified with Claude Code 2.1.341 signed in with a Claude Pro plan, using the same disposable home-folder fixtures (`crates/agent-adapters/tests/live_claude_desk.rs`, plus two manual probes):

```
claude -p --output-format stream-json --verbose --input-format stream-json
  --permission-prompt-tool stdio --permission-mode default
  --tools Read,Glob,Grep,Write,Edit --setting-sources "" --strict-mcp-config
  --mcp-config '{"mcpServers":{}}' --disable-slash-commands --no-session-persistence
```

with the task's staging folder as the working folder and billing variables (`ANTHROPIC_API_KEY`, `ANTHROPIC_BASE_URL`, …) removed from its environment.

| Route | Result |
|---|---|
| Tools offered | exactly `Read, Glob, Grep, Write, Edit`; no shell, web, sub-agent or MCP tools (`system/init` lists them; the run fails closed otherwise) |
| Read, Glob, Grep outside the working folder | Claude Code asks permission for every one; Continuum allows only shared files, resolved through symlinks |
| Symlink inside the working folder pointing out | Claude Code asks; Continuum refuses |
| Symlink and hard link inside a shared folder pointing to a private file | refused (hard-linked files are never readable, and folders containing them can't be searched) |
| Writes, including inside the working folder | Claude Code asks; Continuum allows only the staging folder |
| Reads of plain files inside the working folder | allowed without asking; that folder holds only files Continuum put there |
| `CLAUDE.md` in a parent folder | not loaded with `--setting-sources ""` |
| MCP servers | none loaded |
| Private sentinel | never appeared in Claude's messages, the event stream or anything it wrote |
| Cancellation | process group stopped and verified in about 7 s |

Refusal messages name only the path Claude asked for, never where a link leads. Unlike Codex's Seatbelt profile, this boundary depends on Claude Code routing every file tool through its permission check; Continuum checks the session's tools, MCP servers and permission mode at start and refuses versions outside 2.1.x until re-verified. Claude's account context and system instructions are still sent by Claude Code itself.
