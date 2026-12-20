// The fonts the app names are the fonts it ships: a family named in
// index.css is one a font package loaded in main.tsx defines, or one of
// CSS's own kinds (`system-ui`, `serif`). Inter was named and not shipped
// until 2026-12-11, and so was drawn only where it happened to be installed.
//
// Read from the files with Node: Vitest gives a stylesheet imported as text
// (`?raw`) as empty. Node's types are asked for here, the project's
// tsconfig having none.
/// <reference types="node" />

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const require = createRequire(import.meta.url);

/** The families the font stylesheets loaded in main.tsx define. */
function shipped(): Set<string> {
  const out = new Set<string>();
  for (const [, sheet] of read("./main.tsx").matchAll(/^import "(@fontsource[^"]+\.css)";$/gm)) {
    for (const [, family] of readFileSync(require.resolve(sheet), "utf8").matchAll(/font-family:\s*'([^']+)'/g)) out.add(family);
  }
  return out;
}

/** The families index.css names by name, in its `--font-*` tokens. */
function named(): string[] {
  const out: string[] = [];
  for (const [, stack] of read("./index.css").matchAll(/^\s*--font-[a-z]+:\s*([^;]+);/gm)) {
    for (const [, family] of stack.matchAll(/"([^"]+)"/g)) out.push(family);
  }
  return out;
}

it("names no font it doesn't ship", () => {
  const have = shipped();
  expect(have.size).toBeGreaterThan(0);
  const names = named();
  expect(names.length).toBeGreaterThanOrEqual(3);
  expect(names.filter((family) => !have.has(family))).toEqual([]);
});
