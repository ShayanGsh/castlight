// Run once with `node app/src/lib/notes.check.mjs`; there is no JS test runner.
import assert from "node:assert/strict";
import { parseInline, parseNotes } from "./notes.ts";

assert.deepEqual(parseInline("plain"), [{ type: "text", text: "plain" }]);
assert.deepEqual(parseInline("**New**"), [{ type: "bold", text: "New" }]);
assert.deepEqual(parseInline("use `set_scene`"), [
  { type: "text", text: "use " },
  { type: "code", text: "set_scene" },
]);
assert.deepEqual(parseInline("see [notes](https://github.com/ShayanGsh/castlight/releases)"), [
  { type: "text", text: "see " },
  { type: "link", text: "notes", url: "https://github.com/ShayanGsh/castlight/releases" },
]);
assert.deepEqual(parseInline("see [notes](https://example.com/x)"), [
  { type: "text", text: "see " },
  { type: "text", text: "notes" },
]);
assert.deepEqual(parseInline("[o](https://github.com/other/repo)"), [
  { type: "text", text: "o" },
]);
assert.deepEqual(parseInline("[x](https://github.com.evil/x)"), [
  { type: "text", text: "x" },
]);
assert.deepEqual(parseInline("**unclosed"), [
  { type: "text", text: "**unclosed" },
]);
assert.deepEqual(parseInline("`unclosed"), [{ type: "text", text: "`unclosed" }]);
assert.deepEqual(parseInline("### heading"), [
  { type: "text", text: "### heading" },
]);

const blocks = parseNotes(
  "**New**\r\n\r\n- one `code`\r\n- two\r\n\r\nPlain line\r\nwrapped [link](https://github.com/ShayanGsh/castlight/issues).\r\n",
);
assert.deepEqual(blocks, [
  { type: "paragraph", tokens: [{ type: "bold", text: "New" }] },
  {
    type: "list",
    items: [
      [
        { type: "text", text: "one " },
        { type: "code", text: "code" },
      ],
      [{ type: "text", text: "two" }],
    ],
  },
  {
    type: "paragraph",
    tokens: [
      { type: "text", text: "Plain line wrapped " },
      { type: "link", text: "link", url: "https://github.com/ShayanGsh/castlight/issues" },
      { type: "text", text: "." },
    ],
  },
]);

assert.deepEqual(parseNotes(""), []);
assert.deepEqual(parseNotes("- "), []);
assert.deepEqual(parseNotes("a\n- b\nc"), [
  { type: "paragraph", tokens: [{ type: "text", text: "a" }] },
  { type: "list", items: [[{ type: "text", text: "b" }]] },
  { type: "paragraph", tokens: [{ type: "text", text: "c" }] },
]);

console.log("notes: all checks passed");
