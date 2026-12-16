---
name: game-feel-and-juice
description: Makes games feel great: responsive controls, coyote time and input buffering, screen shake, hit stop, particles, squash and stretch, sound cues and camera work, tuned with live parameters. Use for any game prototype that works but feels flat.
---

# Game feel and juice

## Steps
1. Controls first: low input latency, acceleration/deceleration curves, variable jump height, coyote time (~100 ms), input buffering (~100 ms).
2. Feedback for every action: sound, particles, a small animation; bigger for important events.
3. Impact: hit stop (50–100 ms freeze), screen shake (small, decaying, optional in settings), flash on hit, knockback.
4. Animation: squash and stretch on jumps and landings, anticipation before big moves.
5. Camera: smooth follow with look-ahead, small dead zone, shake via offset not position.
6. Expose tuning values in a debug panel and tune by playing.

## Checks
- A new player can tell what happened from feedback alone; motion-sensitive players can turn shake off.
