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
  /** Present only on older backends. */
  manual?: { available: boolean; detail: string } | null;
}

export interface Project {
  id: string;
  name: string;
  root: string;
  agent: string;
  allow_mixed_handoffs: boolean;
  /** The stack the project started from (see `chat.stacks`). */
  stack: string | null;
  /** "running" while Continuum sets the project up. */
  setup: string | null;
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
  listArchivedProjects: () => invoke<Project[]>("list_archived_projects"),
  /** Archives a project (hides it; nothing is deleted) or restores it. */
  setProjectArchived: (projectId: string, archived: boolean) =>
    invoke<void>("set_project_archived", { projectId, archived }),
  createProject: (name: string, root: string) => invoke<Project>("create_project", { name, root }),
  setProjectHandoffs: (projectId: string, enabled: boolean) =>
    invoke<void>("set_project_handoffs", { projectId, enabled }),
  setProjectAgent: (projectId: string, agent: string) =>
    invoke<void>("set_project_agent", { projectId, agent }),
  projectDetail: (projectId: string) => invoke<ProjectDetail>("project_detail", { projectId }),
  sendMessage: (projectId: string, textInput: string, agent: string, roleId?: string | null, seatId?: string | null) =>
    invoke<string>("send_message", { projectId, textInput, agent, roleId: roleId ?? null, seatId: seatId ?? null }),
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

export interface Grant {
  id: number;
  path: string;
  kind: "file" | "folder";
  access: { read: boolean; send: boolean; modify: boolean };
  created_at: number;
  revoked_at: number | null;
}

export interface AppGrant {
  id: number;
  path: string;
  name: string;
}

export interface DeskEvent {
  seq: number;
  kind: string;
  payload: Record<string, unknown>;
  at: number;
}

export interface DeskAction {
  id: number;
  kind: "save" | "move";
  /** `dir`: a folder, with `files` inside it, saved as a whole. */
  payload: { from?: string; to?: string | null; name?: string; overwrite?: boolean; dir?: boolean; files?: number };
  needs_approval: boolean;
  state: "proposed" | "applied" | "discarded" | "failed";
  outcome: string | null;
}

export interface DeskTask {
  id: string;
  request: string;
  agent: string;
  state:
    | "routing"
    | "handoff"
    | "handed_off"
    | "queued"
    | "running"
    | "blocked"
    | "waiting_agent"
    | "completed"
    | "failed"
    | "cancelled"
    | "interrupted"
    | "skipped";
  grant_ids: number[];
  staging: string | null;
  result: string | null;
  detail: string | null;
  created_at: number;
  seat_id: string | null;
  role_id: string | null;
  team_id: string | null;
  depends_on: string[];
  plan_key: string | null;
  events: DeskEvent[];
  actions: DeskAction[];
}

export interface TeamRun {
  id: string;
  request: string;
  coordinator_seat: string | null;
  state: "planning" | "running" | "completed" | "partial" | "failed" | "cancelled" | "interrupted";
  detail: string | null;
  final_step: string | null;
  /** The project the run works in, if any. */
  project_id: string | null;
  created_at: number;
}

export interface DeskState {
  grants: Grant[];
  apps: AppGrant[];
  tasks: DeskTask[];
  teams: TeamRun[];
}

/** The orchestrator's view of a request sent to one screen. */
export type RoutePreview =
  | { suggest: "none" }
  | { suggest: "seat"; to_seat: string; to_title: string; reason: string }
  | { suggest: "team"; reason: string };

export const desk = {
  state: () => invoke<DeskState>("desk_state"),
  grant: (path: string, read: boolean, send: boolean, modify: boolean) =>
    invoke<Grant>("desk_grant", { path, read, send, modify }),
  setAccess: (grantId: number, read: boolean, send: boolean, modify: boolean) =>
    invoke<boolean>("desk_set_access", { grantId, read, send, modify }),
  revoke: (grantId: number) => invoke<string>("desk_revoke", { grantId }),
  grantApp: (path: string) => invoke<AppGrant>("desk_grant_app", { path }),
  revokeApp: (appId: number) => invoke<boolean>("desk_revoke_app", { appId }),
  submit: (request: string, agent: string, seatId?: string) =>
    invoke<string>("desk_submit", { request, agent, seatId: seatId ?? null }),
  reassign: (taskId: string, agent: string) => invoke<boolean>("desk_reassign", { taskId, agent }),
  /** Answer a handoff the orchestrator or an agent suggested. */
  handoff: (taskId: string, choice: "accept" | "keep" | "team") =>
    invoke<string>("desk_handoff", { taskId, choice }),
  /** Where the orchestrator would send a request (asks no agent). */
  routePreview: (request: string, seatId: string) =>
    invoke<RoutePreview>("desk_route_preview", { request, seatId }),
  cancel: (taskId: string) => invoke<boolean>("desk_cancel", { taskId }),
  teamSubmit: (request: string, coordinatorSeat: string, projectId?: string | null) =>
    invoke<string>("desk_team_submit", { request, coordinatorSeat, projectId: projectId ?? null }),
  teamCancel: (teamId: string) => invoke<void>("desk_team_cancel", { teamId }),
  teamResume: (teamId: string) => invoke<void>("desk_team_resume", { teamId }),
  apply: (actionId: number, folder?: string) => invoke<string>("desk_apply", { actionId, folder: folder ?? null }),
  discard: (actionId: number) => invoke<void>("desk_discard", { actionId }),
  open: (path: string, appId: number) => invoke<string>("desk_open", { path, appId }),
};

export type RoleCategory = "build" | "operate" | "review" | "research" | "plan" | "write" | "data" | "design";

export interface Skill {
  name: string;
  prompt: string;
}

export interface Role {
  id: string;
  name: string;
  category: RoleCategory;
  summary: string;
  instructions: string;
  skills: Skill[];
  suggested_agent: "codex" | "claude-code" | "any";
  builtin: boolean;
}

export type RoleDraft = Omit<Role, "id" | "builtin">;

export interface Seat {
  id: string;
  label: string;
  agent: "codex" | "claude-code";
  role_id: string | null;
  position: number;
  /** The model and effort this screen runs with (null: the agent's default). */
  model?: string | null;
  effort?: string | null;
}

export interface CommandCenterState {
  seats: Seat[];
  roles: Role[];
  categories: { id: RoleCategory; label: string }[];
  max_seats: number;
}

export interface ModelPick {
  model: string | null;
  effort: string | null;
}

export type ModelTier = "light" | "standard" | "strong" | "top";

export interface ModelInfo {
  id: string;
  name: string;
  description: string;
  tier: ModelTier;
  efforts: string[];
  default_effort: string | null;
  is_default: boolean;
}

export interface ModelCatalog {
  codex: ModelInfo[];
  claude: ModelInfo[];
  codex_note: string | null;
}

/** Tokens per run (new input + output) in the user's own recent runs. */
export interface UsageHistory {
  codex_runs: number;
  codex_median: number | null;
  claude_runs: number;
  claude_median: number | null;
}

export type TeamPlan = "best" | "balanced" | "lowest";

/** A member of the team Continuum suggests for a new project. */
export interface TeamMember {
  role_id: string;
  role_name: string;
  category: string;
  /** "codex" or "claude-code". */
  agent: string;
  /** Why this role is on the team. */
  reason: string;
  /** A screen the user already has that fills this place. */
  seat_id: string | null;
  kind: "worker" | "coordinator" | "reviewer";
  /** The model and effort the plan gives this member. */
  model: { pick: ModelPick; label: string; why: string };
}

export interface TeamSuggestion {
  plan: TeamPlan;
  members: TeamMember[];
  team: boolean;
  summary: string;
  /** Roles left out for lack of room. */
  left_out: string[];
}

/** The three plans for a new project, with what the pickers need. */
export interface SuggestionView {
  plans: TeamSuggestion[];
  /** How many more screens can be added. */
  room: number;
  models: ModelCatalog;
  history: UsageHistory;
}

/** A note in the universal memory every agent shares. */
export interface MemoryEntry {
  id: number;
  /** "global", or a project id. */
  scope: string;
  kind: "preference" | "decision" | "fact" | "lesson" | "summary";
  text: string;
  source: string;
  pinned: boolean;
  uses: number;
  seen: number;
  created_at: number;
  updated_at: number;
  last_used_at: number | null;
}

export interface MemoryView {
  entries: MemoryEntry[];
  global: number;
  project: number;
  max: number;
}

export interface ImportReport {
  files: number;
  added: number;
  merged: number;
  conversations: number;
  skipped: string[];
}

export interface TokenStats {
  stats: { prompts: number; chars_offered: number; chars_sent: number; tokens_saved: number };
  codex: { runs: number; chars_per_token: number };
  claude: { runs: number; chars_per_token: number };
  notes_judged: number;
  notes_used: number;
}

export interface RemoteView {
  connected: boolean;
  bot: string | null;
  paired: string | null;
  code: string | null;
  code_expires_at: number | null;
  polling: boolean;
  notify: boolean;
  allow_approvals: boolean;
  last_error: string | null;
}

export const remote = {
  status: () => invoke<RemoteView>("remote_status"),
  connect: (token: string) => invoke<RemoteView>("remote_connect", { token }),
  newCode: () => invoke<RemoteView>("remote_new_code"),
  options: (notify: boolean, allowApprovals: boolean) => invoke<RemoteView>("remote_options", { notify, allowApprovals }),
  disconnect: () => invoke<RemoteView>("remote_disconnect"),
  open: (target: "bot" | "botfather") => invoke<void>("remote_open", { target }),
};

export const memory = {
  importPaths: (paths: string[], scope: string) => invoke<ImportReport>("memory_import", { paths, scope }),
  tokenStats: () => invoke<TokenStats>("token_stats"),
  list: (query: string | null, scope: string | null, projectId: string | null) =>
    invoke<MemoryView>("memory_list", { query, scope, projectId }),
  add: (textInput: string, kind: string, scope: string) => invoke<MemoryEntry>("memory_add", { textInput, kind, scope }),
  update: (id: number, textInput: string, kind: string, pinned: boolean, scope: string) =>
    invoke<boolean>("memory_update", { id, textInput, kind, pinned, scope }),
  remove: (id: number) => invoke<boolean>("memory_delete", { id }),
};

export interface AgentHealthInput {
  codex_ready: boolean;
  claude_ready: boolean;
  codex_used: number;
  claude_used: number;
}

export const cc = {
  teamSuggest: (request: string, stack: string | null, health: AgentHealthInput) =>
    invoke<SuggestionView>("team_suggest", { request, stack, health }),
  teamSetup: (
    members: { role_id: string; agent: string; seat_id: string | null; model: string | null; effort: string | null }[],
  ) => invoke<Seat[]>("team_setup", { members }),
  modelsCatalog: () => invoke<{ models: ModelCatalog; history: UsageHistory }>("models_catalog"),
  seatModel: (seatId: string, model: string | null, effort: string | null) =>
    invoke<boolean>("seat_model", { seatId, model, effort }),
  state: () => invoke<CommandCenterState>("command_center"),
  seatAdd: (label: string, agent: string, roleId: string | null) =>
    invoke<Seat>("seat_add", { label, agent, roleId }),
  seatUpdate: (seatId: string, label: string, agent: string, roleId: string | null) =>
    invoke<boolean>("seat_update", { seatId, label, agent, roleId }),
  seatRemove: (seatId: string) => invoke<boolean>("seat_remove", { seatId }),
  roleSave: (roleId: string | null, draft: RoleDraft) => invoke<Role>("role_save", { roleId, draft }),
  roleDelete: (roleId: string) => invoke<boolean>("role_delete", { roleId }),
};

export function errorText(err: unknown): string {
  return typeof err === "string" ? err : err instanceof Error ? err.message : JSON.stringify(err);
}

export interface AcpAgentConfig {
  id: string;
  name: string;
  command: string;
  args: string[];
  subscription_provider: "claude_code" | "codex";
}
export const acpApi = {
  list: () => invoke<AcpAgentConfig[]>("acp_agents"),
  save: (configs: AcpAgentConfig[]) => invoke<void>("save_acp_agents", { configs }),
};

// ------------------------------------------------- every chat is a project

export interface StackChoice {
  id: string;
  name: string;
  group: string;
  group_label: string;
  summary: string;
  needs: string[];
  needs_labels: string[];
  /** The official setup command, as it would run. */
  command: string | null;
  dev: string | null;
  port: number | null;
  /** Tools this Mac is missing (then a built-in starter is written). */
  missing: string[];
}

export interface ChatStart {
  request: string;
  stack: string | null;
  other_stack: string | null;
  skills: string[];
  agent: string;
  role_id: string | null;
  team: boolean;
  seat_id: string | null;
  inputs: string[];
  /** Roles of every member of the starting team (their skills are installed). */
  roles?: string[];
}

export interface AppSettings {
  projects_root: string;
  default_projects_root: string;
}

export const chat = {
  start: (start: ChatStart) => invoke<Project>("start_chat", { start }),
  stacks: () => invoke<StackChoice[]>("stack_catalog"),
  settings: () => invoke<AppSettings>("app_settings"),
  setProjectsRoot: (path: string | null) => invoke<AppSettings>("set_projects_root", { path }),
  addInputs: (projectId: string, paths: string[]) => invoke<string[]>("project_add_inputs", { projectId, paths }),
  reveal: (projectId: string) => invoke<void>("reveal_project", { projectId }),
};

export interface SkillInfo {
  name: string;
  description: string;
  category: string;
  builtin: boolean;
  /** Which agents get it: both, Claude Code only or Codex only. */
  target?: "both" | "claude" | "codex";
  id: string | null;
}

export const skills = {
  catalog: () => invoke<SkillInfo[]>("skill_catalog"),
  inProject: (projectId: string) => invoke<string[]>("project_skills", { projectId }),
  set: (projectId: string, name: string, on: boolean) => invoke<string[]>("set_project_skill", { projectId, name, on }),
  save: (name: string, description: string, body: string) => invoke<void>("save_custom_skill", { name, description, body }),
  remove: (id: string) => invoke<void>("delete_custom_skill", { id }),
};

export interface RestorePoint {
  id: string;
  label: string;
  at_ms: number;
  files_changed: number;
}

export interface FileChange {
  path: string;
  kind: "added" | "modified" | "deleted";
  additions: number | null;
  deletions: number | null;
}

export interface RestorePlan {
  write: string[];
  remove: string[];
}

export const points = {
  list: (projectId: string) =>
    invoke<{ unavailable: string | null; points: RestorePoint[] }>("restore_points", { projectId }),
  changes: (projectId: string, point: string, from?: string | null) =>
    invoke<FileChange[]>("restore_changes", { projectId, point, from: from ?? null }),
  patch: (projectId: string, point: string, path: string, from?: string | null) =>
    invoke<string>("restore_patch", { projectId, point, path, from: from ?? null }),
  plan: (projectId: string, point: string) => invoke<RestorePlan>("restore_plan", { projectId, point }),
  restore: (projectId: string, point: string) =>
    invoke<{ before: RestorePoint | null; written: number; removed: number }>("restore_to", { projectId, point }),
};

export const preview = {
  start: (projectId: string) => invoke<{ url: string | null }>("preview_start", { projectId }),
  stop: (projectId: string) => invoke<void>("preview_stop", { projectId }),
  status: (projectId: string) => invoke<{ url: string | null }>("preview_status", { projectId }),
  openInBrowser: (projectId: string) => invoke<void>("preview_open_in_browser", { projectId }),
};
