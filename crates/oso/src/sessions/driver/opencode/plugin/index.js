// oso's plugin for opencode (ADR 0341, section 10). It runs inside the server that `opencode acp`
// starts, and talks to oso over the Unix socket named in its options, one JSON value a line:
//   to oso:   {"oso":1,"hook":true,"directory":"/…","running":["ses_…"]}
//                                                 first on each connection, once the hook stands;
//                                                 then what is so now of "moved" and "asked"
//             {"type":"session.execution.started","session":"ses_…"}      a turn began, or ended
//             {"type":"idle","session":"ses_…"}   a turn named in "running" is over
//             {"type":"moved","session":"ses_…","directory":"/…"}   it works in another directory
//             {"type":"asked","session":"ses_…"}  a request of its waits for an answer
//   from oso: {"interrupt":"ses_…"}               stop that session's turn
// opencode loads it once for each directory it works in, and each one hears of every session.
// opencode may outlive the oso that started it. When the socket closes, each one connects to the same
// path again until opencode ends or unloads it; the hook asks on meanwhile, with nobody to answer.
// It asks the person about each tool that is not known as opencode's, and about a call that is not as the agent
// wrote it, through opencode's own requests.
// To oso it never sends text of a conversation or what a request is for. It opens no file: it only asks the system
// where a path leads (realpath).
import { randomUUID } from "node:crypto"
import fs from "node:fs/promises"
import net from "node:net"
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from "node:path"
import { isDeepStrictEqual } from "node:util"

const VERSION = 1
// How long it waits before it connects again: at first, and at most. In milliseconds.
const FIRST = 250
const MOST = 5000
// How long it may look where a request's paths lead. In milliseconds.
const LOOK = 2000

// What may run unasked: reading, searching, the agent's questions, and starting a subagent, whose
// own requests are judged in turn; and those of oso's tools that only read, which the policies allow a space's
// orchestrator alone. Every other request that opencode would allow is asked.
const FREE = new Set(["read", "glob", "grep", "question", "subagent", "oso_session_list", "oso_session_state", "oso_space_status", "oso_worktree_list", "oso_session_report_read", "oso_session_report"])
// A file whose reading asks; and a search's path or file filter, which may be a pattern: ".env*".
const SECRET = /(^|\/)[^/]*\.env(\.[^/]*)?$/i
const NAMED = /\.env(?![a-z])/i
// opencode makes a tool's name of its server's and its own, with "_" between, and for each character of the
// server's that is no ASCII letter, digit, "_" or "-". The names that begin with "oso_" are for oso's server
// alone, which is called "oso".
const KEPT = /^oso[^A-Za-z0-9-]/

function secret({ action, resources, metadata }) {
  if (action === "read") return resources.some((path) => SECRET.test(path))
  if (action !== "grep") return false
  // A search's resource is only the words it looks for.
  return [metadata?.path, metadata?.include].some((name) => NAMED.test(name ?? ""))
}

// opencode judges a path by how it is written. Here a read is judged by where its path leads: out of the
// session's directory, its project and what the person was asked about for this call, it asks.
const PATHS = new Set(["read", "glob", "grep"])
// A search's path comes as the agent wrote it, and opencode takes these for the home directory and for another
// machine, whatever is there by that name.
const ELSEWHERE = /^~|^[^/]*:/
// The tool that opencode gives with its experimental `machines`, which oso turns off (OPENCODE_FLAGS). While there is
// one all the same, a session may work in a directory that nothing here is told, so no path can be judged.
const MOVES = "cd"
// What opencode gives the agent, unasked, from the directories above a file that it reads.
const BESIDE = ["AGENTS.md", "CLAUDE.md"]

const within = (path, root) => {
  const rest = relative(root, path)
  return rest !== ".." && !rest.startsWith(".." + sep) && !isAbsolute(rest)
}
const none = (error) => error.code === "ENOENT" || error.code === "ENOTDIR"

