---
name: visual-qa-loop
description: Verifies UI work visually: runs the app, captures screenshots at several widths with Playwright, inspects them for layout, overflow, contrast and state problems, fixes and re-captures until clean. Use after building or changing any page.
---

# Visual QA loop

## Steps
1. Start the dev server (or open the static file) and note the URL.
2. Capture screenshots with Playwright at 375, 768 and 1440 px, full page:
   ```js
   import { chromium } from "playwright";
   const b = await chromium.launch(); const p = await b.newPage();
   for (const w of [375, 768, 1440]) { await p.setViewportSize({ width: w, height: 900 });
     await p.goto(URL, { waitUntil: "networkidle" }); await p.screenshot({ path: `shots/${w}.png`, fullPage: true }); }
   await b.close();
   ```
   (Install with `npx playwright install chromium` if the user agrees to the download.)
3. Look at each image: overflow, overlapping text, cut-off buttons, misalignment, empty areas, low contrast, broken images, focus styles.
4. Also capture hover/focus/open states for key components and dark mode if supported.
5. Fix, re-capture, compare.
6. Keep the final screenshots in `shots/` and mention them in the summary.

## Checks
- Console has no errors (`page.on("console")`), no 404s for assets.
