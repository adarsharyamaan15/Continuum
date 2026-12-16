---
name: background-jobs-queues
description: Moves slow or unreliable work to background jobs: queues (BullMQ, Celery, Sidekiq, SQS), retries with backoff, idempotency, scheduling, dead-letter handling and monitoring. Use for emails, imports, media processing and scheduled tasks.
---

# Background jobs and queues

## Steps
1. Identify work that shouldn't block a request (emails, exports, image processing, webhooks out).
2. Choose a queue that fits the stack (BullMQ + Redis for Node, Celery/RQ for Python, Sidekiq for Rails, a database-backed queue for small apps).
3. Jobs carry ids, not large payloads; handlers are idempotent (safe to run twice).
4. Retries with exponential backoff and a max; send poison jobs to a dead-letter queue with the error.
5. Schedules (cron) with a single scheduler instance; timezones explicit.
6. Visibility: a dashboard or logs per job with duration and outcome; alerts on DLQ growth.

## Checks
- Killing a worker mid-job doesn't lose or double-apply work.
