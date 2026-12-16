---
name: mcp-server-builder
description: Builds Model Context Protocol (MCP) servers that expose tools, resources and prompts to AI agents: tool design, input schemas, stdio and HTTP transports, auth and testing with an MCP inspector. Use when connecting an API or data source to Claude Code, Codex or other agents.
---

# MCP server builder

## Steps
1. Use the official SDK for the language (TypeScript or Python MCP SDKs).
2. Design tools for agents: few, clearly named verbs (`search_issues`, `create_invoice`), precise descriptions saying when to use them, typed input schemas with descriptions, concise text results.
3. Resources for read-only data the agent may load; prompts for reusable workflows.
4. Transport: stdio for local tools; streamable HTTP for remote servers with auth (OAuth or tokens from environment variables).
5. Safety: read-only by default; destructive tools require explicit parameters and say so in descriptions; validate all inputs; paginate large results.
6. Test with the MCP Inspector, then register it in the agent's config (the user decides where).

## Checks
- Errors return helpful messages, not stack traces; no secrets in tool outputs.
