---
name: bot-commands
description: Build chat bots (Discord, Slack, Telegram) with clear commands, help text, rate limits and safe token handling. Use for any chat bot.
---

# Bot commands

## Build
- Commands with clear names, arguments and a `help` command listing them.
- Reply fast; for slow work, acknowledge first and then follow up.
- Validate arguments and give friendly errors.
- Respect platform rate limits and permissions; ask for the fewest scopes or intents.
- Tokens come from environment variables, never committed; `.env.example` lists them.

## Test
Run it against a private test server or workspace the user owns. Never message real users or channels without the user's go-ahead.
