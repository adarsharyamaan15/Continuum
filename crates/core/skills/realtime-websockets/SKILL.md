---
name: realtime-websockets
description: Adds realtime features: WebSockets or Server-Sent Events, rooms and presence, reconnection with backoff, message ordering, auth and scaling with a pub/sub backend. Use for chat, live dashboards, notifications and collaboration.
---

# Realtime features

## Steps
1. Pick the transport: SSE for server→client streams (simple, HTTP-friendly), WebSockets for two-way, or a hosted service if the user prefers.
2. Auth on connect (token in the first message or cookie), authorize per room/channel.
3. Message envelope: `{ type, id, ts, payload }`; idempotent handling by id; version the protocol.
4. Client: reconnect with exponential backoff and jitter, resubscribe, fetch missed events by last id.
5. Presence and typing indicators with heartbeats and timeouts.
6. Scale out with Redis pub/sub or a message broker; keep servers stateless.

## Checks
- Killing the server and restarting reconnects clients without duplicates or lost updates (test it).
