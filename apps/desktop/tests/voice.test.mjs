import test from "node:test";
import assert from "node:assert/strict";
import { speakable, unread, listenError, MAX_SPOKEN } from "../src/voice.ts";

test("replies are read without code, markdown or long links", () => {
  const reply = "## Done\n\n**Built** the `navbar`. See [the docs](https://x.dev/a) or https://example.com/page.\n\n```js\nconsole.log(1)\n```\n- tests pass";
  assert.equal(speakable(reply), "Done Built the navbar. See the docs or a link (code) tests pass");
});

test("a long reply is cut at a sentence end and marked", () => {
  const long = "This sentence is fine. ".repeat(60);
  const spoken = speakable(long);
  assert.ok(spoken.length <= MAX_SPOKEN + 2, String(spoken.length));
  assert.ok(spoken.endsWith(". …"), spoken.slice(-10));
});

test("each reply is read once, in order, and empty ones are skipped", () => {
  const seen = new Set();
  assert.deepEqual(unread(seen, [{ id: "a", text: "one" }, { id: "b", text: " " }]), ["one"]);
  assert.deepEqual(unread(seen, [{ id: "a", text: "one" }, { id: "b", text: " " }, { id: "c", text: "two" }]), ["two"]);
});

test("permission errors explain where to allow access", () => {
  assert.match(listenError("not-allowed"), /System Settings/);
  assert.match(listenError("weird"), /weird/);
});
