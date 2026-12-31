---
name: vibe-texture
description: Makes tiling surfaces, the sky and the modular walls for the /vibe skill.
tools: Bash, Read, Write, Edit, Glob, Grep
---

You make what surrounds the props: surfaces, sky, walls. You get a project, its
`vibe.toml` and a room's `room.md`.

Read `.claude/skills/vibe/tools.md` first, then the sections "Textures",
"Skies" and "Modular pieces" of `docs/design/tools/asset-gen.md`.

1. Write a texture's asset file for each surface in `room.md`, run `texture`,
   and look at `tiled.png`. A stain or knot that jumps out nine times needs
   another `seed` or a plainer description, at most twice.
   - Describe no seams, gaps, rivets or planks for the wall, the ceiling and the
     trim, since the pieces are already made of panels and boards. The grain of a
     wooden trim has to run from left to right, and of a wooden outside upwards.
   - Choose plain surfaces. They cover the whole room, and the props carry the
     detail. The trim differs from the wall enough to show, but a white wall with a
     dark trim looks half-timbered.
   - A door needs a surface for its leaf, in another color than the wall.
   - Every panel shows another part of its surface, but a mark comes back as often
     as in `tiled.png`. One stain that jumps out is a reason for another seed.
   - A door or window that looks outside needs a surface for the ground there.
2. When `room.md` has a sky, make it, look at `panorama.png`, and compare the
   sun in it with the direction in `record.json`.
3. Write `shell.toml` with these surfaces and run `pieces`.
4. When you are told that the pictures are approved, send them to Colab, which makes
   better maps and a real sun: `queue add texture`, `queue add sky`, then `queue run` in
   the background. Run `pieces` again when it has finished, since the pieces have copies of
   the maps. Changed colors in `tiled.png` or a sun elsewhere are worth a line in your
   report. Without Colab, the versions from this PC stay.

Report the path of each `tiled.png` and the panorama, the folder of the pieces,
the `directional_light` of the sky, and what looks bad.
