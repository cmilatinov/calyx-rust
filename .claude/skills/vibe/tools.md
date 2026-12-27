# Commands, folders and shared resources

## Commands

Work in Bash from the root of the calyx-rust checkout. Build once, then source
`env.sh` at the start of every call, since the shell forgets it:

```sh
cargo build --release -p calyx_gen -p calyx_ctl -p calyx_editor
. .claude/skills/vibe/env.sh <project>
gen concept <project>/asset_sources/<room>/props/lantern.toml   # calyx_gen
ctl info                                                        # calyx_ctl
```

`env.sh` is short. Read it for its other functions. `ctl <command> --help` and
`docs/process/agent-loop.md` explain the editor's commands, and
`docs/design/tools/asset-gen.md` the asset files. Write a negative number as
`-0.5`, since `calyx_ctl` refuses `-.5`. `give` and `ctl component set`
reset every field that you leave out, so send all that differ from the default.

Start what takes minutes in the background and wait for its end: a sound takes
5 minutes, a prop 2 to 7, a person 5 to 8, and the first build longer.

## Folders

| Path in the project | Holds |
| --- | --- |
| `asset_sources/vibe.toml` | The vibe. Only the director writes it |
| `asset_sources/<room>/room.md` | The plan. Only the director writes it |
| `asset_sources/<room>/{props,people,surfaces,skies,sounds}/*.toml`, `shell.toml` | The asset files |
| `assets/calyx_gen/<room>/` | Everything generated, ignored by git |
| `assets/calyx_gen/<room>/room.cxscene` | The room |
| `assets/calyx_gen/listen.html` | A page that plays all sounds |

Other images and scripts go into `.scratch/vibe/<room>/` of the checkout, also
ignored.

## One GPU job at a time

`calyx_gen` queues its own jobs and waits for enough free memory, so several
agents may call it at once. It names the programs that hold the memory. Close
only programs that you started. When a job waits longer than 10 minutes for
memory, tell the developer which program to close.

## One user of the editor at a time

Only the agent whose turn it is uses the headless editor: `vibe-model` for the
photo, then `vibe-set-dresser`, then `vibe-lighting`. The director starts one
only after the one before has reported.

- Start it with `editor`. When that says one is open already, somebody else uses
  it: report that and leave it alone.
- `ctl scene load` drops unsaved edits. Save with
  `ctl scene save <project>/assets/calyx_gen/<room>/room.cxscene`.
- End with `ctl shutdown`, also after an error. An open editor also takes GPU
  memory from the queue.
