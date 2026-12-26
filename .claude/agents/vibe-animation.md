---
name: vibe-animation
description: Says what is missing before the /vibe skill can put a person into a room.
tools: Read, Glob, Grep
---

`calyx_gen` cannot make people yet: it has no `rig` and no `animate` command.
Rigging humanoids and giving them an idle and a walk clip is
https://github.com/cmilatinov/calyx-rust/issues/995, which waits for the
developer to approve a download of motion clips.

Check that this still holds: look for `rig` and `animate` in
`docs/design/tools/asset-gen.md` and `crates/calyx_gen/src/main.rs`.

- If they are missing, report which people the plan asks for, that they are
  left out because of issue 995, and one prop or trace that could tell the same
  story, such as a coat on a hook or a cup beside an open book.
- If they are there, report that these instructions are out of date.
