---
name: multiplayer-netcode
description: Designs multiplayer networking for games: authoritative servers, client prediction and reconciliation, interpolation, lag compensation, tick rates, and choosing WebSockets, WebRTC or a game backend. Use for real-time multiplayer prototypes.
---

# Multiplayer netcode

## Steps
1. Choose a model: turn-based (simple request/response), lockstep (deterministic sims), or authoritative server with client prediction (most action games).
2. Server runs the simulation at a fixed tick (20–60 Hz) and validates all inputs.
3. Clients send inputs with sequence numbers, predict locally, and reconcile when server state arrives (replay unacknowledged inputs).
4. Other players are interpolated ~100 ms in the past for smoothness.
5. Lag compensation for hits (rewind to the shooter's view time) if needed.
6. Transport: WebSockets for most web games; WebRTC data channels for lower latency; rooms and matchmaking on the server.
7. Test with simulated latency and packet loss.

## Checks
- Cheating by sending fake positions is impossible because the server decides.
