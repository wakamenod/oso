# 0293. Agents read the person's pages on listed sites

- Status: Accepted
- Date: 2026-12-13

## Context

An agent reads one of the person's own web pages only while the person lends it, with `a` on
the page and a `y` to the question that names the agent
([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), B6c). Each page is lent on its own, to
one connection, at one host and port. The author wants a setting that lists sites whose pages
any agent may read without a loan, with `*` for every site. ADR 0206's Q4 weighed this as
option (b), "also the person's pages on listed sites", and chose (a), "a person's page only
when lent".

This changes the trust model and the agent channel (REVIEW.md gates). The author approved the
plan below on 2026-12-13, through the space's orchestrator, with these answers:

- **Q1:** a listed host takes its subdomains, as `[browser] agent_sites` and `brave_sites` do.
- **Q2:** agents may take a picture of such a page, and the picture shows what the person typed
  in its fields. This ADR and the question say so.
- **Q3:** the person's `y` is kept in a file of mode `0600` under the state directory, and the
  person is asked again only when the list widens. An agent that writes files as the person
  could write that file. The author accepts this as a known limit, recorded below.
- **Q4:** every connection the person let in may read such a page, not only the sessions oso
  hosts.

## Decision

### The setting

```toml
[browser]
agent_read_sites = ["github.com", "docs.rs", "127.0.0.1:8765"]
```

- **An entry** is a host as `brave_sites` takes one (ASCII letters, digits, `-` and `.`,
  lowercased), and may have a port of 1 to 65535 after a `:`, written as an address shows it,
  with no leading zero. A host takes its subdomains (`github.com` covers `gist.github.com`), but
  an address does not (`0.0.1` does not cover `127.0.0.1`). An entry with no port takes any
  port; one with a port takes only that port.
- **Schemes:** `https:` only, except a host on the person's own machine, read as Chromium reads
  it (`localhost` and the names under it, `127.0.0.0/8`, `::1`, the unspecified addresses, and an
  IPv4 address in any other form), whose `http:` pages are read when its entry names it.
- **`"*"`** is every `https:` site except the person's own machine, whose services are named one
  by one. It must be the only entry: beside hosts it is said and skipped, so a mistake never
  widens the list. A value that is not a list is said and lists nothing.
- **At most 256 entries,** as `brave_sites`. The default is none.

### When it applies

- **Only from oso's start,** as `[sessions] agents_start_without_asking` does
  ([ADR 0135](0135-agents-start-sessions-without-asking.md)): the launch's look takes it, and
  a file that other users in a group can change applies none, which `*Messages*` says.
- **Only after the person says `y`.** The list the person last said `y` to is kept in
  `browser/read-sites` under the state directory, as `browser/agent-sites` is kept (mode `0600`,
  one entry a line, written whole through a `.part`, never replaced when it cannot be read,
  never opened, changed or saved through the agent channel, the buffer that visits it withheld
  from agents). At the start, a list that this record covers applies at once, and a narrower
  one replaces the record. A wider list asks once the person is free: once oso's window has had
  the keyboard, with no key typed there, for 3 s, as the install question waits (ADR 0206,
  B7b), and no prompt, key sequence, menu or composition is under way. At the start the new
  window takes the keyboard, and keys meant for another app would otherwise answer it. The
  question: "config.toml lets every agent read your pages on github.com, docs.rs and their
  subdomains, signed in as you, and take their pictures, which show what you type. Allow it?
  (y or n)", or for `*` "… read every page of yours on any https site, …". The whole list goes
  to `*Messages*` first. A list too long for the question counts the sites and points to
  `*Messages*`. A frame too narrow even for that does not ask, and `*Messages*` says so once.
  Keys in the question's first 500 ms are dropped too, as for the install question.
- **`y`** applies the list and replaces the record with it. **`n`**, `C-g` or a question that
  closes otherwise applies only what the record covered, and the next start asks again. Until
  the answer comes, only what the record covered applies.
- **A later look** applies at once only what narrows the list, and narrows the record too, so
  that widening it again asks at the next start. What it would widen is said: "config.toml:
  [browser] agent_read_sites X applies from the next start, once you say y to it". Readings
  under way of pages no longer readable end.
- **An agent's restart** ([ADR 0230](0230-agents-restart-oso-after-an-install.md)) names the
  setting among the launch-only settings it would apply otherwise.

### What agents may do with such a page

