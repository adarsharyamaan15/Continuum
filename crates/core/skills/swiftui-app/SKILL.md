---
name: swiftui-app
description: Builds native Apple apps with SwiftUI: app structure, navigation stacks, Observation, async data loading, SwiftData persistence, accessibility, previews and testing. Use for iOS, iPadOS and macOS apps.
---

# SwiftUI app

## Steps
1. Structure: `@main App` → root view with `NavigationStack`/`NavigationSplitView`; feature folders with views and models.
2. State: `@Observable` models (Observation), `@State` for local view state, `@Environment` for shared services.
3. Async: `.task {}` for loading, `async/await` networking with `URLSession`, cancellation handled.
4. Persistence: SwiftData `@Model` for app data, Keychain for secrets.
5. Accessibility: Dynamic Type, VoiceOver labels, sufficient contrast, hit targets ≥ 44 pt.
6. Previews for each view with sample data; unit tests for models; UI tests for key flows.
7. Build with `xcodebuild` from the terminal when an IDE isn't available.

## Checks
- Works in light/dark mode and the largest text size without clipping.
