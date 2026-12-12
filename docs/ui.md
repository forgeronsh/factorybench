# The local UI

`loopless ui` opens a full-screen terminal view of what loopless did on this machine: the runs
(live and past), the items, and a few light indicators. It is read only, it opens no network
connection, and the only file it writes is `<home>/ui.toml` (the look you chose in Settings).

![Home: the name, what runs, what needs a look](ui/home.png)
![Runs as a board by state](ui/runs.png)

The pictures use made-up runs (`examples/ui/sample.sh`) and the Unicode icon set.

## Try it

```sh
cargo install --path crates/loopless --locked --force
sh examples/ui/sample.sh          # a home of made-up runs, no model needed (optional)
loopless --home /tmp/loopless-ui-sample ui
loopless ui                       # your own home: $LOOPLESS_HOME, else ~/.loopless
```

`loopless ui --reports DIR` (repeatable) also reads the session reports (`loopless.session/0`)
found under `DIR`, up to four folders deep: the output of `loopless run --out`, of
`loopless demo`, or of a bench. A report whose run id the home already has is counted once.

## Pages

| Page | What it shows |
| --- | --- |
| Home | The name, the counts, the runs that need a look (said done and failed the check, blocked, failed) and the runs going now. |
| Runs | The runs as a board by state (Running, Needs a look, Failed, Done), or a list (`v`, or when the terminal is narrow). `Enter` opens a run: state, item, agent, model, time, check, tokens, change, a bar of its phases, the warnings, the conclusion verbatim and, while it runs, what the agent did last. |
| Items | The items of `<home>/items`, whether each passes the intake gate, and how many runs it had. |
| Indicators | Pass rate, median time, median cost, cost per passing run (failures included), the last 7, 14 or 30 days (`t`) of ended and passed runs, and one row per agent. |
| Settings | Theme (six), icon set (Nerd Font, Unicode, ASCII), motion, the backdrop. |

States are those of [the pilot playbook](pilot.md). The indicators are computed from the runs
alone, and an unknown value is a dash, never a zero.

## Keys

`1`-`5` jump to a page, `Tab` moves between the menu and the page, arrows or `h j k l` move,
`Enter` opens a run or changes a setting, `Esc` closes or goes back to the menu, `r` reads the
files again (they are read every two seconds anyway), `?` lists the keys, `q` quits.
`NO_COLOR` turns the colours off; the layout stays the same.

## A frame without a terminal

```sh
loopless ui --snapshot --page runs --size 120x36           # text
loopless ui --snapshot --page home --ansi --at 3           # with colours, the animation at 3 s
loopless ui --snapshot --page runs --run RUN_ID            # a run's card
```

## Why a terminal UI

The runs are on a machine that is usually reached by a terminal, `loopless` is a binary with no
server, and a TUI needs no port, no bundle and no second toolchain. A web page served on
`127.0.0.1` would add a server, assets and a build step for the same information. If that
changes, the page can read the same `Snapshot` (`crates/loopless/src/view/data.rs`).

## Where it comes from

The shell (sidebar, themes, icon sets, the forge animation behind the name, the key line) is
adapted from the `minifactory view` of `forgeronsh/minifactory` (Apache-2.0, same
organisation): `theme.rs`, `icons.rs` and `forge.rs` are copies with the product-specific
parts changed, and `draw.rs` keeps its palette and its home page layout. The pages, the data
and the indicators are loopless's own.
