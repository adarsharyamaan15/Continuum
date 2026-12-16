---
name: expo-react-native
description: Builds mobile apps with Expo and React Native: Expo Router navigation, native modules via config plugins, styling, secure storage, push notifications, OTA updates and EAS builds. Use for cross-platform iOS and Android apps.
---

# Expo and React Native

## Steps
1. Create with `npx create-expo-app@latest` (asks first: it downloads packages) and use Expo Router for file-based navigation.
2. Layout with Flexbox; safe areas (`react-native-safe-area-context`); platform differences via `Platform.select`.
3. Data: TanStack Query; local storage with `expo-secure-store` for secrets, SQLite or MMKV for data.
4. Native features through Expo modules (camera, notifications, haptics); add config plugins instead of editing native folders when possible.
5. Performance: FlashList for long lists, memoized row components, Reanimated for animations.
6. Builds and releases with EAS (`eas build`, `eas submit`) only when the user is ready; OTA updates for JS-only fixes.

## Checks
- Test on a small Android and an iPhone simulator; dark mode and dynamic type look right.
