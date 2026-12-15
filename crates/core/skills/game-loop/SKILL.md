---
name: game-loop
description: Structure a game: fixed-step update, input, state, collisions, scenes and pause. Use when building browser or desktop games.
---

# Game loop

## Structure
- Separate **update** (game logic at a fixed step, for example 60 per second) from **render** (as often as the screen allows).
- Keep game state in plain data; render from state.
- Input: track pressed keys or touches, and read them in update; support keyboard, mouse or touch, and pause.
- Scenes: title, playing, paused, game over; one place switches between them.
- Collisions: simple shapes first (circles and boxes).
- Save high scores or progress locally.

## Feel
Start the player moving within seconds, give clear feedback (sound, flash, score) for every action, and keep difficulty ramping gently.

## Check
Runs smoothly, can be paused and restarted, and works with the window resized.
