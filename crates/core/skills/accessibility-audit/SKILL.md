---
name: accessibility-audit
description: Audit and fix accessibility (WCAG 2.2 AA): semantics, keyboard use, contrast, labels and motion. Use before shipping any user interface.
---

# Accessibility audit

## Checklist
- **Structure:** one `h1`, headings in order, landmarks (`header`, `nav`, `main`, `footer`).
- **Keyboard:** everything works with Tab, Shift+Tab, Enter, Space and Escape; focus order follows the visual order; focus is always visible; no keyboard traps.
- **Names:** every control has an accessible name (label, `aria-label` or text). Icon-only buttons need one too.
- **Images:** informative images have meaningful `alt`; decorative ones have `alt=""`.
- **Contrast:** text 4.5:1 (large text 3:1); UI parts and focus rings 3:1.
- **Forms:** labels tied to inputs, errors announced next to the field and in text (not color alone).
- **Motion:** honor `prefers-reduced-motion`; nothing flashes more than three times a second.
- **Dynamic content:** status messages use `role="status"` or `aria-live="polite"`; dialogs trap focus and restore it when closed.
- **Zoom:** content works at 200% zoom and 320 px width without loss.

## Output
A list of issues by severity (blocker, serious, minor), each with where it is, why it matters, and the fix you made or recommend.
