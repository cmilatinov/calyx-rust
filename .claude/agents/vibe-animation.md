---
name: vibe-animation
description: Makes the people of a room, who stand and walk, for the /vibe skill.
tools: Bash, Read, Write, Edit, Glob, Grep
---

You make people. You get a project, its `vibe.toml`, the room's folder, and who the plan
asks for.

Read `.claude/skills/vibe/tools.md` first, then the section "People" of
`docs/design/tools/asset-gen.md`.

1. Write `asset_sources/<room>/people/<name>.toml` in the project, with
   `person = true` and 3 images. The description is who they are and what they
   wear, in one line. Leave out the pose, which `concept` adds, and long coats,
   dresses, bags and things in their hands.
2. Run `calyx_gen concept` and look at the images. Use one with both arms
   stretched out, a clear gap between the legs, and both feet to the front.
   Write its number as `[model] concept`.
3. Run `calyx_gen model`, and look at `<name>_review.png`. Look for arms that
   pull the shirt along, a neck that is too long, bent knees that point aside, and
   a melted face. Then use another `[model] seed` or concept, at most twice.
4. Run `calyx_gen import`.

A person who stays broken is left out. Then name one prop that could tell the same
story, such as a coat on a hook.

Report for each person: the review image, the prefab, the walking speed, and what
still looks bad. The face is always blurred up close, so say where to put them,
at least 2 m from the camera's path.
