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
// It never sends text of a conversation or what a request is for, and it reads and writes no file.
import net from "node:net"

const VERSION = 1
// How long it waits before it connects again: at first, and at most. In milliseconds.
const FIRST = 250
const MOST = 5000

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

function judge(request) {
  if (request.effect !== "allow") return
  if (secret(request) || !FREE.has(request.action)) request.effect = "ask"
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
    if (hook) await ctx.permission.hook("evaluate", judge)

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
