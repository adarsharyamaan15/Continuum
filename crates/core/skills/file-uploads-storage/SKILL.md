---
name: file-uploads-storage
description: Implements file uploads safely: direct-to-storage presigned uploads (S3, R2, GCS), size and type validation, virus scanning hooks, image processing, private vs public access and cleanup. Use for avatars, documents and media.
---

# File uploads and storage

## Steps
1. Use presigned URLs so files go straight to object storage; the server only signs after checking auth, size and content type.
2. Validate type by content (magic bytes) after upload, not just the extension; cap size.
3. Store metadata (owner, key, size, type, status) in the database; keys are random, never user-provided paths.
4. Private by default; serve via short-lived signed URLs; public CDN only for public assets.
5. Process images (resize, strip EXIF location, convert to AVIF/WebP) in a background job.
6. Clean up orphaned uploads with a scheduled job.

## Checks
- Uploading an HTML or SVG file can't execute scripts on your domain (serve with `Content-Disposition: attachment` or a separate domain).
