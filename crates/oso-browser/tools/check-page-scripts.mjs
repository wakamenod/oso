// Evaluates each of oso's page scripts (crates/oso-browser/src/scripts/*.js) and checks that
// its one expression gives an object whose members are exactly those members.txt names, each a
// function. Making the object touches no page, so it runs in an empty context: no document, no
// window, no require, no process. This reads only the scripts and members.txt; it writes
// nothing and reaches no network. `just page-scripts` runs it.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

// The scripts, found from this file, wherever it is run from.
const DIR = fileURLToPath(new URL("../src/scripts/", import.meta.url));
// The most a script may take to make its object, in milliseconds.
const TIMEOUT = 2000;

// members.txt: `name.js: member member …` per line; `#` begins a comment line.
function readMembers() {
  const members = new Map();
  const lines = readFileSync(join(DIR, "members.txt"), "utf8").split("\n");
  lines.forEach((line, i) => {
    const text = line.trim();
    if (text === "" || text.startsWith("#")) return;
    const match = /^([a-z][a-z0-9-]*\.js):((?:\s+[A-Za-z_$][\w$]*)+)$/.exec(text);
    if (!match) throw new Error(`members.txt:${i + 1}: not \`name.js: member …\`: ${text}`);
    if (members.has(match[1])) throw new Error(`members.txt:${i + 1}: ${match[1]} again`);
    members.set(match[1], match[2].trim().split(/\s+/));
  });
  return members;
}

// The value of `text` in a fresh, empty context.
function evaluate(text, file) {
  return vm.runInNewContext(text, Object.create(null), { filename: file, timeout: TIMEOUT });
}

// What is wrong with the script `file`, whose object should have `expected`.
function check(file, expected) {
  const problems = [];
  // As scripts.rs writes a call: the script, its end's blanks and semicolons cut, then
  // `.member`.
  const script = readFileSync(join(DIR, file), "utf8").trimEnd().replace(/;+$/, "");
  // One expression: in brackets, it is one element, and anything else does not parse.
  const one = evaluate(`[\n${script}\n]`, file);
  if (!Array.isArray(one) || one.length !== 1) {
    return [`${file}: not one expression`];
  }
  const object = one[0];
  if (object === null || typeof object !== "object") {
    return [`${file}: gives ${object === null ? "null" : typeof object}, not an object`];
  }
  const keys = Object.keys(object);
  for (const name of expected) {
    if (!keys.includes(name)) problems.push(`${file}: no member ${name}`);
    else if (typeof object[name] !== "function") problems.push(`${file}: ${name} is not a function`);
  }
  for (const name of keys) {
    if (!expected.includes(name)) problems.push(`${file}: member ${name} is not in members.txt`);
  }
  // Each member, reached as a call reaches it, in a context of its own.
  for (const name of expected) {
    if (typeof evaluate(`${script}.${name}`, file) !== "function") {
      problems.push(`${file}: \`<script>.${name}\` is not a function`);
    }
  }
  return problems;
}

function main() {
  const members = readMembers();
  const files = readdirSync(DIR).filter((name) => name.endsWith(".js")).sort();
  const problems = [];
  for (const file of files) {
    if (!members.has(file)) {
      problems.push(`${file}: not in members.txt`);
      continue;
    }
    try {
      problems.push(...check(file, members.get(file)));
    } catch (error) {
      // Where in the script, and what: the stack's frames are this file's, not the script's.
      const told = error && error.stack ? String(error.stack).split("\n    at ")[0] : String(error);
      problems.push(`${file}: ${told}`);
    }
  }
  for (const file of members.keys()) {
    if (!files.includes(file)) problems.push(`members.txt names ${file}, which is not there`);
  }
  if (problems.length > 0) {
    for (const problem of problems) console.error(`error: ${problem}`);
    process.exit(1);
  }
  console.log(`page scripts: ${files.length} checked`);
}

main();