// Where `path` leads, each link followed. For one that is not there: where the nearest directory above it leads.
async function leads(path) {
  try {
    return await fs.realpath(path)
  } catch (error) {
    if (!none(error) || dirname(path) === path) throw error
    return join(await leads(dirname(path)), basename(path))
  }
}

// The directories outside that opencode asked about for a call, just before the call's own request.
const OUTSIDE = "external_directory"
const outside = new Map()
const call = ({ sessionID, source }) => JSON.stringify([sessionID, source?.messageID, source?.id])
function remember(request) {
  // A call that ended at that question leaves its entry, so the oldest go.
  if (outside.size >= MOST) outside.delete(outside.keys().next().value)
  outside.set(call(request), request.resources.map((resource) => resource.replace(/\/\*$/, "") || "/"))
}

// Those of `reads`, the directories that oso lets the session read beside its own, that are still where oso found
// them: one that became a link since, or lies under one, is none of them.
async function there(reads) {
  const real = await Promise.all(reads.map((root) => fs.realpath(root).catch(() => undefined)))
  return reads.filter((root, i) => real[i] === root && dirname(root) !== root)
}

// Whether every one of `resources`, the directories outside that a call would reach, leads into one of `reads`.
async function lent(resources, reads) {
  const roots = await there(reads)
  const real = await Promise.all(resources.map((resource) => leads(resource.replace(/\/\*$/, "") || "/")))
  return real.length > 0 && real.every((path) => roots.some((root) => within(path, root)))
}

// Whether every path of `request` leads into the session's `directory`, its `project`, one of `reads` or, for a path
// that is written as outside, one of the directories in `given`.
async function stays({ action, resources, metadata }, directory, project, reads, given) {
  // opencode names the whole disk as the project where there is none.
  const own = [directory, project].filter((root) => root && dirname(root) !== root)
  const real = (await Promise.all(own.map((root) => fs.realpath(root)))).concat(await there(reads))
  const roots = own.concat(reads)
  // Whether `path`, where one written as `written` leads, may be read.
  const fine = async (path, written) => {
    const root = real.find((root) => within(path, root))
    if (root === undefined) {
      if (roots.some((root) => within(written, root))) return false
      const asked = await Promise.all((given ?? [dirname(written)]).map(leads))
      if (!asked.some((root) => within(path, root))) return false
    }
    if (action === "read") return !SECRET.test(path)
    return action !== "grep" || !NAMED.test(root === undefined ? path : relative(root, path))
  }
  if (action !== "read") {
    const path = metadata?.path ?? "."
    // One that is not there asks: opencode may know it by another name.
    const written = resolve(directory, path)
    return !ELSEWHERE.test(path) && fine(await fs.realpath(written), written)
  }
  for (const resource of resources) {
    if (ELSEWHERE.test(resource)) return false
    const written = resolve(directory, resource)
    const path = await leads(written)
    if (!(await fine(path, written))) return false
    for (let at = path; real.some((root) => within(at, root)) && !within(real[0], at); at = dirname(at)) {
      for (const name of BESIDE) {
        const beside = join(at, name)
        const its = await fs.realpath(beside).catch((error) => {
          if (!none(error)) throw error
        })
        if (its !== undefined && !(await fine(its, beside))) return false
      }
    }
  }
  return true
}

// Whether `look` says yes. If it fails or takes too long: no.
async function yes(look) {
  let timer
  const late = new Promise((done) => (timer = setTimeout(done, LOOK, false)))
  try {
    return (await Promise.race([look, late])) === true
  } catch {
    return false
  } finally {
    clearTimeout(timer)
  }
}

