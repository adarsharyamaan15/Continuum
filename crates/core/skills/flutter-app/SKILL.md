---
name: flutter-app
description: Builds Flutter apps: widget composition, state management (Riverpod or Bloc), navigation with go_router, theming, platform channels, testing and release builds. Use for cross-platform apps in Flutter.
---

# Flutter app

## Steps
1. Structure by feature (`lib/features/<name>/`), with presentation, state and data layers.
2. State with Riverpod (or the project's existing choice); keep widgets mostly stateless.
3. Navigation with go_router; deep links configured.
4. Theme with `ThemeData` and `ColorScheme.fromSeed`, Material 3, custom text theme.
5. Async data with repositories; handle loading/error with `AsyncValue`.
6. Tests: unit, widget (`testWidgets`), integration for key flows; `flutter analyze` clean.

## Checks
- Runs on Android and iOS simulators; no overflow stripes at small sizes.
