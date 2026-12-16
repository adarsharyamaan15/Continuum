# ADR 0012: Remote control through the user's own Telegram bot

- Status: **accepted** (2026-12-16), implemented; not yet tested against live Telegram
- Related: [ADR 0005](0005-process-supervision-and-execution-safety.md), [ADR 0011](0011-memory-models-and-token-minimizer.md)

## Context

People start long agent runs and walk away. They want to see from their phone how the runs are going, start new work, answer an agent and stop a run that has gone wrong. Continuum is local-first, with no server of its own and no accounts, so remote control must not need a Continuum-hosted relay, an inbound port, or any secret Continuum would have to hold for the user.

WhatsApp needs a Meta business account and a public webhook; Telegram's Bot API lets any user create a bot in a minute and read its messages by outbound long polling. Telegram comes first.

## Decision

### Setup, inside the app (⌁ REMOTE drawer)

1. A link in the drawer opens @BotFather (`t.me/BotFather`); the user creates a bot and copies its token. Continuum never creates bots or accounts for the user.
2. The user pastes the token in a password field. Continuum:
   - checks its shape;
   - checks it with `getMe`;
   - stores it in the macOS Keychain (service "Continuum Telegram bot"); only the bot's username is kept in settings;
   - sets the bot's command menu (`setMyCommands`).
3. Continuum shows a **6-digit pairing code**, valid for 10 minutes and 5 tries. The user sends `/pair <code>` to the bot from their own account. That account and that private chat become the only ones obeyed.

**DISCONNECT** stops polling, deletes the token from the Keychain and forgets the pairing.

### The security gate (`gate()`, unit tested)

- **Private chats only:** messages from groups and channels are ignored without a reply.
- **Before pairing:** only `/pair <code>` gets an answer; everything else is ignored.
- **After pairing:** only the paired user in the paired chat is obeyed; everyone else is ignored without a reply, so a stranger who finds the bot learns nothing. Button presses pass the same user-and-chat check.
- **Approvals are off by default.** Answering an agent's approval request from Telegram needs the REMOTE drawer's option, and the option is checked again when a button is pressed.
- **No shell, no file access:** commands map to the same app actions as the UI (start a project, send a message, cancel, approve, add or search memory). Nothing in a Telegram message is run as a command. Messages to agents are ordinary requests, under the same folder permissions as messages typed in the app.

### Talking to Telegram

- **No library, no open port:** `/usr/bin/curl` with its configuration (URL, method, JSON body) on standard input (`-K -`), so the token never appears in a process list or a log. 10-second connect timeout; a per-call time limit.
- **Keychain:** `/usr/bin/security -i` with the command on standard input, for the same reason.
- **Polling:**
  - `deleteWebhook`, then `getUpdates` long polling (25 s) for messages and button presses only;
  - the offset is saved before each update is handled, so a command never runs twice after a restart;
  - backoff from 2 s to 60 s when Telegram can't be reached;
  - a revoked token (401) stops polling with a message; another reader of the same bot (409) shows a message and retries every 30 s.
- **Messages:** replies over 3,900 characters are split (Telegram's limit is 4,096); buttons use short `callback_data` (`sd:`/`sp:` stop desk or project task, `aa:`/`ad:` approve or deny) within Telegram's 64-byte limit.
- **Restart:** polling starts at launch when a token and a pairing are saved.

### Commands

`/status`, `/new <request>` (starts a new project through `start_chat`), plain text (sent to the current project and screen), `/projects` and `/use N`, `/screens` and `/screen N`, `/stop` (buttons per running task), `/approvals` (approve or deny buttons, if allowed), `/remember <note>`, `/recall <words>`, `/usage` (what the CLIs reported; nothing made up), `/unpair`, `/help`.

### Notifications

Every 6 seconds Continuum compares a snapshot of recent tasks (updated in the last two days, read with indexed `updated_since` queries) and waiting approvals. It sends:
- "✅ finished" with the start of the result;
- "❌ failed" with the reason;
- "⏸ needs you" when a task is handed back or waiting for approval;
- a count of new approval requests.

Notifications can be turned off in the drawer.

## Consequences

- **Remote control with no infrastructure:** Continuum stays local, and the only network traffic is to `api.telegram.org`.
- **Telegram sees the messages:** what the user sends and the results Continuum replies with pass through Telegram's servers (bot chats aren't end-to-end encrypted). The drawer says so. Notifications send only the start of a result.
- **Anyone holding the bot token can read the bot's messages:** the token stays in the Keychain, and DISCONNECT revokes nothing on Telegram's side, so the drawer tells the user how to revoke it in BotFather.
- **One reader per bot:** a second Continuum (or another program) on the same bot causes 409 conflicts; the drawer shows the message.
- **WhatsApp later:** a second transport can reuse the gate, the commands and the notifications; only `call()` and polling are Telegram-specific.
