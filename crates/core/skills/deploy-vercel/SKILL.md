---
name: deploy-vercel
description: Prepare and document deploying a web app to Vercel. Use when the user wants the site online on Vercel.
---

# Deploy to Vercel

## Prepare
- Confirm the framework builds locally (`npm run build`).
- List environment variables the app needs and add a `.env.example`.
- Add `vercel.json` only if the defaults don't fit (rewrites, headers).

## Deploy
- Deploying needs the user's Vercel account. Write the exact steps: install the CLI (`npm i -g vercel`), `vercel login`, `vercel` for a preview, `vercel --prod` for production, or connect the Git repository in the dashboard.
- Never run a production deploy, or log in, without the user saying so.

## After
Check the preview URL loads, assets resolve, and API routes work. Write the steps into the README.
