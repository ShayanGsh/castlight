#!/usr/bin/env node
// Checks that every place Castlight stores its version agrees.
// Usage: node tools/check-version.mjs [tag]
// With a tag (for example v0.2.0), also checks that the tag matches.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

function readJsonVersion(contents) {
  return JSON.parse(contents).version;
}

function readCargoWorkspaceVersion(contents) {
  let inSection = false;
  for (const line of contents.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.startsWith("[")) {
      inSection = trimmed === "[workspace.package]";
      continue;
    }
    if (inSection) {
      const match = trimmed.match(/^version\s*=\s*"([^"]+)"/);
      if (match) return match[1];
    }
  }
  return undefined;
}

const sources = [
  { file: "Cargo.toml", read: readCargoWorkspaceVersion },
  { file: "app/src-tauri/tauri.conf.json", read: readJsonVersion },
  { file: "installer/src-tauri/tauri.conf.json", read: readJsonVersion },
  { file: "app/package.json", read: readJsonVersion },
  { file: "installer/package.json", read: readJsonVersion },
];

function fail(message) {
  console.error(`check-version: ${message}`);
  process.exit(1);
}

const found = [];
for (const source of sources) {
  let contents;
  try {
    contents = readFileSync(join(root, source.file), "utf8");
  } catch (error) {
    fail(`cannot read ${source.file}: ${error.message}`);
  }

  let version;
  try {
    version = source.read(contents);
  } catch (error) {
    fail(`cannot parse ${source.file}: ${error.message}`);
  }

  if (!version) {
    fail(`${source.file} does not define a version`);
  }
  found.push({ file: source.file, version });
}

const expected = found[0].version;
const mismatches = found.filter((entry) => entry.version !== expected);
if (mismatches.length > 0) {
  fail(
    [
      "version mismatch:",
      ...found.map((entry) => `  ${entry.file}: ${entry.version}`),
    ].join("\n"),
  );
}

const tag = process.argv[2];
if (tag !== undefined) {
  const tagVersion = tag.startsWith("v") ? tag.slice(1) : tag;
  if (tagVersion !== expected) {
    fail(`tag ${tag} does not match version ${expected}`);
  }
}

const suffix = tag === undefined ? "" : ` (tag ${tag})`;
console.log(`version ${expected} is consistent${suffix}`);
