---
name: graphql-api
description: Designs and builds GraphQL APIs: schema-first types, resolvers with DataLoader batching, pagination, errors, auth and complexity limits, plus typed clients with codegen. Use when a project uses or wants GraphQL.
---

# GraphQL API

## Steps
1. Design the schema from client needs: nouns as types, connections for lists (cursor pagination), input types for mutations, enums for fixed values.
2. Resolvers: thin, delegating to services; batch and cache per request with DataLoader to avoid N+1.
3. Errors: return typed error unions or `extensions.code`; never leak stack traces.
4. Auth: check permissions in resolvers or directives at field level.
5. Protection: depth/complexity limits, timeouts, persisted queries for public APIs.
6. Clients: GraphQL Code Generator for typed hooks/operations.

## Checks
- Every list is paginated; a sample query's resolver count is bounded (check logs).
