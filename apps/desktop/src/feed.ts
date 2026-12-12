// Turns engine events into plain-language conversation lines.
import type { EngineEvent } from "./api";

export type FeedKind = "agent" | "activity" | "info" | "warning" | "handoff" | "success" | "error";

export interface FeedItem {
  kind: FeedKind;
  agent: string | null;
  text: string;
  detail?: string;
}

const NAMES: Record<string, string> = {
  codex: "Codex",
  "claude-code": "Claude Code",
  "mock-claude": "Mock Claude",
  "mock-codex": "Mock Codex",
};

export function agentLabel(id: string | null | undefined): string {
  if (!id) return "Continuum";
  return NAMES[id] ?? id;
}

export function windowLabel(window: string): string {
  if (window === "five_hour") return "5-hour";
  if (window === "weekly") return "weekly";
  return window.replace(/_/g, " ");
}

export function resetsIn(resetsAt: number | null): string {
  if (!resetsAt) return "";
  const ms = resetsAt - Date.now();
  if (ms <= 0) return "resets now";
  // Round up to whole minutes first, so 4h 59.6m reads "5h 0m", never "4h 60m".
  const total = Math.ceil(ms / 60_000);
  const hours = Math.floor(total / 60);
  const minutes = total % 60;
  if (hours >= 24) return `resets in ${Math.round(hours / 24)}d`;
  return hours > 0 ? `resets in ${hours}h ${minutes}m` : `resets in ${minutes}m`;
}

/// Codex wraps commands as `/bin/zsh -lc "…"`; show just the command.
export function cleanCommand(command: string): string {
  const m = command.match(/^\/bin\/(?:ba|z)?sh -l?c ["'](.*)["']$/s);
  return (m ? m[1] : command).replace(/\\"/g, '"');
}

function str(v: unknown): string {
  return typeof v === "string" ? v : v == null ? "" : String(v);
}

export function describe(ev: EngineEvent): FeedItem | null {
  switch (ev.type) {
    case "agent": {
      const e = ev.event;
      const agent = ev.agent;
      switch (e.type) {
        case "message":
          return { kind: "agent", agent, text: str(e.text) };
        case "command_executed": {
          const code = Number(e.exit_code);
          return {
            kind: "activity",
            agent,
            text: `Ran ${cleanCommand(str(e.program))}${code === 0 ? "" : ` (exit ${code})`}`,
          };
        }
        case "file_written":
          return { kind: "activity", agent, text: `Changed ${str(e.path)}` };
        case "file_deleted":
          return { kind: "activity", agent, text: `Deleted ${str(e.path)}` };
        case "error_observed":
          return { kind: "error", agent, text: str(e.message) };
        case "decision_recorded":
          return { kind: "activity", agent, text: str(e.summary) };
        case "quota": {
          const s = e.signal as Record<string, unknown>;
          if (s.kind === "warning")
            return { kind: "warning", agent, text: `${agentLabel(agent)} warned that its usage limit is close.` };
          if (s.kind === "limit_reached")
            return { kind: "error", agent, text: `${agentLabel(agent)} ran out of usage.` };
          return null;
        }
        case "stopped": {
          const reason = (e.reason as Record<string, unknown>).kind;
          if (reason === "crashed")
            return {
              kind: "error",
              agent,
              text: `${agentLabel(agent)} stopped with an error.`,
              detail: str((e.reason as Record<string, unknown>).message),
            };
          if (reason === "graceful_stop")
            return { kind: "info", agent, text: `${agentLabel(agent)} stopped at a safe point.` };
          return null;
        }
        default:
          return null;
      }
    }
    case "system": {
      const d = ev.detail;
      switch (ev.kind) {
        case "agent_selection": {
          const chosen = d.chosen as string | null;
          const considered = (d.considered as { agent: string; verdict: string }[] | undefined) ?? [];
          const others = considered
            .filter((c) => c.agent !== chosen)
            .map((c) => `${agentLabel(c.agent)}: ${c.verdict}`)
            .join(" · ");
          if (!chosen) return null;
          return { kind: "info", agent: null, text: `Assigned to ${agentLabel(chosen)}.`, detail: others || undefined };
        }
        case "handoff_preparing":
          return {
            kind: "warning",
            agent: null,
            text: `${agentLabel(str(d.from))} is close to its limit. Switching to ${agentLabel(str(d.candidate))} after the current step.`,
            detail: str(d.why),
          };
        case "handoff":
          return {
            kind: "handoff",
            agent: null,
            text:
              d.kind === "proactive"
                ? `Handed off from ${agentLabel(str(d.from))} before it ran out. Everything done so far was saved.`
                : `${agentLabel(str(d.from))} stopped. Continuum saved the progress and is handing the task to another agent.`,
            detail: str(d.why),
          };
        case "handoff_deferred":
          return {
            kind: "info",
            agent: null,
            text: `${agentLabel(str(d.agent))} is near its limit, but no other agent is available, so it keeps going.`,
          };
        case "approval_auto_resolved":
          return {
            kind: "info",
            agent: null,
            text: `${agentLabel(str(d.agent))} wanted to ${str(d.action)}. You already decided this earlier (${str(d.decision)}).`,
          };
        case "approval_resolved":
          if (str(d.action).startsWith("continue after")) {
            return {
              kind: "info",
              agent: null,
              text:
                d.decision === "approve"
                  ? `You checked and chose to ${str(d.action)}.`
                  : "You kept the task paused to check that operation first.",
            };
          }
          return { kind: "info", agent: null, text: `You ${d.decision === "approve" ? "approved" : "denied"}: ${str(d.action)}.` };
        case "restart_detected":
          return { kind: "warning", agent: null, text: "Continuum was closed while this was running. Progress is saved." };
        case "agent_terminated":
          return { kind: "warning", agent: null, text: `${agentLabel(str(d.agent))} was stopped.` };
        case "operation_interrupted":
          return {
            kind: "warning",
            agent: null,
            text: `No result was reported for \`${str(d.subject)}\`, so its outcome is unknown.`,
          };
        case "operation_review_requested":
          return { kind: "warning", agent: null, text: `Waiting for you to check the outcome of \`${str(d.subject)}\`.` };
        default:
          return null;
      }
    }
    case "task_finished":
      // The task's final state is shown from the stored task itself.
      return ev.detail ? { kind: "error", agent: null, text: ev.detail } : null;
    default:
      return null;
  }
}
