---
name: rag-pipeline
description: Builds retrieval-augmented generation: document loading and chunking, embeddings, vector or hybrid search, reranking, grounded prompts with citations and evaluation of answer quality. Use for chat-with-your-docs and knowledge assistants.
---

# RAG pipeline

## Steps
1. Ingest: load documents, clean text, keep source metadata (title, URL/path, section, date).
2. Chunk by structure (headings, paragraphs) at 300–800 tokens with small overlap; keep tables and code blocks intact.
3. Embed with the user's chosen embedding model; store in pgvector, SQLite vector extension or a vector DB.
4. Retrieve hybrid (keyword BM25 + vector), take top 20, rerank to top 5.
5. Prompt: answer only from the provided sources, cite them by id, say "I don't know" when sources don't cover it.
6. Evaluate with a set of real questions: retrieval hit rate, answer faithfulness, citation accuracy.
7. Refresh: re-index changed documents incrementally.

## Checks
- Users can click citations to the source; private documents respect permissions.
