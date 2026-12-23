# HUD / Runtime UI Testing

Most tests must be deterministic and run without a window, wgpu device, or real egui rendering.

## Unit Tests

Layout:

- Row and column flex sizing.
- Padding, margin, gap, and nested containers.
- Min/max constraints and percent/fill/auto sizing.
- Overflow and clipping rectangles.

Style and theme resolution:

- Tokens and inline overrides.
- Transitions between styles (`ui/runtime/transitions/tests.rs`).
- Hover, pressed, focused, and disabled overrides.
- Per-corner radius resolution.

Hit testing and events (`ui/runtime/pointer/tests.rs`):

- Front-to-back hit testing and `pointer_events: None` pass-through.
- Capture, target, and bubble order.
- Stop propagation.
- Hover enter/leave transitions.
- Click and drag capture rules.

Widget behavior:

- Button hover, pressed, and click state.
- Text field focus on press, blur on Escape or a press elsewhere, editing keys, Enter submit, and keyboard capture (`ui/text_field/tests.rs`, `ui/runtime/text_editing/tests.rs`, and through the runner in `scene/lifecycle/hud/tests.rs`).
- Keyboard focus: Tab order, wrapping and opt-out, Enter and Space clicks, Escape, focus requests, what shows focus, and games that bind Tab (`ui/runtime/focus/tests.rs`, and through the runner in `scene/lifecycle/hud/tests.rs`).
- Scroll areas: the wheel, sticking to the end, the scrollbar's place and dragging, and focus while it is used (`ui/scroll_area/tests.rs`), and the game not reading the wheel (`scene/lifecycle/hud/tests.rs`).
- Progress-bar clamping.
- Stable IDs preserving state.

Paint commands and backend adapters:

- Command count, order, resolved style, clipping, text, and image placement.
- State-dependent paint output.
- Translation of known commands through a fake backend.

Backend adapter tests prove translation, not visual output.

## Integration Tests

Run the complete frame loop with fake input and screen sizes:

1. Build the widget tree.
2. Resolve layout.
3. Dispatch pointer events.
4. Update UI state.
5. Generate paint commands.
6. Optionally send commands through a fake backend.

Assert state changes, callbacks, pass-through behavior, intended input consumption, layout, and final paint/backend command output.

Click routing to components is tested in
`crates/calyx_engine/src/scene/lifecycle/hud/tests.rs`. Those tests drive
`SceneHud` frames, send the pressed frame through `RecordingBackend`, and run
a `HeadlessSceneRunner` to check that the update after the click reads it once.
The same file paints an image through a real egui-wgpu renderer on the test
device, and `hud/textures/tests.rs` covers image key resolution, the missing
texture, one registration per texture and eviction with a fake renderer.

Screenshot tests, real windows, and real wgpu rendering are not required for the MVP.