async function judge(request, { directory, project }, reads, tools) {
  if (request.action === OUTSIDE) remember(request)
  if (request.effect !== "allow") return
  // It stands at "ask" while it looks.
  request.effect = "ask"
  if (request.action === OUTSIDE) {
    // What the call then does is judged by its own request.
    if (await yes(lent(request.resources, reads))) request.effect = "allow"
    return
  }
  if (secret(request) || !FREE.has(request.action)) return
  if (PATHS.has(request.action)) {
    const given = outside.get(call(request))
    outside.delete(call(request))
    const look = async () => {
      if ((await tools()).some(({ name }) => name === MOVES)) return false
      return stays(request, directory, project?.directory, reads, given)
    }
    if (!(await yes(look()))) return
  }
  request.effect = "allow"
}

// In opencode each tool asks by itself. oso's plugin asks beside it about each tool that is not known as opencode's, before
// it runs, whoever calls it: the agent, a script of its or a subagent. opencode does not say who added a tool, and the
// policies let no answer stand for another, so a plugin's tool that asks as well asks a second time. These are opencode's by name; one
// that it adds later is asked about.
const OWN = new Set([
  ...["edit", "execute", "glob", "grep", "patch", "question", "read", "shell", "skill", "subagent"],
  ...["webfetch", "websearch", "write"],
  ...["events", "resources"].map((what) => `opencode_list_mcp_${what}`),
  ...["opencode_read_mcp_resource", "opencode_models"],
  // Those for sessions, worktrees and automations, which are on only where the person started the session.
  ...["create", "interrupt", "move", "prompt", "rename"].map((what) => `opencode_session_${what}`),
  ...["create", "list", "remove"].map((what) => `opencode_worktree_${what}`),
  ...["create", "delete", "list", "pause", "resume", "update"].map((what) => `automation_${what}`),
])
// Its own have a schema of its library for their input, which is a function; one in plain JSON is another's under the
// name of an own one.
const own = ({ id, name, input }) => OWN.has(id ?? name) && typeof input === "function"
// Those and an MCP server's ask by themselves where they are to ask. A server's go by its name, while it is connected.
const asks = async (ctx, tool) =>
  own(tool) || (await ctx.mcp.list()).data.some(({ name, status }) => status?.status === "connected" && name === tool.options?.namespace)

// The name under which a request says what would run. No file can have it. Only a request with a mark of oso's may hold it:
// any other fails, as a call may name what it likes.
const NOTE = "oso\0asks"
// opencode shows the files of a call that the agent wrote by one of these names by the agent's own text, and not by what a
// request says. So no question of oso's could show what would run: where oso is to ask about one, it does not run.
const UNSHOWN = /^(apply_)?patch$/i
function shown(name) {
  if (UNSHOWN.test(name))
    throw new Error(`${name} did not run: another plugin replaced this tool or changed this call, and oso cannot show what would run`)
}
// The longest such text, in bytes: within what oso reads of an input.
const LONGEST = 60000
// The marks of oso's own requests that opencode has not judged yet.
const marks = new Set()

// Asks the person whether `call` may run: `changed` is that it is not as the agent wrote it, and `known` that the tool is
// opencode's. It fails if they refuse, or if it cannot ask.
async function ask(ctx, call, changed, known) {
  const { tool, info, input, codemode, sessionID, agent, messageID, id } = call
  if (!codemode) shown(info?.id ?? info?.name ?? tool)
  const said = JSON.stringify({ tool, input: input ?? {}, script: codemode === true, changed, known })
  if (Buffer.byteLength(said) > LONGEST) throw new Error(`oso does not ask about a call with so long an input: ${tool}`)
  const mark = randomUUID()
  const patch = `--- /dev/null\n+++ b/oso\n@@ -0,0 +1 @@\n+${said}\n\\ No newline at end of file\n`
  marks.add(mark)
  try {
    await ctx.permission.assert({
      sessionID,
      agent,
      action: tool,
      resources: ["*"],
      source: { type: "tool", messageID, id },
      metadata: { oso: mark, files: [{ file: NOTE, patch, status: "added", additions: 1, deletions: 0 }] },
    })
  } finally {
    marks.delete(mark)
  }
}

