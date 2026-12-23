// node --test web/space/space.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { hang, owner, push, steady, edges, facets } from "./space.js";

test("a panel hangs on the arc and faces its middle", () => {
  const mid = hang({ x: 0.4, y: 0.4, w: 0.2, h: 0.2 });
  assert.ok(Math.abs(mid.pos[0]) < 1e-9 && mid.pos[2] < -1.3 && Math.abs(mid.yaw) < 1e-9);
  const left = hang({ x: 0, y: 0, w: 0.2, h: 1 });
  assert.ok(left.pos[0] < 0 && left.yaw > 0, "to the left, turned to the right");
});
test("windows beside each other do not overlap", () => {
  const a = hang({ x: 0.17, y: 0, w: 0.25, h: 1 }), b = hang({ x: 0.42, y: 0, w: 0.3, h: 1 });
  assert.ok(Math.hypot(a.pos[0] - b.pos[0], a.pos[2] - b.pos[2]) >= (a.w + b.w) / 2 * 0.95);
});
test("a wide bar bends round the arc, whole", () => {
  const f = facets({ id: "bar-top", x: 0, y: 0, w: 1, h: 0.03 });
  assert.equal(f.length, 14);
  assert.ok(Math.abs(f.reduce((s, p) => s + p.w, 0) - 1) < 1e-9 && new Set(f.map((p) => p.id)).size === 14);
  assert.equal(facets({ id: "Editor", x: 0, y: 0, w: 1, h: 1 }).length, 1);
});
test("a menu belongs to the panel it covers, or the nearest", () => {
  const panes = [{ id: "a", x: 0, y: 0, w: 0.5, h: 1 }, { id: "b", x: 0.5, y: 0, w: 0.5, h: 1 }];
  assert.equal(owner({ x: 0.45, y: 0.1, w: 0.3, h: 0.2 }, panes).id, "b");
  assert.equal(owner({ x: 1.2, y: 0.1, w: 0.1, h: 0.1 }, panes).id, "b");
  assert.equal(owner({ x: 0, y: 0, w: 1, h: 1 }, []), null);
});
test("a stick at rest moves nothing, and a trigger's pull is not a drag", () => {
  assert.equal(push(0.1), 0); assert.ok(Math.abs(push(-1) + 1) < 1e-9);
  assert.equal(steady([0, 0], [10, 10], false), false); assert.equal(steady([0, 0], [30, 0], false), true);
  assert.equal(steady([0, 0], [1, 0], true), true, "once moving, it follows");
  assert.deepEqual(edges([false, true], [true, false]), { down: [true, false], up: [false, true] });
});
