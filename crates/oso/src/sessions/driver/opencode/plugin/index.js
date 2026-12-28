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
// It never sends text of a conversation or what a request is for. It opens no file: it only asks the system
// where a path leads (realpath).
import fs from "node:fs/promises"
import net from "node:net"
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from "node:path"

const VERSION = 1
// How long it waits before it connects again: at first, and at most. In milliseconds.
const FIRST = 250
const MOST = 5000
// How long it may look where a request's paths lead. In milliseconds.
const LOOK = 2000

// What may run unasked: reading, searching, the agent's questions, and starting a subagent, whose
// own requests are judged in turn. Every other request that opencode would allow is asked.
const FREE = new Set(["read", "glob", "grep", "question", "subagent"])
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

// Whether every path of `request` leads into the session's `directory`, its `project` or, for a path that is
// written as outside, one of the directories in `given`.
async function stays({ action, resources, metadata }, directory, project, given) {
  // opencode names the whole disk as the project where there is none.
  const roots = [directory, project].filter((root) => root && dirname(root) !== root)
  const real = await Promise.all(roots.map((root) => fs.realpath(root)))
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

async function judge(request, { directory, project }, tools) {
  if (request.action === OUTSIDE) remember(request)
  if (request.effect !== "allow") return
  // It stands at "ask" while it looks.
  request.effect = "ask"
  if (secret(request) || !FREE.has(request.action)) return
  if (PATHS.has(request.action)) {
    const given = outside.get(call(request))
    outside.delete(call(request))
    const look = async () => {
      if ((await tools()).some(({ name }) => name === MOVES)) return false
      return stays(request, directory, project?.directory, given)
    }
    if (!(await yes(look()))) return
  }
  request.effect = "allow"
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
  for (const [request, its] of asked) if (its === session) asked.delete(request)
}

export default {
  id: "oso",
  async setup(ctx) {
    const { socket: path, hook } = ctx.options
    // Before the first word to oso, and so before any turn; opencode asks again when a server is added.
    await ctx.mcp.transform((servers) => {
      for (const [name] of servers.list()) if (KEPT.test(name)) servers.remove(name)
    })
    if (hook) await ctx.permission.hook("evaluate", (request) => judge(request, ctx.location, ctx.tool.list))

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
