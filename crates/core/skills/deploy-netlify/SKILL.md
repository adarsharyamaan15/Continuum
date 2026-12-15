---
name: deploy-netlify
description: Prepare and document deploying a static or Jamstack site to Netlify. Use when the user wants the site online on Netlify.
---

# Deploy to Netlify

## Prepare
- Know the build command and the output folder (`dist`, `build`, `out`, `public`).
- Add `netlify.toml` with `[build] command` and `publish`, plus redirects for single-page apps (`/* /index.html 200`).
- List environment variables in `.env.example`.

## Deploy
- Needs the user's Netlify account: `npm i -g netlify-cli`, `netlify login`, `netlify deploy` (draft), `netlify deploy --prod` — or drag the output folder into the Netlify dashboard.
- Never deploy to production or log in without the user's go-ahead.

## After
Check the draft URL, then write the steps into the README.
