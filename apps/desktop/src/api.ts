// Typed wrappers around the Rust commands (apps/desktop/src-tauri/src/commands.rs).
import { invoke } from "@tauri-apps/api/core";

export interface Usage {
  window: string;
  percent: number;
  resets_at: number | null;
}

export interface AgentStatus {
  id: string;
  name: string;
  experimental: boolean;
  status: "ready" | "blocked" | "not_installed" | "not_signed_in" | "unavailable";
  detail: string;
  usage: Usage[];
  billing: string;
  blockers: string[];
  warnings: string[];
  verification: string;
  /** Continuing in this agent yourself, separate from automatic runs. */
  manual: { available: boolean; detail: string } | null;
}

export interface Project {
  id: string;
  name: string;
  root: string;
  agent: string;
}

export interface OperationInfo {
  id: string;
  agent: string;
  kind: "command" | "file_change" | "tool_call";
  subject: string;
  lifecycle: string;
  authorization: string;
  certainty: "confirmed" | "partial" | "unknown";
  scope: "none" | "workspace" | "local_system" | "external" | "unknown";
  evidence: string[];
  notes: string[];
  subtask: string | null;
  redo_pending: boolean;
  needs_decision: boolean;
}

export interface TaskInfo {
  id: string;
  request: string;
  state: string;
  agent: string | null;
  created_at: number;
  operations: OperationInfo[];
}

export interface MemoryItem {
  id: number;
  kind: string;
  title: string;
  preview: string;
  source: string;
  at: number;
  shared: boolean;
}

export interface Approval {
  project_id: string;
  task_id: string;
  request_id: string;
  action: string;
  rationale: string;
  reusable: boolean;
  working_directory: string | null;
  kind: "operation_review" | "retry" | "action";
  operation_id: string | null;
}

type Json = Record<string, unknown>;

export type EventBody =
  | { type: "state"; from: string; to: string; reason: string }
  | { type: "agent"; agent: string; event: Json & { type: string } }
  | { type: "system"; kind: string; detail: Json }
  | { type: "checkpoint"; reason: string; valid: boolean }
  | { type: "task_finished"; outcome: string; detail: string | null };

export type EngineEvent = EventBody & { project_id: string; task_id: string };

export interface ProjectDetail {
  project: Project;
  tasks: TaskInfo[];
  memory: MemoryItem[];
  events: EngineEvent[];
  running: boolean;
  approvals: Approval[];
}

export interface ImportPreview {
  index: number;
  source: string;
  title: string;
  created: string | null;
  messages: number;
}

export const api = {
  agentsStatus: () => invoke<AgentStatus[]>("agents_status"),
  listProjects: () => invoke<Project[]>("list_projects"),
  createProject: (name: string, root: string) => invoke<Project>("create_project", { name, root }),
  setProjectAgent: (projectId: string, agent: string) =>
    invoke<void>("set_project_agent", { projectId, agent }),
  projectDetail: (projectId: string) => invoke<ProjectDetail>("project_detail", { projectId }),
  sendMessage: (projectId: string, textInput: string, agent: string) =>
    invoke<string>("send_message", { projectId, textInput, agent }),
  resumeTask: (taskId: string) => invoke<void>("resume_task", { taskId }),
  cancelTask: (taskId: string) => invoke<boolean>("cancel_task", { taskId }),
  answerApproval: (requestId: string, approve: boolean, remember: boolean) =>
    invoke<boolean>("answer_approval", { requestId, approve, remember }),
  previewImport: (path: string) => invoke<ImportPreview[]>("preview_import", { path }),
  importChats: (path: string, indices: number[], name: string, root: string, share: boolean) =>
    invoke<Project>("import_chats", { path, indices, name, root, share }),
  setMemoryShared: (projectId: string, memoryId: number, shared: boolean) =>
    invoke<boolean>("set_memory_shared", { projectId, memoryId, shared }),
  addNote: (projectId: string, note: string) => invoke<void>("add_note", { projectId, note }),
  deleteMemory: (projectId: string, memoryId: number) =>
    invoke<boolean>("delete_memory", { projectId, memoryId }),
  handoffText: (projectId: string) => invoke<string>("handoff_text", { projectId }),
  openClaudeCode: (projectId: string) => invoke<void>("open_claude_code", { projectId }),
  syncExternalChanges: (projectId: string, note: string) =>
    invoke<{ changed: string[]; deleted: string[] }>("sync_external_changes", { projectId, note }),
};

export function errorText(err: unknown): string {
  return typeof err === "string" ? err : err instanceof Error ? err.message : JSON.stringify(err);
}
