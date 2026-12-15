---
name: browser-extension
description: Build browser extensions (Manifest V3) with minimal permissions and clear UX. Use for Chrome, Edge or Firefox extensions.
---

# Browser extension

## Build
- Manifest V3: a service worker for background logic, content scripts only on the sites they need, and a popup or side panel for UI.
- Ask for the fewest permissions; prefer `activeTab` and optional permissions over broad host access.
- Message between parts with `chrome.runtime.sendMessage` and validate messages.
- Store settings with `chrome.storage`, never secrets in plain code.
- No remote code: everything ships in the package.

## Test
Load it unpacked (chrome://extensions → Developer mode → Load unpacked), check the popup, content script and errors in each context. Write the install steps in the README.
