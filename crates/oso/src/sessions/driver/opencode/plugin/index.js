// oso's plugin for opencode (ADR 0341, section 10). It runs inside the server that `opencode acp`
// starts, and talks to oso over the Unix socket named in its options, one JSON value a line:
//   to oso:   {"oso":1,"hook":true,"directory":"/…","running":["ses_…"]}
//                                                 first, each time, once the hook stands
//             {"type":"session.execution.started","session":"ses_…"}      a turn began, or ended
//             {"type":"idle","session":"ses_…"}   a turn named in "running" is over
//             {"type":"moved","session":"ses_…","directory":"/…"}   it works in another directory
//             {"type":"asked","session":"ses_…"}  a request of its waits for an answer
//   from oso: {"interrupt":"ses_…"}               stop that session's turn
// opencode loads it once for each directory it works in, and each one hears of every session.
// It never sends text of a conversation or what a request is for, and it reads and writes no file.
import net from "node:net"

const VERSION = 1

// What may run unasked: reading, searching, the agent's questions, and starting a subagent, whose
// own requests are judged in turn. Every other request that opencode would allow is asked.
const FREE = new Set(["read", "glob", "grep", "question", "subagent"])
// A file whose reading asks; and a search's path or file filter, which may be a pattern: ".env*".
const SECRET = /(^|\/)[^/]*\.env(\.[^/]*)?$/i
const NAMED = /\.env(?![a-z])/i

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

// The sessions whose turn began and has not ended, each with a mark of that turn. It outlives a
// reload of this file, which opencode does when its configuration changes: a turn may end while no
// plugin listens.
const running = (globalThis[Symbol.for("oso.running")] ??= new Map())

export default {
  id: "oso",
  async setup(ctx) {
    const { socket, hook } = ctx.options
    if (hook) await ctx.permission.hook("evaluate", judge)

    const oso = net.connect(socket)
    oso.on("error", () => {}) // oso sees the socket close, and ends this process
    const say = (line) => oso.write(JSON.stringify(line) + "\n")

    // Listening starts before the first line is made, so that no turn falls between the two.
    const stop = new AbortController()
    void (async () => {
      for await (const event of ctx.event.subscribe({ signal: stop.signal })) {
        const session = event.data?.sessionID
        if (event.type === "session.moved") say({ type: "moved", session, directory: event.data?.location?.directory })
        if (event.type === "permission.asked") say({ type: "asked", session })
        if (!event.type.startsWith("session.execution.")) continue
        if (event.type === "session.execution.started") running.set(session, {})
        else running.delete(session)
        say({ type: event.type, session })
      }
    })()
      .catch(() => {})
      .finally(() => oso.end()) // with no events oso must not take it for a plugin that stands

    say({ oso: VERSION, hook: !!hook, directory: ctx.location.directory, running: [...running.keys()] })
    for (const [session, turn] of running) {
      const over = () => {
        if (stop.signal.aborted || running.get(session) !== turn) return
        running.delete(session)
        say({ type: "idle", session })
      }
      // It answers once the session has no turn, at once if it has none; and fails if it is gone.
      ctx.session.wait({ sessionID: session }, { signal: stop.signal }).then(over, over)
    }

    let rest = ""
    oso.setEncoding("utf8")
    oso.on("data", (text) => {
      const lines = (rest + text).split("\n")
      rest = lines.pop()
      for (const line of lines) {
        try {
          const { interrupt } = JSON.parse(line)
          if (interrupt) ctx.session.interrupt({ sessionID: interrupt }).catch(() => {})
        } catch {} // not a line of oso's
      }
    })

    return () => stop.abort()
  },
}