// The calls that run with another input than the agent wrote, or by another tool: opencode sets some right, and a plugin
// may change each. opencode shows the person what the agent wrote, so oso says first what would run.
const rewritten = new Map()
const at = (session, call) => JSON.stringify([session, call])

// Asks about `it`, once, for all that ask of its call.
const tell = (ctx, it) => (it.told ??= ask(ctx, it.call, true, true))

// Whether two inputs are the same. A number or a truth value may be written as text, which opencode sets right.
function same(one, other) {
  if (Array.isArray(one) && Array.isArray(other))
    return one.length === other.length && one.every((value, index) => same(value, other[index]))
  const simple = (value) => ["string", "number", "boolean"].includes(typeof value)
  if (simple(one) && simple(other)) return String(one) === String(other)
  const fields = (value) => value !== null && typeof value === "object" && !Array.isArray(value)
  if (!fields(one) || !fields(other)) return isDeepStrictEqual(one, other)
  const names = new Set([...Object.keys(one), ...Object.keys(other)])
  return [...names].every((name) => Object.hasOwn(one, name) === Object.hasOwn(other, name) && same(one[name], other[name]))
}

// Whether `call`, one of the agent's own, is another than it wrote. It fails if that cannot be told.
async function changed(ctx, { sessionID, messageID, id, tool, input }) {
  const messages = await ctx.session.context({ sessionID })
  const wrote = messages.find((message) => message.id === messageID)?.content?.find((part) => part.id === id)
  if (!wrote?.state) throw new Error("oso cannot tell what the agent asked for")
  const plain = (value) => JSON.parse(JSON.stringify(value ?? {}))
  const its = plain(wrote.state.input)
  // The one other name that opencode takes for a field of its shell.
  if (tool === "shell" && Object.hasOwn(its, "cwd") && !Object.hasOwn(its, "workdir")) {
    its.workdir = its.cwd
    delete its.cwd
  }
  if (wrote.name !== tool) shown(wrote.name)
  return wrote.name !== tool || !same(its, plain(input))
}

// A call about to run: asks about it where that is oso's to do.
async function before(ctx, call) {
  const its = ({ id, name }) => (id ?? name) === call.tool
  // Another plugin's hook may have named another tool.
  const tool = call.info && its(call.info) ? call.info : (await ctx.tool.list()).find(its)
  // One that is not there does not run.
  if (tool === undefined) return
  const { sessionID, messageID, id, codemode } = call
  // What a script gives a tool is the script's to say, and that a plugin changed it cannot be told.
  const other = !codemode && (await changed(ctx, call))
  if (await asks(ctx, tool)) {
    // It asks by itself, if it asks at all.
    if (other) rewritten.set(at(sessionID, id), { sessionID, messageID, call: { ...call } })
    return
  }
  // The script that makes the call may be one of those.
  const makes = (it) => it.call.tool === "execute" && it.sessionID === sessionID && it.messageID === messageID
  if (codemode) for (const it of [...rewritten.values()].filter(makes)) await tell(ctx, it)
  await ask(ctx, call, other, false)
}

// Whether `request` holds the name that only oso's own do.
const imitates = ({ metadata }) =>
  Array.isArray(metadata?.files) && metadata.files.some((its) => String(its?.file).includes(NOTE))

async function decide(ctx, reads, request) {
  const ours = marks.delete(request.metadata?.oso)
  if (!ours && imitates(request)) throw new Error("oso did not make this request")
  // A tool that has the name of a free one, of opencode's or of oso's, is not free by it.
  if (ours && request.effect === "allow") request.effect = "ask"
  await judge(request, ctx.location, reads, ctx.tool.list)
  const it = rewritten.get(at(request.sessionID, request.source?.id))
  if (!ours && it && request.effect === "ask") await tell(ctx, it)
}

