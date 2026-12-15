---
name: mobile-ui
description: Design mobile app screens that follow platform conventions: navigation, touch targets, safe areas and states. Use for iOS, Android, React Native or Flutter apps.
---

# Mobile UI

## Rules
- Follow platform conventions (tab bar and navigation stack on iOS, Material on Android) unless there's a strong reason not to.
- Touch targets at least 44×44 pt; spacing between targets.
- Respect safe areas (notch, home indicator) and the keyboard covering inputs.
- Support Dynamic Type or font scaling and dark mode.
- Every screen has loading, empty, error and offline states.
- Keep primary actions within thumb reach; destructive actions need confirmation or undo.

## Check
Small phone and large phone sizes, landscape where it applies, a screen reader (VoiceOver or TalkBack) pass on the main flow.
