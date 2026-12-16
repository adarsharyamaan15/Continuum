---
name: e2e-playwright-tests
description: Writes end-to-end tests with Playwright: user-centric locators, auto-waiting assertions, fixtures, authenticated states, network mocking and CI-friendly configuration. Use to test critical user flows in web apps.
---

# End-to-end tests with Playwright

## Steps
1. Install with `npm init playwright@latest` (asks before downloading browsers) or add `@playwright/test`.
2. Test the 3–5 flows that make money or break most: sign up, sign in, core action, checkout (test mode), settings.
3. Locators users see: `getByRole("button", { name: "Save" })`, `getByLabel`, `getByText`; avoid CSS selectors tied to styling.
4. Assertions auto-wait: `await expect(page.getByText("Saved")).toBeVisible()`; never `waitForTimeout`.
5. Auth once in a setup project and reuse `storageState`.
6. Mock third-party calls with `page.route`; seed test data through APIs, not the UI.
7. Config: `webServer` to start the app, traces on first retry, run headless in CI.

## Checks
- Tests pass 10 runs in a row locally; each test is independent.
