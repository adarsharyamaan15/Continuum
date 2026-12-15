---
name: analytics
description: Add privacy-respecting analytics and event tracking that answer specific questions. Use when the user wants to know how people use the product.
---

# Analytics

## Steps
1. Write down the questions first ("How many visitors start checkout?").
2. Track only the events that answer them, with clear names (`checkout_started`) and minimal properties.
3. Prefer privacy-friendly tools, and don't collect personal data you don't need. Respect consent rules where they apply.
4. Keep tracking calls in one small module so they're easy to change or remove.
5. Document every event: name, when it fires, and its properties.

## Rules
Analytics keys come from configuration. Never send passwords, payment details or free-text personal data as event properties.
