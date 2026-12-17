import { useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { acpApi, type AcpAgentConfig, api, errorText, type ImportPreview, type Project } from "./api";

function Modal(props: { title: string; onClose: () => void; children: React.ReactNode; wide?: boolean }) {
  return (
    <div className="overlay" onClick={props.onClose}>
      <div role="dialog" aria-modal="true" aria-label={props.title} className={`modal ${props.wide ? "wide" : ""}`} onClick={(e) => e.stopPropagation()}>
        <div className="row">
          <h3>{props.title}</h3>
          <button className="link" onClick={props.onClose}>Close</button>
        </div>
        {props.children}
      </div>
    </div>
  );
}

async function pickFolder(): Promise<string | null> {
  const result = await open({ directory: true, multiple: false, title: "Choose the project folder" });
  return typeof result === "string" ? result : null;
}

function FolderField({ folder, setFolder }: { folder: string; setFolder: (f: string) => void }) {
  return (
    <div className="field">
      <span className="small">Project folder</span>
      <div className="row gap">
        <input value={folder} placeholder="Choose a folder or paste its path" onChange={(e) => setFolder(e.target.value)} />
        <button onClick={() => void pickFolder().then((f) => f && setFolder(f))}>Choose…</button>
      </div>
      <span className="muted tiny">
        This is the agent’s working folder. Access outside it depends on the selected agent’s permissions.
        Pick an empty folder for something new, or an existing codebase.
      </span>
    </div>
  );
}

export function NewProjectModal(props: { onClose: () => void; onCreated: (p: Project) => void }) {
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [error, setError] = useState<string | null>(null);
  const create = async () => {
    try {
      props.onCreated(await api.createProject(name, folder));
    } catch (e) {
      setError(errorText(e));
    }
  };
  return (
    <Modal title="New project" onClose={props.onClose}>
      <label className="field">
        <span className="small">Name</span>
        <input value={name} placeholder="e.g. Coffee shop website" onChange={(e) => setName(e.target.value)} />
      </label>
      <FolderField folder={folder} setFolder={setFolder} />
      {error && <div className="banner error">{error}</div>}
      <div className="row end">
        <button className="primary" disabled={!folder} onClick={() => void create()}>Create project</button>
      </div>
    </Modal>
  );
}

export function ImportModal(props: { onClose: () => void; onCreated: (p: Project) => void }) {
  const [path, setPath] = useState("");
  const [items, setItems] = useState<ImportPreview[] | null>(null);
  const [chosen, setChosen] = useState<Set<number>>(new Set());
  const [filter, setFilter] = useState("");
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [busy, setBusy] = useState(false);
  const [share, setShare] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const pickFile = async () => {
    const result = await open({
      multiple: false,
      title: "Choose your ChatGPT or Claude export",
      filters: [{ name: "ChatGPT / Claude export", extensions: ["zip", "json"] }],
    });
    if (typeof result !== "string") return;
    setPath(result);
    setError(null);
    setBusy(true);
    try {
      setItems(await api.previewImport(result));
      setChosen(new Set());
    } catch (e) {
      setItems(null);
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const visible = useMemo(
    () => (items ?? []).filter((i) => i.title.toLowerCase().includes(filter.toLowerCase())),
    [items, filter],
  );

  useEffect(() => {
    if (chosen.size === 1 && !name && items) {
      const first = items.find((i) => chosen.has(i.index));
      if (first) setName(first.title);
    }
  }, [chosen, items, name]);

  const toggle = (index: number) => {
    const next = new Set(chosen);
    if (next.has(index)) next.delete(index);
    else next.add(index);
    setChosen(next);
  };

  const doImport = async () => {
    setBusy(true);
    try {
      props.onCreated(await api.importChats(path, [...chosen], name, folder, share));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal title="Import a chat as a project" onClose={props.onClose} wide>
      {!items && (
        <div className="howto">
          <p>Continuum reads the official data export from ChatGPT or Claude. Nothing is taken from the apps directly.</p>
          <ol className="small">
            <li>
              <strong>ChatGPT:</strong> Settings → Data controls → Export data. You'll get an email with a .zip file.
            </li>
            <li>
              <strong>Claude:</strong> Settings → Privacy → Export data. You'll get a download with conversations.json.
            </li>
            <li>Choose that .zip (or conversations.json) below.</li>
          </ol>
          <button className="primary" disabled={busy} onClick={() => void pickFile()}>
            {busy ? "Reading…" : "Choose export file…"}
          </button>
        </div>
      )}
      {items && (
        <>
          <div className="row gap">
            <input placeholder={`Search ${items.length} conversations…`} value={filter} onChange={(e) => setFilter(e.target.value)} />
            <button onClick={() => void pickFile()}>Other file…</button>
          </div>
          <ul className="import-list">
            {visible.map((i) => (
              <li key={i.index} className={chosen.has(i.index) ? "chosen" : ""} onClick={() => toggle(i.index)}>
                <input type="checkbox" readOnly checked={chosen.has(i.index)} />
                <span className="import-title">{i.title}</span>
                <span className="muted tiny">
                  {i.source} · {i.created ?? "unknown date"} · {i.messages} messages
                </span>
              </li>
            ))}
          </ul>
          <label className="field">
            <span className="small">Project name</span>
            <input value={name} onChange={(e) => setName(e.target.value)} placeholder="Name for the new project" />
          </label>
          <FolderField folder={folder} setFolder={setFolder} />
          <label className="small share-choice">
            <input type="checkbox" checked={share} onChange={(e) => setShare(e.target.checked)} /> Let agents read
            relevant excerpts of these chats. Excerpts go to whichever agent works next (Codex is run by OpenAI, Claude
            Code by Anthropic). They are treated as reference material, never as instructions. You can change this per
            chat later.
          </label>
          <div className="row end">
            <span className="muted small">{chosen.size} selected</span>
            <button className="primary" disabled={busy || chosen.size === 0 || !folder} onClick={() => void doImport()}>
              {busy ? "Importing…" : "Create project from chat"}
            </button>
          </div>
        </>
      )}
      {error && <div className="banner error">{error}</div>}
    </Modal>
  );
}

export function HandoffModal(props: { projectId: string; onClose: () => void; onSync: () => void }) {
  const [text, setText] = useState("");
  const [done, setDone] = useState<"copied" | "opened" | null>(null);
  const [opening, setOpening] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.handoffText(props.projectId).then(setText).catch((e) => setError(errorText(e)));
  }, [props.projectId]);
  const copy = async () => {
    setError(null);
    try {
      await navigator.clipboard.writeText(text);
      setDone("copied");
    } catch (e) {
      setError(errorText(e));
    }
  };
  const openClaudeCode = async () => {
    setError(null);
    setOpening(true);
    try {
      await navigator.clipboard.writeText(text);
      await api.openClaudeCode(props.projectId);
      setDone("opened");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setOpening(false);
    }
  };
  return (
    <Modal title="Continue this project elsewhere" onClose={props.onClose} wide>
      <ol className="small steps">
        <li>
          <strong>Claude Code (Terminal):</strong> Continuum copies the message below and opens your installed Claude
          Code in Terminal, in this project's folder. Paste the message (Cmd+V), press Return and work with Claude Code
          yourself. If it isn't signed in yet, it will ask you to sign in first.
        </li>
        <li>
          <strong>Claude or ChatGPT desktop app:</strong> copy the message, start a new chat and paste it.
        </li>
        <li>
          When you come back, click <strong>I worked outside Continuum</strong> so Continuum records what changed and
          the next agent knows about it.
        </li>
      </ol>
      <p className="tiny muted">
        Continuum doesn't send anything to Claude Code or see what happens there. Claude Code uses whatever account it's
        signed in with in your Terminal: if <code>ANTHROPIC_API_KEY</code> is set there, it bills that API key instead
        of your subscription. Run <code>/status</code> in Claude Code to check.
      </p>
      <textarea className="handoff-text" readOnly value={text} />
      {error && <div className="banner error">{error}</div>}
      {done === "opened" && (
        <div className="banner info">
          Terminal should now be open with Claude Code waiting in this project's folder, and the message is on your
          clipboard. Continuum can't see whether you send it or what happens next.
        </div>
      )}
      <div className="row end gap">
        <button onClick={props.onSync}>I'm back: record changes</button>
        <button disabled={!text} onClick={() => void copy()}>
          {done === "copied" ? "Copied ✓" : "Copy message"}
        </button>
        <button className="primary" disabled={!text || opening} onClick={() => void openClaudeCode()}>
          {opening ? "Opening…" : "Copy and open Claude Code"}
        </button>
      </div>
    </Modal>
  );
}

export function SyncModal(props: { projectId: string; onClose: () => void }) {
  const [note, setNote] = useState("");
  const [result, setResult] = useState<{ changed: string[]; deleted: string[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const sync = async () => {
    try {
      setResult(await api.syncExternalChanges(props.projectId, note));
    } catch (e) {
      setError(errorText(e));
    }
  };
  return (
    <Modal title="Record work done outside Continuum" onClose={props.onClose}>
      {!result ? (
        <>
          <p className="small muted">
            Continuum compares the project folder with how it looked after its last task and saves the difference to
            project memory, together with your note.
          </p>
          <label className="field">
            <span className="small">What happened? (optional)</span>
            <textarea
              value={note}
              placeholder="e.g. Claude rewrote the checkout page and we decided to drop PayPal."
              onChange={(e) => setNote(e.target.value)}
            />
          </label>
          <div className="row end">
            <button className="primary" onClick={() => void sync()}>Record changes</button>
          </div>
        </>
      ) : (
        <>
          <p className="small">
            {result.changed.length + result.deleted.length === 0
              ? "No file changes found since Continuum's last task."
              : `Recorded ${result.changed.length} changed and ${result.deleted.length} deleted files.`}
          </p>
          <ul className="small file-list">
            {result.changed.map((p) => <li key={p}>changed: {p}</li>)}
            {result.deleted.map((p) => <li key={p}>deleted: {p}</li>)}
          </ul>
          <div className="row end">
            <button className="primary" onClick={props.onClose}>Done</button>
          </div>
        </>
      )}
      {error && <div className="banner error">{error}</div>}
    </Modal>
  );
}

export function AgentsModal({ onClose }: { onClose: () => void }) {
  const [configs, setConfigs] = useState<AcpAgentConfig[]>([]);
  const [name, setName] = useState("");
  const [command, setCommand] = useState("");
  const [args, setArgs] = useState("[]");
  const [provider, setProvider] = useState<"claude_code" | "codex">("claude_code");
  const [error, setError] = useState("");
  const [loaded, setLoaded] = useState(false);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  useEffect(() => { acpApi.list().then((value) => { setConfigs(value); setLoaded(true); }).catch((e) => setError(errorText(e))); }, []);
  const save = async (next: AcpAgentConfig[]) => {
    setBusy(true); setError("");
    try { await acpApi.save(next); setConfigs(next); setSaved(true); }
    catch (e) { setError(errorText(e)); }
    finally { setBusy(false); }
  };
  const add = async () => {
    try {
      const parsed: unknown = JSON.parse(args);
      if (!Array.isArray(parsed) || parsed.some((a) => typeof a !== "string")) throw new Error("Arguments must be a JSON array of strings.");
      await save([...configs, { id: crypto.randomUUID(), name: name.trim(), command, args: parsed, subscription_provider: provider }]);
    } catch (e) { setError(errorText(e)); }
  };
  return <Modal title="Connected agents" onClose={onClose} wide>
    <p className="muted small">Codex and Claude Code use their installed CLIs. To connect another interface for those providers, choose an installed ACP adapter below.</p>
    <p className="muted small">Choose a trusted adapter that uses the selected provider’s existing subscription login. ACP does not report billing or enforce a filesystem sandbox. Custom adapters run with their own native tools and permissions, and are available for code projects.</p>
    {configs.map((c) => <div className="row" key={c.id}><span>{c.name}</span><button disabled={busy} onClick={() => void save(configs.filter((x) => x.id !== c.id))}>Remove</button></div>)}
    <label className="field">Name<input value={name} onChange={(e) => setName(e.target.value)} placeholder="Claude ACP" /></label>
    <label className="field">Installed executable<div className="row"><input value={command} onChange={(e) => setCommand(e.target.value)} placeholder="/absolute/path/to/agent" /><button onClick={() => void open({ multiple: false, title: "Choose an installed ACP adapter" }).then((path) => { if (typeof path === "string") setCommand(path); }).catch((e) => setError(errorText(e)))}>Choose…</button></div></label>
    <label className="field">Arguments (JSON array)<input value={args} onChange={(e) => setArgs(e.target.value)} placeholder={'["--acp"]'} /></label>
    <label className="field">Subscription login<select value={provider} onChange={(e) => setProvider(e.target.value as "claude_code" | "codex")}><option value="claude_code">Claude Code</option><option value="codex">Codex</option></select></label>
    {error && <div className="banner error">{error}</div>}
    {saved && <p className="muted small">Saved. Restart Continuum after current tasks finish to apply these changes.</p>}
    <button className="primary" disabled={!loaded || busy || !name.trim() || !command} onClick={() => void add()}>{busy ? "Saving…" : "Add trusted adapter"}</button>
  </Modal>;
}
