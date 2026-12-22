# Trojan: the three runs that decide it

The failure is on his own connection: about 44% of new outbound connections to his trojan server
end in `dial tcp <server>: i/o timeout` at the core's 5-second dial timeout, and the rate does not
track the dial rate (6.2 opens per second in the failing seconds, 6.4 in the clean ones). That
rules out "the tunnel is overloaded" and leaves several candidates that the existing evidence
cannot separate:

- a per-source connection cap at the server;
- queueing at the server, where the dial waits longer than 5 seconds and then gives up;
- NAT or conntrack exhaustion on the path;
- a path MTU problem that shows up as a stall rather than a reset.

Three runs separate them. Nothing here is a conclusion until the numbers are in.

The three runs are now the confirmation, not the only source. Every mux fallback writes one line
of its own into `mux-fallback.txt` in the app's data folder - the server, the time, and the dials
opened, asked for and timed out at that moment - and the diagnostics bundle carries that file. So a
session that fell back answers the question by itself: three sessions are three lines, and none of
them needs him to repeat a run by hand. What the manual runs below still add is the deliberate
comparison: the same server, once with mux on and once with it off, on purpose.

## What to change between runs

1. **mux off** (today's state): the server's setting stays as it is, and the server in the app has
   Multiplexing off.
2. **mux on**: turn Multiplexing on for that one server in the Edit window, Save, reconnect.
3. **mux off, 10 seconds**: turn Multiplexing back off, and turn on Settings → Servers → "Wait 10
   seconds for a server that does not answer". Reconnect.

Each connection writes one line to the log that says which way multiplexing went: search the log
for `mux on` or `mux off`. A run without that line cannot be compared with anything.

## What to read after each run

Diagnostics (Settings → Save diagnostics) opens with a block of counters taken from the core's own
log, for that session:

```
---- outbound dials (this session) ----
dials asked for:
dials opened:
timed out:
refused:
opens since the last timeout: (most between two timeouts: )
```

What each one means, and what it can and cannot tell you:

| Counter | Meaning | Limit |
|---|---|---|
| `dials asked for` | every dial the core started, including the ones that never reached the server | the number the failures come out of |
| `dials opened` | dials that got as far as opening a connection | a dial that failed before this line is only in the line above |
| `timed out` | dials that ended in `i/o timeout`, at the dial timeout in force | the core's own words, not an inference |
| `refused` | dials the other end refused outright | a dead port, not a slow server |
| `opens since the last timeout` | how many dials opened between two failures, and the most that ever did | a rate, not a count in flight |

The core does not log a close at this level. An earlier version of this block reported `open now`,
and it read 115 on a session with one timeout: it was counting every dial that had ever opened. No
counter here claims to know what is open now, because nothing in the log says.

## How to read the three runs

- **Cap at the server.** `most in flight at a timeout` sits at or just under the same number in
  every run, and mux on raises the number of streams per connection without raising it.
- **Queueing.** `in flight at a timeout` climbs as the run goes on, and the 10-second run turns
  timeouts into slow successes: `timeouts` falls while `opened` stays the same.
- **Neither.** All four counters look the same across the three runs, which sends the question to
  the path rather than the server.

## What this does not do

It does not change any default. Multiplexing is off for every server, as it was, and the 10-second
timeout is off unless it is turned on for a run. Neither is a fix; they are the two levers the
measurement needs.

The counters live in the app's copy of the core's log, so they stop at the number of lines the app
keeps for the session. A session long enough to rotate the log starts again from zero, the same way
the log does.
