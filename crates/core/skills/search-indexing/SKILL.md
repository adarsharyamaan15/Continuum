---
name: search-indexing
description: Adds search: database full-text search (Postgres tsvector, SQLite FTS5), dedicated engines (Meilisearch, Typesense, OpenSearch) or vector search, with relevance tuning, typo tolerance, filters and indexing pipelines. Use when users need to find content.
---

# Search

## Steps
1. Start simple: database full-text search (Postgres `tsvector` + GIN index, SQLite FTS5) covers many apps.
2. Move to a search engine (Meilisearch/Typesense) when you need typo tolerance, instant search, facets and ranking rules.
3. Add vector search (pgvector or the engine's vectors) only for semantic queries; combine with keyword search (hybrid) for best results.
4. Index pipeline: update on write or via a queue; full reindex script; handle deletes.
5. Relevance: boost titles, recency where it matters; test with 20 real queries and expected top results.
6. UI: highlight matches, show filters, handle no-results with suggestions.

## Checks
- Permissions are enforced in search results.