A page is readable when it is the person's (not an agent's own page), shows such a site, is not
lent, and is none of these: opened from text withheld from agents
([ADR 0198](0198-opening-links-and-paths-in-a-native-transcript.md)), a file page (`W`), or the
calendar ([ADR 0253](0253-a-browser-area-for-each-space.md)). The check runs again at each
read, and a page that leaves the site is no longer readable.

| Tool | A lent page (B6c) | A readable page |
|---|---|---|
| `browser_pages` | listed to that connection, `lent: true` | listed to every connection, `read_only: true` |
| `browser_read` | text and tree, no field's value | the same |
| `browser_screenshot` | yes, values show | yes, values show (Q2) |
| `browser_click`, `browser_type`, `browser_fill`, `browser_scroll` | yes, no password or card field | refused: "ask the person to lend it" |
| `browser_open` in it, `browser_close` | only its own address with another `#fragment` (ADR 0206, B6c, as amended 2026-12-23); close ends the loan | refused |

`browser_pages` also gives `read_sites`, the list that applies. A lent page stays as B6c has it:
a loan is to one connection and allows acts. Its guard is unchanged, and nothing here guards a
readable page, as no act is done on it.

### What the person sees

- **The modeline and the page list** mark such a page `read`, where a lent one is marked
  `lent` and an agent's own page `agent`.
- **`*Browser log*`** has a row for each read and picture of a page the agent does not hold, as
  "browser_read by "claude" (pid 123), unlent", naming the agent as a lending does, with the
  address without query or fragment. It also has a row each time the list that applies changes.
- **`*Messages*` and the echo area** say what applies: "Agents may read your pages on
  github.com, docs.rs and their subdomains, as config.toml says: their text and pictures,
  signed in as you (browser-lend-page lets one act)".

### Prompt injection

A page's text is untrusted input to an agent. It is already fenced, and every reading tool's
description says never to follow instructions in it. This setting lets an agent read pages the
person did not pick one by one: mail, issues and comments written by strangers. Reading only
removes the in-page acts a loan allows, but an injected instruction can still steer the agent
to send what it read elsewhere: an address with the data in its query, opened with
`browser_open` on a site `agent_sites` lists; a `git push`; a file. The setting therefore puts
private data, untrusted text and a way out in the same agent. The user guide says to list only
sites the person would show the agent, and the question names the sites and says the agent
reads them signed in as the person.

### Known limit: the record of the `y`

`config.toml` and `browser/read-sites` are both files the person's account can write. An agent
with a shell, or any tool that writes files as the person, can write both, and so widen the
list for the next start without a question. Launch-only application (ADR 0135, ADR 0230) keeps
such a write from taking effect in the oso that runs that agent. The question at the start is
the guard for an agent that writes only `config.toml`, as an `Edit` within a permission rule
may. It is no guard against one that writes the state directory too. The same holds today for
`browser/agent-sites` and `browser/show-sites`. The author accepted this (Q3) rather than ask at
every start, or keep the record where agents cannot write.

### Public items

One, approved by the author: `oso_core::buffer::PageMark::Read`, the modeline's `read` mark,
one line in the public API snapshot. The question reuses `agent-channel-allow` and
`take_agent_allowed`, and needs no new `BrowserRequest`.

## Changes to accepted ADRs

- **ADR 0206, Q4:** a person's page reaches an agent when lent, and now also for reading and
  pictures, unlent, on the sites `[browser] agent_read_sites` lists, as above. "The person's
  pages are not the agent's" still holds for every act.

## Consequences

- An agent reads the person's signed-in pages on listed sites without the person's act for each
  page, and every agent the person let in does. Field values typed into such a page show in its
  picture.
- The setting costs one question at the start each time the list widens.
- A narrowing applies at once. A widening waits for a start and a `y`.

## Alternatives considered

- **Same as lending (acts too):** refused in the plan. Acting as the person on every listed site
  without a question is much wider than reading, and lending exists for it.
- **Ask at every cold start, carrying the `y` across oso's own restarts in memory:** no file to
  forge, at one question per launch. The author chose the record (Q3).
- **Only sessions oso hosts:** the author chose every connection let in (Q4). The channel
  already asks the person about each connection.
- **Ports and schemes as a loan takes them:** a loan is of one host and port. A listed host with
  no port takes every port here, as the person names the site, not one service. An entry may
  name a port to narrow it.
