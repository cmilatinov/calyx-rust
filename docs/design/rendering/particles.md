# Particles

`ComponentParticleSystem` holds authoring data only. `ParticleSimulation`
simulates the particle systems of one scene on the GPU, and each
`SceneRenderer`'s `ParticleRenderer` sorts and draws them.

Code: `crates/calyx_scene/src/component/particle/`,
`crates/calyx_scene/src/render/particle_simulation.rs`,
`crates/calyx_render/src/render/particle_renderer.rs`,
`assets/engine/shaders/particles/`.

## Authoring

A particle system is built from modules:

- Emission says how many particles spawn.
- Init modules (shape, velocity, forces, lifetime, size) fill each new particle
  on the CPU.
- The update module (forces) runs in a compute kernel over a flat
  `bytemuck::Pod` particle buffer.
- Size and color modules evaluate each particle by normalized age for
  rendering, also on the GPU, through `Curve` and `Gradient`
  ([Shaders](shaders.md#compute)).
- The emission rate, the lifetime and the size are
  [scalar values](#scalar-values).
- The rendering module optionally multiplies RGB by an HDR intensity, aligns
  stretched billboards with velocity or an emitter-local direction, and
  controls the minimum screen width. Defaults keep camera-facing particles
  with a 6 px floor. Colour and depth passes share the same billboard
  geometry.
- A non-serialized reset counter on the component asks the simulation to
  re-seed the system.
- Its `active` field pauses emission while live particles keep simulating;
  disabling the component clears it
  ([Component Enabled State](../scene/component-enabled-state.md)).

## Curves and gradients

A `Curve` (`math/curve.rs`) is a scalar over time as sorted keys (time,
value, interpolation: constant, linear or smooth), evaluated with
`Curve::evaluate`, holding the end keys' values outside them. Its inspector
edits keys on a normalized 0..1 timeline. `Gradient` (`math/gradient.rs`) is
its colour counterpart. Both evaluate on the GPU too
([Shaders](shaders.md#compute)).

## Scalar values

A `ScalarValue` (`math/scalar_value.rs`) is a number that is a constant, a
random value between two constants, or a `Curve`. Its inspector picks the form
from a list and carries the current numbers over to the new form. When the
random value is drawn, and what time runs along the curve, depends on the
setting:

| Setting | Random value drawn | Curve time 0..1 | Evaluated |
|---|---|---|---|
| Emission `rate` | once per loop | the emission loop | CPU, each step |
| `lifetime` | once per particle | the emission loop, when the particle spawns | CPU, at spawn |
| Size `size` | once per particle | the particle's age over its lifetime | GPU, each frame |

The emission loop is the emission's `duration`. With a duration of `0.0` it
never ends, so the curve plays over the first second after the system starts
and then holds its last value.

The size module's `randomness` offsets the size of each particle in every
form. The GPU always sizes particles by a curve: a constant or a random size
uploads a flat one, and the drawn part of a random size is in the particle's
`size_offset`.

A `ScalarValue` saves as its bare content: a number, `{min, max}` or `{keys}`.
Settings that were a plain number, range or curve before therefore load
unchanged, and save as the same JSON. The second matters for
[prefab links](../scene/prefab-links.md), which find overrides by hashing each
component's JSON: that is also why the size is still saved under `curve`.

## Simulation

- `ParticleSimulation` lives on `GameContext` and runs once per frame from
  `context::update_scene`, which runs `Scene::update` and then the
  simulation. The player calls it each frame.
- It binds to one `SceneId` and releases all its GPU state when it sees
  another. A `SceneId` is new for every constructed scene, a restored
  snapshot included, so the play copy and the scene it was copied from differ
  even though their object ids match.
- It drops a system on the first frame its object no longer has a
  `ComponentParticleSystem`.
- The CPU keeps per system only emission state, the random generator (seeded
  from the object's id) and a life ledger of each slot's age and lifetime, so
  it knows the live count, the `max_particles` cap and the lowest free slot
  without reading particles back.
- Kernels (`assets/engine/shaders/particles/particles_simulate.wgsl`): update
  (`advance_age` and semi-implicit Euler over the frame's queued steps) and
  spawn scatter.

## Editor preview

- The editor calls `GameContext::update_scene` with `UpdatedScene::Editor`
  from `update_game`. While play runs that is `context::update_scene` on the
  play copy.
- While play is stopped and the "Simulate particles in edit mode" button
  of the scene view (on by default, kept for the session only) is set, it runs only
  `ParticleSimulation::simulate` on the edit scene, never `Scene::update`, so
  the edit scene gets no physics, script or component updates. With the
  button off it releases the simulation, so no view draws particles. Paused
  play advances nothing.
- Play binds the new play copy and so starts from empty particles, and Stop
  rebinds to the edit scene, so the preview starts over. In-place edits keep
  the edit scene's `SceneId` and the preview runs on, and so does it when
  an undo or redo changes only component values. One that adds or removes
  objects or components, or changes the hierarchy, a component's enabled state
  or a prefab link, builds a new scene with a new `SceneId` and restarts it.
- Before it updates, the editor calls `GameContext::prepare_scene` with the
  same `UpdatedScene::Editor`, which runs `Scene::prepare` and then
  `ParticleSimulation::prepare` on the play copy when one exists, paused
  included, and on the edit scene otherwise, so curve and gradient edits
  reach a paused play copy and the edit-scene preview. The particle prepare
  acts only on the bound `SceneId`, so it never rebinds. The player prepares
  its current scene with `UpdatedScene::Current`.

## Rendering

Each `SceneRenderer`'s `ParticleRenderer` keeps only per-view state, draws
only when the simulation's `SceneId` is the drawn scene's, and evaluates each
system's particles into instances on the GPU:

- An alpha-blended system is bitonic-sorted back to front (dead slots last, draw
  count = live count) and gathered into its instance buffer.
- An additive one adds up to the same picture in any order, so it draws the
  evaluated slots as they are. A dead slot has size zero and draws nothing.

Spawns take the lowest free slot, so the live particles sit in the first slots
of the buffer. The kernels run over the slots up to the last live one, as the
ledger knows it (`EmitterState::used_slots`), rounded up to a power of two for
the sort. A system that shows 40 particles is therefore sorted in 21 steps,
also when its `max_particles` is the default 256, which would take 36.

All systems draw in one render pass, in the order of the scene, so one that comes
later draws over the ones before it. The profiler times recording all of this as
`Particle passes` on the CPU and as `Particles` on the GPU.

Thumbnail scenes are never simulated, so they draw no particles. How particles
reach the depth the post-processing chain reads is in
[Post-Processing Architecture](../post-processing/architecture.md#particles-and-depth).