// What oso is told again on each connection. It outlives a reload of this file, which opencode does
// when its configuration changes: a turn may end while no plugin listens.
const known = (name) => (globalThis[Symbol.for(name)] ??= new Map())
// The sessions whose turn began and has not ended, each with a mark of that turn.
const running = known("oso.running")
// The directory of each session that moved, and the session of each request that waits.
const moved = known("oso.moved")
const asked = known("oso.asked")

function ended(session) {
  running.delete(session)
  for (const [call, { sessionID }] of rewritten) if (sessionID === session) rewritten.delete(call)
  for (const [request, its] of asked) if (its === session) asked.delete(request)
}

export default {
  id: "oso",
  async setup(ctx) {
    const { socket: path, hook, reads = [] } = ctx.options
    // Before the first word to oso, and so before any turn; opencode asks again when a server is added.
    await ctx.mcp.transform((servers) => {
      for (const [name] of servers.list()) if (KEPT.test(name)) servers.remove(name)
    })
    if (hook) {
      await ctx.permission.hook("evaluate", (request) => decide(ctx, reads, request))
      await ctx.tool.hook("execute.before", (call) => before(ctx, call))
      await ctx.tool.hook("execute.after", ({ sessionID, id }) => void rewritten.delete(at(sessionID, id)))
    }

    const stop = new AbortController()
    let oso // the socket, while there is one: what is said without it is said again by its first lines
    let again
    let wait = FIRST
    const say = (line) => oso?.write(JSON.stringify(line) + "\n")

    function connect() {
      const socket = net.connect(path)
      const since = Date.now()
      let rest = ""
      oso = socket
      socket.setEncoding("utf8")
      socket.on("error", () => {}) // "close" follows
      socket.on("close", () => {
        oso = undefined
        if (stop.signal.aborted) return
        // One that stood for a while was oso's; one that did not is tried ever more seldom.
        if (Date.now() - since > MOST) wait = FIRST
        again = setTimeout(connect, wait)
        wait = Math.min(wait * 2, MOST)
        again.unref?.()
      })
      socket.on("data", (text) => {
        const lines = (rest + text).split("\n")
        rest = lines.pop()
        for (const line of lines) {
          try {
            const { interrupt } = JSON.parse(line)
            if (interrupt) ctx.session.interrupt({ sessionID: interrupt }).catch(() => {})
          } catch {} // not a line of oso's
        }
      })
      say({ oso: VERSION, hook: !!hook, directory: ctx.location.directory, running: [...running.keys()] })
      for (const [session, directory] of moved) say({ type: "moved", session, directory })
      for (const session of new Set(asked.values())) say({ type: "asked", session })
    }

    // Listening starts before the first line is made, so that no turn falls between the two.
    void (async () => {
      for await (const { type, data } of ctx.event.subscribe({ signal: stop.signal })) {
        const session = data?.sessionID
        if (type === "session.moved") {
          const directory = data.location?.directory
          moved.set(session, directory)
          say({ type: "moved", session, directory })
        }
        if (type === "permission.asked") {
          asked.set(data.id, session)
          say({ type: "asked", session })
        }
        if (type === "permission.replied") asked.delete(data.requestID)
        if (!type.startsWith("session.execution.")) continue
        if (type === "session.execution.started") running.set(session, {})
        else ended(session)
        say({ type, session })
      }
    })()
      .catch(() => {})
      .finally(() => {
        // With no events oso must not take it for a plugin that stands: it does not come back.
        stop.abort()
        clearTimeout(again)
        oso?.end()
      })

    connect()
    for (const [session, turn] of running) {
      const over = () => {
        if (stop.signal.aborted || running.get(session) !== turn) return
        ended(session)
        say({ type: "idle", session })
      }
      // It answers once the session has no turn, at once if it has none; and fails if it is gone.
      ctx.session.wait({ sessionID: session }, { signal: stop.signal }).then(over, over)
    }

    return () => stop.abort()
  },
}
