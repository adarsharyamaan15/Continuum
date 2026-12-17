// Voice mode, free: speech goes through what macOS's WebKit already has.
// TALK uses the Web Speech API (`webkitSpeechRecognition`), which WebKit
// backs with Apple's speech recognition; READ ALOUD uses `speechSynthesis`
// (the system voices). No API keys, no Continuum servers, no paid service.
// Apple may process recognition on its servers unless the Mac does it
// on-device; the app says so where the buttons are.

/** Where the READ ALOUD choice is remembered. */
export const SPEAK_KEY = "continuum.voice.readAloud";

/** Longest reply read aloud, in characters; the rest is summarised as "…". */
export const MAX_SPOKEN = 600;

/**
 * A reply made fit to read aloud: code blocks and long links are left out,
 * markdown symbols are dropped, whitespace is collapsed, and a long reply is
 * cut at a sentence end where possible.
 */
export function speakable(text: string, max = MAX_SPOKEN): string {
  let t = text
    .replace(/```[\s\S]*?(```|$)/g, " (code) ")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/https?:\/\/\S+/g, "a link")
    .replace(/^\s{0,3}(#{1,6}|>|[-*+]|\d+\.)\s+/gm, "")
    .replace(/[*_~#|]+/g, "")
    .replace(/\s+/g, " ")
    .trim();
  if (t.length > max) {
    const cut = t.slice(0, max);
    const end = Math.max(cut.lastIndexOf(". "), cut.lastIndexOf("! "), cut.lastIndexOf("? "));
    t = (end > max / 2 ? cut.slice(0, end + 1) : cut.replace(/\s+\S*$/, "")) + " …";
  }
  return t;
}

/** Replies not read yet, in order; marks them as read in `seen`. */
export function unread(seen: Set<string>, replies: { id: string; text: string }[]): string[] {
  const fresh: string[] = [];
  for (const r of replies) {
    if (seen.has(r.id)) continue;
    seen.add(r.id);
    if (r.text.trim()) fresh.push(r.text);
  }
  return fresh;
}

type Recognition = {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  start(): void;
  stop(): void;
  abort(): void;
  onresult: ((e: { resultIndex: number; results: ArrayLike<ArrayLike<{ transcript: string }> & { isFinal: boolean }> }) => void) | null;
  onerror: ((e: { error: string }) => void) | null;
  onend: (() => void) | null;
};

function recognitionClass(): (new () => Recognition) | undefined {
  const w = window as unknown as { SpeechRecognition?: new () => Recognition; webkitSpeechRecognition?: new () => Recognition };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition;
}

export const canListen = () => typeof window !== "undefined" && !!recognitionClass();
export const canSpeak = () => typeof window !== "undefined" && "speechSynthesis" in window;

/** Plain words for a recognition error. */
export function listenError(code: string): string {
  switch (code) {
    case "not-allowed":
    case "service-not-allowed":
      return "Continuum isn't allowed to use the microphone or speech recognition. Allow it in System Settings → Privacy & Security (Microphone and Speech Recognition), then try again.";
    case "audio-capture":
      return "No microphone was found.";
    case "network":
      return "Speech recognition couldn't reach Apple's speech service. Check the connection, or turn on on-device dictation in System Settings → Keyboard → Dictation.";
    case "no-speech":
      return "Didn't hear anything. Press TALK and speak.";
    default:
      return `Speech recognition stopped (${code}).`;
  }
}

/**
 * Starts dictation. `onText` gets the full text heard so far (final plus the
 * words still being recognised) each time it changes. Returns a function that
 * stops listening; `onEnd` runs once listening ends for any reason.
 */
export function listen(opts: {
  onText: (text: string) => void;
  onError: (message: string) => void;
  onEnd: () => void;
  lang?: string;
}): () => void {
  const Rec = recognitionClass();
  if (!Rec) {
    opts.onError("Speech recognition isn't available here. You can still dictate with macOS Dictation (press the microphone key or Fn twice).");
    opts.onEnd();
    return () => {};
  }
  const rec = new Rec();
  rec.lang = opts.lang ?? navigator.language ?? "en-US";
  rec.continuous = true;
  rec.interimResults = true;
  let finalText = "";
  rec.onresult = (e) => {
    let interim = "";
    for (let i = e.resultIndex; i < e.results.length; i++) {
      const r = e.results[i];
      if (r.isFinal) finalText += r[0].transcript;
      else interim += r[0].transcript;
    }
    opts.onText((finalText + interim).trim());
  };
  rec.onerror = (e) => {
    if (e.error !== "aborted") opts.onError(listenError(e.error));
  };
  rec.onend = () => opts.onEnd();
  try {
    rec.start();
  } catch (e) {
    opts.onError(`Couldn't start listening: ${String(e)}`);
    opts.onEnd();
  }
  return () => rec.stop();
}

/** Reads text aloud with the system voice; queued after anything already speaking. */
export function speak(text: string): void {
  if (!canSpeak()) return;
  const words = speakable(text);
  if (!words) return;
  const u = new SpeechSynthesisUtterance(words);
  u.lang = navigator.language || "en-US";
  window.speechSynthesis.speak(u);
}

export function stopSpeaking(): void {
  if (canSpeak()) window.speechSynthesis.cancel();
}

export function readAloudSaved(): boolean {
  try {
    return localStorage.getItem(SPEAK_KEY) === "on";
  } catch {
    return false;
  }
}

export function saveReadAloud(on: boolean): void {
  try {
    if (on) localStorage.setItem(SPEAK_KEY, "on");
    else localStorage.removeItem(SPEAK_KEY);
  } catch {
    // Not remembered; it still works for this session.
  }
}
