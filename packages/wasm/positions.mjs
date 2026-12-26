// UTF-8 continuation bytes add no code units. A four-byte scalar adds two.
function utf16Units(byte) {
  if (byte < 0x80) return 1;
  if (byte < 0xc0) return 0;
  return byte < 0xf0 ? 1 : 2;
}

const stride = 256;

export class SourceIndex {
  #bytes;
  #lines = [0];
  #utf16 = [0];

  constructor(text) {
    if (typeof text !== "string") throw new TypeError("Expected source text");
    this.#bytes = new TextEncoder().encode(text);
    // Bound the scan even for a document consisting of a single long line.
    let count = 0;
    for (let i = 0; i < this.#bytes.length; i++) {
      const byte = this.#bytes[i];
      if (byte === 10) this.#lines.push(i + 1);
      count += utf16Units(byte);
      if ((i + 1) % stride === 0) this.#utf16.push(count);
    }
  }

  #utf16Offset(offset) {
    const block = Math.floor(offset / stride);
    let count = this.#utf16[block];
    for (let i = block * stride; i < offset; i++) count += utf16Units(this.#bytes[i]);
    return count;
  }

  positionAt(offset, encoding = "utf-16") {
    if (encoding !== "utf-16" && encoding !== "utf-8") {
      throw new TypeError("Expected utf-8 or utf-16");
    }
    if (!Number.isInteger(offset) || offset < 0 || offset > this.#bytes.length) {
      throw new RangeError("Byte offset out of bounds");
    }
    if (offset < this.#bytes.length && utf16Units(this.#bytes[offset]) === 0) {
      throw new RangeError("Offset inside a UTF-8 character");
    }
    if (this.#bytes[offset] === 10 && this.#bytes[offset - 1] === 13) {
      throw new RangeError("Offset inside CRLF");
    }

    let line = 0;
    let end = this.#lines.length;
    while (line + 1 < end) {
      const mid = Math.floor((line + end) / 2);
      if (this.#lines[mid] <= offset) line = mid;
      else end = mid;
    }
    const start = this.#lines[line];
    const character = encoding === "utf-8"
      ? offset - start
      : this.#utf16Offset(offset) - this.#utf16Offset(start);
    return { line, character };
  }
}
