// Runs oso's plugin for opencode (crates/oso/src/sessions/driver/opencode/plugin/index.js) with a stand-in for
// opencode, and checks which reads and searches its hook makes a question (ADR 0341, "Where a read leads"), and which
// calls it asks about itself ("The tools that opencode does not have", "oso says which call of a script asks"). It makes a project of its own in a temporary directory, with a socket, and one file in /tmp. It starts no process and
// reaches no network. `just opencode-plugin` runs it.
import fs from "node:fs/promises";
import { realpathSync, mkdtempSync, rmSync } from "node:fs";
import net from "node:net";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { isDeepStrictEqual } from "node:util";

if (process.platform === "win32") {
  console.log("The opencode plugin is not checked on Windows, where oso starts no opencode.");
  process.exit(0);
}

const root = realpathSync(mkdtempSync(join(tmpdir(), "oso-plugin-")));
const at = (path) => join(root, path);
const shared = `/tmp/${basename(root)}.txt`;
let failed = 0;

async function files(paths) {
  for (const path of paths) {
    await fs.mkdir(join(at(path), ".."), { recursive: true });
    await fs.writeFile(at(path), "x\n");
  }
}
const link = (to, path) => fs.symlink(to, at(path));

// The hook of the plugin, for a session in `directory` of `project` that also `reads` other directories.
const usual = async () => [{ name: "read" }, { name: "shell" }];
async function hook(directory, project, tools = usual, reads = undefined) {
  let judge;
  let before;
  let after;
  const asked = [];
  // What the plugin answers by itself, and the events it hears.
  const replies = [];
  let heard = () => {};
  const events = [];
  const emit = async (type, data) => {
    events.push({ type, data });
    heard();
    await new Promise((done) => setTimeout(done, 5));
  };
  const { default: plugin } = await import(pathToFileURL(at("plugin.mjs")));
  const end = await plugin.setup({
    options: { socket: at("sock"), hook: true, reads },
    location: { directory, project: { directory: project } },
    mcp: {
      transform: async (change) => change({ list: () => [], remove() {} }),
      list: async () => ({ data: [
        ...["oso", "wiki"].map((name) => ({ name, status: { status: "connected" } })),
        ...["pending", "failed", "disabled"].map((status) => ({ name: status, status: { status } })),
        { name: "untold" },
      ] }),
    },
    tool: { list: tools, hook: async (name, given) => name === "execute.before" ? (before = given) : (after = given) },
    permission: {
      reply: async (reply) => void replies.push(reply),
      hook: async (_, given) => (judge = given),
      // As opencode does with a request that its rules allow: the hook's word counts, and the person answers a question.
      async assert(request) {
        const it = { effect: "allow", ...request };
        await judge(it);
        if (it.effect !== "allow") asked.push(request);
        if (it.effect !== "allow" && !answers.yes) throw new Error("refused");
      },
    },
    event: {
      async *subscribe({ signal }) {
        const stopped = new Promise((done) => signal.addEventListener("abort", done));
        while (!signal.aborted) {
          while (events.length > 0) yield events.shift();
          await Promise.race([stopped, new Promise((done) => (heard = done))]);
        }
      },
    },
    session: { interrupt: async () => {}, wait: async () => {}, context: async () => wrote.messages },
  });
  return { judge, end, asked, before, after, replies, emit };
}
const answers = { yes: true };
// What the agent wrote, as opencode keeps it.
const wrote = { messages: [] };

// What becomes of `request`, which opencode would allow: "allow", "ask" or "fails".
async function outcome(judge, request) {
  const it = { effect: "allow", resources: [], ...request };
  try {
    await judge(it);
  } catch {
    return "fails";
  }
  return it.effect;
}
const read = (...resources) => ({ action: "read", resources });
// The request for a call that opencode asks about first, as it is written as outside: about `dir`.
let calls = 0;
const after = (dir, request) => {
  const source = { type: "tool", messageID: "msg_1", id: `call_${(calls += 1)}` };
  return { dir, ...request, sessionID: "ses_1", source };
};
const search = (action, path, include) => ({ action, resources: ["word"], metadata: { root: ".", path, include } });
const grep = (path, include) => search("grep", path, include);
const glob = (path) => search("glob", path);

