import assert from "node:assert/strict";
import test from "node:test";

// collections imports the host runtime, which reads these host bridge hooks
// during module initialization. These tests exercise only the pure height index.
Object.assign(globalThis, {
  __sol_createElement: () => 1,
  __sol_createTextNode: () => 2,
  __sol_setProperty: () => {},
  __sol_insertNode: () => {},
  __sol_removeNode: () => {},
  __sol_setText: () => {},
  __sol_isTextNode: () => false,
  __sol_getFirstChild: () => null,
  __sol_getNextSibling: () => null,
  __sol_getParentNode: () => null,
  __sol_state_set: () => {},
});

const { HeightIndex } = await import("./collections.js");

test("height index maps variable pixel offsets to rows", () => {
  const index = new HeightIndex(["a", "b", "c"], (_key, i) => [10, 20, 30][i]);
  assert.equal(index.offset(0), 0);
  assert.equal(index.offset(1), 10);
  assert.equal(index.offset(2), 30);
  assert.equal(index.total, 60);
  assert.equal(index.indexAt(0), 0);
  assert.equal(index.indexAt(9), 0);
  assert.equal(index.indexAt(10), 1);
  assert.equal(index.indexAt(29), 1);
  assert.equal(index.indexAt(30), 2);
});

test("measured row updates adjust following offsets", () => {
  const index = new HeightIndex(["a", "b", "c"], () => 10);
  assert.equal(index.updateMeasured("b", 35), 25);
  assert.equal(index.offset(2), 45);
  assert.equal(index.total, 55);
  assert.equal(index.indexAt(44), 1);
  assert.equal(index.indexAt(45), 2);
});

test("stable keys preserve measured heights through insertion and filtering", () => {
  const original = new HeightIndex(["a", "b", "c"], () => 12);
  original.updateMeasured("b", 30);
  const inserted = new HeightIndex(["x", "a", "b", "c"], () => 12, original);
  assert.equal(inserted.heightAt(2), 30);
  assert.equal(inserted.offset(3), 54);
  const filtered = new HeightIndex(["x", "b", "c"], () => 12, inserted);
  assert.equal(filtered.heightAt(1), 30);
  assert.equal(filtered.offset(2), 42);
});

test("linear construction matches prefix sums across bucket boundaries", () => {
  for (const count of [0, 1, 7, 8, 9, 1025, 100_000]) {
    const keys = Array.from({ length: count }, (_, i) => i);
    const index = new HeightIndex(keys, (_, i) => i % 9 + 1);
    let sum = 0;
    for (const i of keys) {
      assert.equal(index.offset(i), sum);
      assert.equal(index.indexAt(sum), i);
      sum += i % 9 + 1;
    }
    assert.equal(index.total, sum);
  }
});
