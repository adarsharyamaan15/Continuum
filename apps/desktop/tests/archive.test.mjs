import test from "node:test";
import assert from "node:assert/strict";
import { projectList, stillOpen } from "../src/archive.ts";

test("the drawer lists active projects, or the archive", () => {
  const active = [{ id: "a" }, { id: "b" }];
  const archived = [{ id: "c" }];
  assert.deepEqual(projectList(active, archived, false), active);
  assert.deepEqual(projectList(active, archived, true), archived);
});

test("an archived or missing project is closed after the list reloads", () => {
  const active = [{ id: "a" }];
  assert.equal(stillOpen("a", active), "a");
  assert.equal(stillOpen("c", active), null);
  assert.equal(stillOpen(null, active), null);
});
