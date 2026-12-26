import assert from "node:assert/strict";
import test from "node:test";
import { SourceIndex } from "./index.mjs";
import { SourceIndex as DirectIndex } from "./direct.mjs";

test("Worker and direct share zero-based source positions", () => {
  assert.equal(SourceIndex, DirectIndex);
  const index = new SourceIndex("= T\n\nあ😀 <<missing>>\n");
  assert.deepEqual(index.positionAt(15), { line: 2, character: 6 });
  assert.deepEqual(index.positionAt(15, "utf-8"), { line: 2, character: 10 });
  assert.deepEqual(index.positionAt(22, "utf-16"), { line: 2, character: 13 });
});

test("byte boundaries agree with the original string at line ends and across index blocks", () => {
  for (const text of [
    "", "a\r\nb\n", "\n\n", "a\rb", "\uFEFFéあ😀", "a".repeat(256),
    "x".repeat(255) + "😀\n" + "🌸水aé".repeat(120) + "\r\n終",
  ]) {
    const index = new SourceIndex(text);
    let offset = 0;
    let line = 0;
    let start = 0;
    let column = 0;
    let previous = "";
    for (const scalar of [...text, ""]) {
      if (previous === "\r" && scalar === "\n") {
        assert.throws(() => index.positionAt(offset), RangeError);
      } else {
        assert.deepEqual(index.positionAt(offset), { line, character: column });
        assert.deepEqual(index.positionAt(offset, "utf-8"), { line, character: offset - start });
      }
      const width = Buffer.byteLength(scalar);
      for (let n = 1; n < width; n++) {
        assert.throws(() => index.positionAt(offset + n, "utf-8"), RangeError);
      }
      offset += width;
      column += scalar.length;
      if (scalar === "\n") {
        line++;
        start = offset;
        column = 0;
      }
      previous = scalar;
    }
  }
});

test("invalid positions and encodings are never rounded", () => {
  const index = new SourceIndex("a");
  for (const offset of [-1, 0.5, 2, NaN, Infinity, "1"]) {
    assert.throws(() => index.positionAt(offset), RangeError);
  }
  assert.throws(() => index.positionAt(0, "utf-32"), TypeError);
  assert.throws(() => new SourceIndex(null), TypeError);
});