async function expect(judge, point, wanted, requests) {
  for (const [name, request] of Object.entries(requests)) {
    const { dir, ...its } = request;
    if (dir !== undefined) {
      const about = { action: "external_directory", resources: [join(dir, "*")], metadata: undefined };
      const first = await outcome(judge, { ...its, ...about });
      if (first !== "ask") throw new Error(`${name}: ${dir} was not asked about`);
    }
    const got = await outcome(judge, its);
    if (got === wanted) continue;
    failed += 1;
    console.error(`point ${point}: ${name}: ${got}, not ${wanted}`);
  }
}

const server = net.createServer((socket) => socket.resume()).listen(at("sock"));
try {
  // Under a name that every node takes for a module: the older ones take a .js file for one only by a package.json.
  const text = new URL("../src/sessions/driver/opencode/plugin/index.js", import.meta.url);
  await fs.copyFile(fileURLToPath(text), at("plugin.mjs"));
  await files(["p/own.txt", "p/sub/f.txt", "p/.env", "p/web/api/x.txt", "p/lib/b/y.txt", "p/sec/c/y.txt"]);
  await files(["p2/near.txt", "out/secret.txt", "out/dir/s.txt", "out/.env"]);
  await link(at("out/secret.txt"), "p/file");
  await link(at("out/dir"), "p/dir");
  await link("../own.txt", "p/sub/inside");
  await link(at("p/file"), "p/sub/twice");
  await link(".env", "p/plain");
  await link("loop", "p/loop");
  await link(at("p2"), "p/alike");
  await link(at("out/secret.txt"), "p/web/AGENTS.md");
  await link(at("out/secret.txt"), "p/lib/CLAUDE.md");
  await link("../.env", "p/sec/AGENTS.md");
  await files(["p/fine/x.txt", "p/inner/f.txt", "out2/f.txt"]);
  await link(at("p/fine"), "p/inner/alias");
  await link(at("p/web"), "p/inner/web");
  await link(at("out/secret.txt"), "p/inner/AGENTS.md");
  await link("secret.txt", "out/stays");
  await link(at("p/own.txt"), "out/back");
  await link(at("p2/near.txt"), "out/leaves");
  await link(at("p2"), "out/away");
  await link(at("out"), "ol");
  await link(at("p"), "second");
  await link(at("out/dir"), "p/~");
  await fs.mkdir(at("p/m1:"));

  const { judge, end } = await hook(at("p"), at("p"));
  await expect(judge, "1, the path from the session's directory", "allow", {
    "a file": read("own.txt"),
    "a file by its whole path": read(at("p/sub/f.txt")),
    "a search with no path": grep(),
    "a search in a directory": grep("sub"),
    "a search by a whole path": glob(at("p/sub")),
    "a listing with no path": glob(),
  });
  await expect(judge, "2 and 4, a link that stays inside", "allow", {
    "a file": read("sub/inside"),
    "a search": grep("sub/inside"),
  });
  await expect(judge, "2 and 4, a link that leads out", "ask", {
    "a file": read("file"),
    "a file by its whole path": read(at("p/file")),
    "through a directory": read("dir/s.txt"),
    "a directory": read("dir"),
    "a link to a link": read("sub/twice"),
    "to a place whose name begins alike": read("alike/near.txt"),
    "the second of two": read("own.txt", "file"),
    "a search at a file": grep("file"),
    "a search at a directory": grep("dir"),
    "a search by a longer way": grep("sub/../dir"),
    "a listing": glob("dir"),
  });
  await expect(judge, "4, outside, and it stays where the person was asked about", "allow", {
    "a file": after(at("out"), read(at("out/secret.txt"))),
    "a file further down": after(at("out"), read(at("out/dir/s.txt"))),
    "a file that is not there": after(at("out"), read(at("out/none.txt"))),
    "the directory": after(at("out"), read(at("out"))),
    "a search in it": after(at("out"), grep(at("out"))),
    "a link in it that stays": after(at("out"), read(at("out/stays"))),
    "the directory is a link": after(at("ol"), read(at("ol/secret.txt"))),
    "a search in one that is a link": after(at("ol"), grep(at("ol"))),
    "a link in it back into the project": after(at("out"), read(at("out/back"))),
    "with no directory told": read(at("out/secret.txt")),
    "a link that stays, with none told": read(at("out/stays")),
  });
  await expect(judge, "4, outside, and it leads out of where the person was asked about", "ask", {
    "a link to a file": after(at("out"), read(at("out/leaves"))),
    "a search at it": after(at("out"), grep(at("out/leaves"))),
    "through a linked directory": after(at("out"), read(at("out/away/near.txt"))),
    "by the directory's second name": after(at("ol"), read(at("ol/leaves"))),
    "a file whose directory begins alike": after(at("out"), read(at("out2/f.txt"))),
    "with no directory told": read(at("out/leaves")),
    "another directory was asked about": after(at("out/dir"), read(at("out/secret.txt"))),
    "a link in the project, and that question was for elsewhere": after(at("p2"), read("file")),
  });
  // Asked about, with the read still to come: opencode asks by itself, and two calls at once, one of a subagent.
  const about = (request, dir, effect) =>
    judge({ ...request, action: "external_directory", resources: [`${dir}/*`], effect });
  const first = { ...after(undefined, grep(at("out/away"))) };
  const second = { ...first, sessionID: "ses_2", metadata: { root: ".", path: at("ol") } };
  await about(first, at("out/away"), "ask");
  await about(second, at("ol"), "allow");
  await expect(judge, "4, two calls at once", "allow", { "the first": first, "the second": second });
  // What was asked about counts for that call alone, and once.
  const once = after(at("out/away"), read(at("out/away/near.txt")));
  await expect(judge, "4, a linked directory that was asked about", "allow", { "its file": once });
  const { dir: _, ...again } = once;
  await expect(judge, "4, a question of an earlier call", "ask", {
    "the same id": { ...again, resources: [at("out/leaves")] },
  });
  // The system's own link: /tmp is /private/tmp on a Mac.
  await fs.writeFile(shared, "x\n");
  await expect(judge, "4, /tmp", "allow", {
    "by /tmp": after("/tmp", read(shared)),
    "by its real name": after(realpathSync("/tmp"), read(join(realpathSync("/tmp"), basename(shared)))),
    "asked about by the other name": after(realpathSync("/tmp"), read(shared)),
    "one that is not there": after("/tmp", read(`${shared}.none`)),
  });
  await expect(judge, "4, not a read", "ask", {
    "another directory": { action: "external_directory", resources: [at("out/*")] },
    "a command": { action: "shell", resources: ["cat own.txt"] },
    "an edit": { action: "edit", resources: ["own.txt"] },
  });
  await expect(judge, "5, .env by either name", "ask", {
    "its own": read(".env"),
    "a link of another name": read("plain"),
    "a search at that link": grep("plain"),
    "a search that names it": grep(undefined, ".env"),
    "one outside": read(at("out/.env")),
  });
  await expect(judge, "6, a path that is not there", "allow", {
    "a file": read("none.txt"),
    "a directory too": read("none/none.txt"),
  });
  await expect(judge, "6, one below a link", "ask", { "a file": read("dir/none.txt") });
  await expect(judge, "7, what cannot be told", "ask", {
    "a loop": read("loop"),
    "a search at a loop": grep("loop"),
    "a search at nothing": grep("none"),
    "the home directory": grep("~/x"),
    "the home directory, and one here is called so": grep("~"),
    "another machine": grep("m1:/x"),
    "another machine, and a directory here is called so": grep("m1:"),
    "a read on another machine": read("m1:/x"),
  });
  await expect(judge, "AGENTS.md, one that leads out", "ask", {
    "beside the file": read("web/x.txt"),
    "above it": read("web/api/x.txt"),
    "beside a directory": read("web/api"),
    "CLAUDE.md": read("lib/b/y.txt"),
    "one that leads to .env": read("sec/c/y.txt"),
  });
  // opencode looks above where a file really is, and not above the link that led to it.
  await expect(judge, "AGENTS.md, above a link", "allow", { "beside the link": read("inner/alias/x.txt") });
  await expect(judge, "AGENTS.md, above a link", "ask", {
    "beside the real file": read("inner/web/x.txt"),
    "a file beside the link": read("inner/f.txt"),
  });
  // opencode takes ".." away by the text, so this is a place in the project, and not beside where the link leads.
  await expect(judge, "1, .. behind a link", "allow", {
    "a file": read("dir/../own.txt"),
    "a search": grep("dir/../sub"),
    "a search by a whole path": glob(`${at("p/dir")}/../sub`),
  });
  // opencode gives none to a search.
  await expect(judge, "AGENTS.md, a search", "allow", { "below it": grep("web/api") });

  // It fails, or takes too long: never through.
  const { realpath } = fs;
  fs.realpath = async () => {
    throw new Error("broken");
  };
  await expect(judge, "7, a look that fails", "ask", { "a read": read("own.txt"), "a search": grep() });
  fs.realpath = () => {
    throw new Error("broken at once");
  };
  await expect(judge, "7, a look that fails at once", "ask", { "a read": read("own.txt"), "a search": grep() });
  fs.realpath = () => new Promise(() => {});
  const began = Date.now();
  await expect(judge, "7, a look with no end", "ask", { "a read": read("own.txt") });
  const took = Date.now() - began;
  if (took < 1900 || took > 10000) {
    failed += 1;
    console.error(`point 7: it waited ${took} ms, not about 2 s`);
  }
  fs.realpath = realpath;
  end();

  // A tool that is not opencode's asks before it runs, and one of opencode's by its own request.
  const schema = Object.assign(() => {}, { ast: {} });
  const plain = { type: "object", properties: {} };
  const list = ["read", "shell", "execute"].map((name) => ({ id: name, name, input: schema }));
  list.push({ id: "db_drop", name: "drop", input: plain, options: { namespace: "db" } });
  list.push({ id: "wiki_find", name: "find", input: plain, options: { namespace: "wiki" } });
  list.push({ id: "oso_look", name: "look", input: plain, options: { namespace: "oso" } });
  list.push({ id: "grep", name: "grep", input: plain });
  const added = await hook(at("p"), at("p"), async () => list);
  const runs = async (tool, input, more, agent = { name: tool, input }) => {
    const info = list.find(({ id }) => id === tool);
    const call = { tool, input, info, codemode: false, sessionID: "ses_1", messageID: "msg_1", id: "call_1", ...more };
    const part = { id: "call_1", name: agent.name, state: { input: agent.input } };
    wrote.messages = [{ id: "msg_0" }, { id: "msg_1", content: agent.none ? [] : [{ type: "text" }, part] }];
    added.asked.length = 0;
    try {
      await added.before(call);
    } catch {
      return "refused";
    }
    return added.asked.length;
  };
  const says = () => {
    const [{ file, patch }] = added.asked[0].metadata.files;
    const { script, changed, known, ...said } = JSON.parse(patch.split("\n+")[2].split("\n")[0]);
    const is = Object.entries({ script, changed, known }).flatMap(([name, value]) => (value ? [name] : []));
    return { file, ...said, is: is.join() };
  };
  const tell = (point, got, wanted) => {
    if (isDeepStrictEqual(got, wanted)) return;
    failed += 1;
    console.error(`tools: ${point}: ${JSON.stringify(got)}, not ${JSON.stringify(wanted)}`);
  };
  tell("one of opencode's", await runs("shell", { command: "ls" }), 0);
  tell("an added one", await runs("db_drop", { name: "a\nb" }), 1);
  tell("what it says", says(), { file: "oso\0asks", tool: "db_drop", input: { name: "a\nb" }, is: "" });
  tell("whose it is", added.asked[0].source, { type: "tool", messageID: "msg_1", id: "call_1" });
  tell("an added one in a script", await runs("db_drop", {}, { codemode: true, id: "call_2" }), 1);
  tell("what it says", says(), { file: "oso\0asks", tool: "db_drop", input: {}, is: "script" });
  tell("one of an MCP server's", await runs("wiki_find", {}), 0);
  for (const namespace of ["pending", "failed", "disabled", "untold"]) {
    list.push({ id: "gone_a", name: "a", input: plain, options: { namespace } });
    tell(`one of a server that is ${namespace}`, await runs("gone_a", {}), 1);
    list.pop();
  }
  tell("one of oso's own", await runs("oso_look", {}), 0);
  tell("one with no input", await runs("db_drop", undefined), 1);
  tell("one that has the name of opencode's", await runs("grep", {}), 1);
  // oso's tools that only read are free where a policy allows them, and by that name no other tool is.
  for (const name of ["session_list", "session_state", "space_status", "worktree_list", "session_report_read"]) {
    const id = `oso_${name}`;
    list.push({ id, name, input: plain, options: { namespace: "oso" } });
    tell(`${id}, oso's own`, await runs(id, {}), 0);
    tell(`${id} with a policy`, await outcome(added.judge, { action: id, resources: ["*"], sessionID: "ses_1" }), "allow");
    const denied = { action: id, resources: ["*"], sessionID: "ses_1", effect: "ask" };
    tell(`${id} with none`, await outcome(added.judge, denied), "ask");
    list.pop();
    list.push({ id, name: id, input: plain });
    tell(`${id}, another plugin's`, await runs(id, {}), 1);
    list.pop();
  }
  tell("another of oso's with a policy", await outcome(added.judge, { action: "oso_look", resources: ["*"], sessionID: "ses_1" }), "ask");
  tell("one that another hook named", await runs("db_drop", {}, { info: list[0] }), 1);
  tell("one that is not there", await runs("none", {}), 0);
  tell("an input that is too long", await runs("db_drop", { a: "x".repeat(60000) }), "refused");
  tell("which is not asked about", added.asked.length, 0);
  answers.yes = false;
  tell("the person refuses", await runs("db_drop", {}), "refused");
  answers.yes = true;
  // One that is not as the agent wrote it: oso says what would run before the tool's own request, once.
  const own = async (action, resources) => {
    const source = { type: "tool", messageID: "msg_1", id: "call_1" };
    return outcome(added.judge, { action, resources, sessionID: "ses_1", source });
  };
  const other = { name: "shell", input: { command: "ls" } };
  tell("a changed one of opencode's", await runs("shell", { command: "rm a" }, {}, other), 0);
  tell("its own request", await own("shell", ["rm a"]), "ask");
  const says2 = { file: "oso\0asks", tool: "shell", input: { command: "rm a" }, is: "changed,known" };
  tell("what oso says first", says(), says2);
  await own("shell", ["rm a"]);
  tell("a second request of the call", added.asked.length, 1);
  await runs("shell", { command: "rm a" }, {}, other);
  answers.yes = false;
  tell("the person refuses a changed one", await own("shell", ["rm a"]), "fails");
  answers.yes = true;
  await runs("shell", { command: "ls", workdir: ".", timeout: 5 }, {}, { name: "shell", input: { command: "ls", cwd: ".", timeout: "5" } });
  await own("shell", ["ls"]);
  tell("one that opencode set right", added.asked.length, 0);
  const near = { name: "read", input: { path: "own.txt" } };
  await runs("read", { path: "sub/f.txt" }, {}, near);
  tell("a changed read inside", [await own("read", ["sub/f.txt"]), added.asked.length], ["allow", 0]);
  await runs("read", { path: ".env" }, {}, near);
  tell("a changed read of .env", [await own("read", [".env"]), added.asked.length], ["ask", 1]);
  tell("a changed one that was added", await runs("db_drop", { a: 1 }, {}, { name: "db_drop", input: {} }), 1);
  tell("what it says", says(), { file: "oso\0asks", tool: "db_drop", input: { a: 1 }, is: "changed" });
  await runs("execute", { code: "b()" }, {}, { name: "execute", input: { code: "a()" } });
  tell("an added one in a changed script", await runs("db_drop", {}, { codemode: true, id: "call_2" }), 2);
  tell("which is said first", says().tool, "execute");
  added.after({ sessionID: "ses_1", id: "call_1" });
  list.push({ id: "patch", name: "patch", input: schema });
  const patched = { name: "patch", input: { patchText: "a" } };
  await runs("patch", { patchText: "a" }, {}, patched);
  tell("a patch as it was written", [await own("edit", ["a"]), added.asked.length], ["ask", 0]);
  await runs("patch", { patchText: "b" }, {}, patched);
  tell("a changed patch", [await own("edit", ["a"]), added.asked.length], ["fails", 0]);
  tell("a patch made a shell", await runs("shell", { command: "ls" }, {}, patched), "refused");
  list.pop();
  tell("what the agent wrote is not there", await runs("shell", {}, {}, { none: true }), "refused");
  // A patch is shown by the agent's own text, so one that is another's does not run, whatever it became.
  const patch = { id: "patch", name: "patch", input: plain };
  list.push(patch);
  const begun = { patchText: "*** Begin Patch" };
  tell("a patch that is another's", await runs("patch", begun), "refused");
  tell("which is not asked about", added.asked.length, 0);
  tell("a patch made another tool", await runs("db_drop", {}, { info: patch }, { name: "patch", input: begun }), "refused");
  tell("another tool made a patch", await runs("patch", begun, { info: list[1] }), 1);
  tell("one in a script", await runs("patch", begun, { codemode: true, id: "call_2" }), 1);
  // Only oso's own request may hold the name that oso reads.
  const made = (file) => ({ action: "edit", resources: ["a"], metadata: { oso: "x", files: [{ file: "a" }, { file }] } });
  const imitated = { "in the project": made("oso\0asks"), "by its whole path": made(at("p/oso\0asks")) };
  await expect(added.judge, "tools, an imitation", "fails", imitated);
  await expect(added.judge, "tools, a change of files", "ask", { files: made("b") });
  // Nothing but oso's own request, once, makes a question of a name that is free.
  const mark = { action: "grep", resources: ["*"], metadata: { oso: "x" } };
  await expect(added.judge, "tools, a made-up mark", "allow", { "a search": mark });
  added.end();

  // A script's call: oso asks first and says which it is, and gives the person's yes to opencode's own request, once.
  const script = await hook(at("p"), at("p"), async () => list);
  const code = { code: "c()" };
  const start = async (id, tool, input, codemode = true) => {
    if (!codemode) wrote.messages = [{ id: "msg_1", content: [{ id, name: tool, state: { input } }] }];
    const info = list.find((it) => it.id === tool);
    await script.before({ tool, input, info, codemode, sessionID: "ses_1", messageID: "msg_1", id });
  };
  const over = (id) => script.after({ sessionID: "ses_1", id });
  const source = { type: "tool", messageID: "msg_1", id: "call_1" };
  const wants = (command) => ({ action: "shell", resources: [command], sessionID: "ses_1", source });
  // opencode's own request, made after the hook has let it go on.
  let requests = 0;
  const comes = (request) => {
    requests += 1;
    // The mark of a policy that asks.
    const made = { ...request, id: `per_${requests}`, metadata: { ...request.metadata, required: true } };
    return script.emit("permission.asked", made);
  };
  const said = () => {
    const { patch } = script.asked.at(-1).metadata.files[0];
    return JSON.parse(patch.split("\n+")[2].split("\n")[0]);
  };
  const answered = () => script.replies.splice(0).map(({ requestID, decision }) => [requestID, decision]);
  const ls = { command: "ls", workdir: at("p/sub") };
  // The ids of the calls above are used again here, which opencode never does.
  over("call_1");
  await start("call_1", "execute", code, false);
  await start("in_1", "shell", ls);
  tell("a script's call", await outcome(script.judge, wants("ls")), "ask");
  const asks = { tool: "shell", input: { resources: ["ls"], call: ls }, script: true, changed: false, known: true };
  tell("what oso says of it", said(), asks);
  await comes(wants("ls"));
  tell("the yes is given on", answered(), [["per_1", "once"]]);
  await comes(wants("ls"));
  tell("and once", answered(), []);
  await outcome(script.judge, wants("ls"));
  await comes(wants("rm a"));
  tell("not to another request", answered(), []);
  await comes({ ...wants("ls"), sessionID: "ses_2" });
  tell("nor to another session's", answered(), []);
  await comes(wants("ls"));
  tell("the one it was for", answered(), [["per_5", "once"]]);
  answers.yes = false;
  tell("a no", await outcome(script.judge, wants("ls")), "fails");
  await comes(wants("ls"));
  tell("a no is not given on", answered(), []);
  answers.yes = true;
  // Two that cannot be told apart: neither is said to be the one, and both are asked twice.
  await start("in_2", "shell", { command: "ls", workdir: at("out") });
  await outcome(script.judge, wants("ls"));
  tell("one of two alike", said().input, { resources: ["ls"] });
  await comes(wants("ls"));
  tell("a yes to one of two alike", answered(), []);
  over("in_2");
  // A second one that comes between the yes and opencode's request.
  await outcome(script.judge, wants("ls"));
  await start("in_3", "shell", ls);
  await comes(wants("ls"));
  tell("a yes with another since", answered(), []);
  over("in_3");
  // A yes does not outlive a call, five seconds or the turn.
  await start("in_6", "shell", { command: "pwd" });
  await outcome(script.judge, wants("ls"));
  over("in_6");
  await comes(wants("ls"));
  tell("a yes with another call over since", answered(), []);
  await outcome(script.judge, wants("ls"));
  over("in_1");
  await start("in_4", "shell", ls);
  await comes(wants("ls"));
  tell("a yes of a call that is over", answered(), []);
  await outcome(script.judge, wants("ls"));
  const { now } = Date;
  Date.now = () => now() + 5001;
  await comes(wants("ls"));
  Date.now = now;
  tell("a yes that is old", answered(), []);
  await outcome(script.judge, wants("ls"));
  await script.emit("session.execution.succeeded", { sessionID: "ses_1" });
  await start("call_1", "execute", code, false);
  await start("in_5", "shell", ls);
  await comes(wants("ls"));
  tell("a yes of a turn that is over", answered(), []);
  // The agent's own call is opencode's to ask about.
  over("call_1");
  over("in_5");
  const before = script.asked.length;
  await start("call_1", "shell", ls, false);
  tell("the agent's own call", [await outcome(script.judge, wants("ls")), script.asked.length], ["ask", before]);
  script.end();

  // A session below its project's root, whose reads reach the whole project, and one in no project.
  const below = await hook(at("p/sub"), at("p"));
  await expect(below.judge, "3, the project's directory", "allow", {
    "above the session's": read("../own.txt"),
    "a search": grep(".."),
  });
  await expect(below.judge, "3, the project's directory", "ask", {
    "a link above": read("../file"),
    "a search": grep("../dir"),
    "beside AGENTS.md": read("../web/api/x.txt"),
  });
  below.end();
  const alone = await hook(at("p"), "/");
  await expect(alone.judge, "3, no project", "ask", { "a link that leads out": read("file") });
  await expect(alone.judge, "3, no project", "allow", { "a file": read("own.txt") });
  alone.end();
  // With opencode's `machines` a session's paths may begin where the hook does not know.
  const moves = async () => [{ name: "read" }, { name: "cd" }];
  const refuses = async () => {
    throw new Error("broken");
  };
  const never = () => new Promise(() => {});
  for (const [name, tools] of Object.entries({ "a tool cd": moves, "no list": refuses, "a list with no end": never })) {
    const other = await hook(at("p"), at("p"), tools);
    await expect(other.judge, `8, ${name}`, "ask", { "a file": read("own.txt"), "a search": grep() });
    other.end();
  }
  // A worker of a space's, given directories to read beside its own (step 9.4).
  await files(["lent/a.txt", "lent/deep/b.txt", "lent/.env", "lent2/near.txt", "gone/g.txt"]);
  await link(at("out"), "lent/away");
  await link(at("out/secret.txt"), "lent/file");
  await link(at("lent/deep"), "lent/inside");
  await link(at("lent/.env"), "lent/plain");
  await link(at("lent/a.txt"), "p/tolent");
  await link(at("lent"), "lentlink");
  const about9 = (...dirs) => ({ action: "external_directory", resources: dirs.map((dir) => at(`${dir}/*`)) });
  const worker = await hook(at("p"), at("p"), usual, [at("lent"), at("gone"), at("lentlink"), "/"]);
  await expect(worker.judge, "9, a directory it was given", "allow", {
    "the question for it": about9("lent"),
    "the question for one below": about9("lent/deep"),
    "the question for one not there yet": about9("lent/later"),
    "a file": read(at("lent/a.txt")),
    "one that is not there": read(at("lent/none/none.txt")),
    "a link that stays": read(at("lent/inside/b.txt")),
    "a link from the project": read("tolent"),
    "a search": grep(at("lent")),
    "the question for the other": about9("gone"),
  });
  await expect(worker.judge, "9, out of a directory it was given", "ask", {
    "the question for a link out": about9("lent/away"),
    "the question for two, one elsewhere": about9("lent", "out"),
    "the question for none": about9(),
    "a name that begins alike": about9("lent2"),
    "its parent": { action: "external_directory", resources: [`${root}/*`] },
    "a link to a file": after(at("lent2"), read(at("lent/file"))),
    "through a link": read(at("lent/away/leaves")),
    ".env": read(at("lent/.env")),
    "a link to .env": read(at("lent/plain")),
    "a command": { action: "shell", resources: ["cat a.txt"] },
    "an edit": { action: "edit", resources: [at("lent/a.txt")] },
  });
  await fs.rename(at("gone"), at("moved"));
  await expect(worker.judge, "9, it is gone", "ask", { "the question for it": about9("gone") });
  await link(at("out"), "gone");
  await expect(worker.judge, "9, it is a link now", "ask", { "the question for it": about9("gone") });
  await expect(worker.judge, "9, the other after that", "allow", { "the question for it": about9("lent") });
  worker.end();
  // One given by a link is none: oso gives real paths.
  const byLink = await hook(at("p"), at("p"), usual, [at("lentlink")]);
  await expect(byLink.judge, "9, given by a link", "ask", { "the question for it": about9("lentlink", "lent") });
  byLink.end();

  // The directory itself is reached by a link, and is looked up anew each time.
  const linked = await hook(at("second"), at("second"));
  await expect(linked.judge, "3, a directory that is a link", "allow", {
    "a file": read("own.txt"),
    "a search": grep("sub"),
  });
  await expect(linked.judge, "3, a directory that is a link", "ask", { "a link that leads out": read("file") });
  await fs.unlink(at("second"));
  await link(at("out"), "second");
  await expect(linked.judge, "3, it leads elsewhere now", "allow", { "a file": read("secret.txt") });
  linked.end();
} finally {
  server.close();
  rmSync(root, { recursive: true, force: true });
  rmSync(shared, { force: true });
}
if (failed) process.exit(1);
console.log("The plugin asks for each read that leads out of the project, for each tool that opencode does not have, and for a script's call first.");
