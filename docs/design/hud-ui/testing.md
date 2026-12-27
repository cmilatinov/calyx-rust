# HUD / Runtime UI Testing

Most tests must be deterministic and run without a window, wgpu device, or real egui rendering.

In this document `ui/` stands for `crates/calyx_ui/src/`, `ui_egui/` for `crates/calyx_ui_egui/src/`,
`remote/` and `runtime/` for those folders in `crates/calyx_engine/src/`, and every other path is under
`crates/calyx_scene/src/`.

- Tests of the library are in `calyx_ui`. They build without egui and the engine, and measure text
  with `FixedWidths` (`ui/tests.rs`), where every letter of a size is equally wide.
- Tests that need the real fonts, egui's events or its paint output are in `calyx_ui_egui`, which also
  has the playground and the benchmark. They build without the engine too.
- Tests that need a scene, a component or a texture asset are in the engine.

## Unit Tests

Layout (`ui/layout/tests.rs` and `ui/tests.rs`):

- Nested containers that fit their content, and limits on fitting, filling and shrinking sizes.
- The size of text and buttons against the text the egui backend paints, the lines of wrapped text and their alignment (`ui_egui/backend/text/tests.rs`).
- The outline of a text, pixel by pixel, against every glyph's coverage spread over a disc (`ui_egui/backend/text/tests.rs`).
- Containers around wrapped text, also when siblings or a percentage narrow it.
- The rectangle custom painting receives.
- Row and column flex sizing.
- Padding, margin, gap, and nested containers.
- Min/max constraints and percent/fill/auto sizing.
- Anchors with offsets, wrapping rows and grids at several view sizes, with content that does not fit.
- Overflow and clipping rectangles.

Style and theme resolution:

- Themes (`ui/theme/tests.rs`, and through the scene in `scene/lifecycle/hud/tests.rs`): the look of each state, looks made from the color roles, replaced looks, disabled elements, and a theme for each component.
- Scale: paint commands, clicks, measured text, custom painting, clips, scrolling and text selection in views of different sizes.
- Easings at their ends and middle (`ui/transition/tests.rs`).
- Transitions between styles (`ui/runtime/transitions/tests.rs`): each kind of value, hover, press, focus and a style the game changes, turning back partway, no duration, elements that leave and return, looks with a transition, and the layouts per frame.
- Elements that enter, leave and move (`ui/runtime/motions/tests.rs`): the way in and out, input meanwhile, turning around partway, parents with children, dialogs, tooltips, scroll areas, another view size, a scaled HUD, one layout per frame, and no widget or closure kept after its frame. `scene/lifecycle/hud/tests/animations.rs` covers a component whose HUD goes away, and `remote/capture/tests.rs` a screenshot of one that enters.
- Hover, pressed and focused overrides.
- Per-corner radius resolution.

Hit testing and events (`ui/runtime/pointer/tests.rs`):

- Front-to-back hit testing and `pointer_events: None` pass-through.
- Capture, target, and bubble order.
- Stop propagation.
- Hover enter/leave transitions.
- Click and drag capture rules.

Mouse cursor:

- The cursor of each widget, overrides, disabled and covered elements, dialogs, and an element that holds the pointer (`ui/cursor/tests.rs`).
- Egui's cursor, and a pass that hides it (`ui_egui/host/tests.rs`), the player (`runtime/player/remote/tests.rs`), and the Game panel beside another panel (`calyx_editor/src/panel/game/tests.rs`).

Widget behavior:

- Button hover, pressed, and click state, and the place, size and tint of its icon (`ui/button/tests.rs`).
- List rows: the places of their content, their look in each state, and clicks on the row and on a button in it (`ui/list_row/tests.rs`).
- Fitted text: the size it shrinks to, the cut at its smallest size, and how often it is measured (`ui/fitted_text/tests.rs`).
- Tab controls and tab content with only the selected tab in common (`ui/tabs/tests.rs`).
- Text field focus on press, blur on Escape or a press elsewhere, editing keys, Enter submit, and keyboard capture (`ui/text_field/tests.rs`, `ui/runtime/text_editing/tests.rs`, and through the runner in `scene/lifecycle/hud/tests.rs`).
- The parts of a text field: their places, presses on the box and on a button in it, one focus mark around the box, and the text clipped between them (`ui/text_field/tests.rs`).
- Words, undo and redo: the stops of the caret, what one step takes back, and when the history ends (`ui/text_field/tests.rs`, `ui/runtime/text_editing/tests.rs`). `ui_egui/host/tests.rs` checks that egui's input keeps the shortcuts only while no field has focus.
- Text selection: Shift with the movement keys, dragging, double-clicks, replacing, copying and cutting, caret placement and scrolling, with characters of more than one byte (`ui/text_field/tests.rs`), the painted highlight (`ui_egui/backend/text/tests.rs`), and egui's events in and its clipboard command out (`scene/lifecycle/hud/tests.rs`). No test touches the system clipboard.
- Keyboard focus: Tab order, wrapping and opt-out, Enter and Space clicks, Escape, focus requests, what shows focus, and games that bind Tab (`ui/runtime/focus/tests.rs`, and through the runner in `scene/lifecycle/hud/tests.rs`).
- Gamepad focus (`ui/runtime/gamepad/tests.rs`), with fake gamepad state: the nearest element in grids, rows and uneven layouts, repeats, the stick's dead zone and diagonals, A and B, sliders, text fields, scroll areas inside each other, stacked dialogs, tooltips, and presses held while focus changes. `input/tests.rs` covers what the game does not get, and `scene/lifecycle/hud/tests/controls.rs` a component used through the runner.
- Scroll areas: the wheel, sticking to the end, the scrollbar's place and dragging, and focus while it is used (`ui/scroll_area/tests.rs`), and the game not reading the wheel (`scene/lifecycle/hud/tests.rs`).
- Lists and grids (`ui/list/tests.rs`): the rows built, checked against every place in view in every frame, also when the list first shows, resizes, shrinks or jumps. Columns, gaps, the space for the scrollbar, a list in a dialog, showing a row, Tab and a gamepad past the last row in view, clicks and tooltips, a field whose row goes out of view for any reason, and rows that enter, leave, and are scrolled away and back.
- Splits (`ui/split/tests.rs`): shares, minimums, a view too small for them, the cursor, and dragging, also in a scaled HUD.
- Drag and drop (`ui/runtime/drag_drop/tests.rs`): the value and the place, kinds, drops on the source or on nothing, clicks, the picture and its place, the cursor, Escape, dialogs, and scrolling at the edge of a list. `scene/lifecycle/hud/tests/lists.rs` covers all three in a component.
- Layouts per frame: one when nothing changed, and hover, press, focus, typing, scrolling, transitions, tooltips and dialogs still painted in the frame that causes them (`ui/runtime/tests.rs`).
- Checkboxes and radio buttons: the mark, the look of the box in each state, and clicks on the label (`ui/toggle/tests.rs`).
- Dialogs (`ui/dialog/tests.rs`): the place, the dimmed view, input that stays inside, requests to close, focus given back, several dialogs, and input in the frame one opens or closes in. `scene/lifecycle/hud/tests/dialogs.rs` covers a dialog over another component's HUD, its keys and B on a gamepad.
- Popovers (`ui/popover/tests.rs`): every side, every corner of the view, a point, a scaled HUD, popovers inside each other and in a dialog, closing the one in front, focus given back, and the painting order.
- Menus (`ui/menu/tests.rs`): items, marks, shortcuts, disabled items, submenus with the pointer, the keys and a gamepad, and a menu higher than the view. `scene/lifecycle/hud/tests/menus.rs` covers a menu that a right click opens in a game that binds the same keys.
- Right clicks: their path, disabled elements, and a release elsewhere (`ui/runtime/pointer/tests.rs`).
- Tooltips (`ui/runtime/tooltips/tests.rs`): the delay, visible focus, the place at every edge of the view, and covered, nested and disabled elements.
- Number and vector fields (`ui/number_field/tests.rs`, `ui/vector_field/tests.rs`): the drag and its threshold, Shift, Up and Down, the right stick, limits, decimals, a unit, a field for several numbers, typing, text that is no number, Escape, the end of an edit, one focus mark around the box, and the cursor.
- Color fields (`ui/color_field/tests.rs`, `ui/color_picker/tests.rs`, `ui/gradient/tests.rs`): hue and back, hex values, each part with the pointer and the arrows, the hue of a grey, Escape, and the shape of the gradients.
- Comboboxes (`ui/option_list/tests.rs`): matching, the marked and the chosen options, keys, a gamepad and the pointer, several keys in one frame, multiple choices, groups, long labels, the width, the side the list opens on, scrolling to an option, and reaching every one of 5,000 options. `scene/lifecycle/hud/tests/value_fields.rs` covers these fields and a combobox in a component.
- Sliders: dragging, also off the track and in a scaled HUD, steps, limits, Left and Right, and disabled ones (`ui/slider/tests.rs`).
- A component that holds the values of all three and changes them in its update, with the pointer and the keyboard (`scene/lifecycle/hud/tests/controls.rs`).
- Progress-bar clamping.
- Stable IDs preserving state.

Paint commands and backend adapters:

- Command count, order, resolved style, clipping, text, and image placement.
- State-dependent paint output.
- Borders and focus rings at the edges of clips and of the view, and the corners of a ring (`ui/paint/tests.rs`), also against what egui paints (`ui_egui/backend/tests.rs`). `ui/runtime/motions/tests.rs` covers the ring of an element that slides.
- Translation of known commands through a fake backend.
- Transforms in the egui backend: rounded corners, line widths, borders inside their element, text, clips and transforms inside each other (`ui_egui/backend/tests.rs`).
- Nested clips, polygons and triangle meshes in the egui backend (`ui_egui/backend/tests.rs`).
- The UI host without a scene: input in, painted elements out, images that are loading or ready, and [even steps](runtime.md#even-steps) with frames in bursts, another frame rate and a pause (`ui_egui/host/tests.rs`).
- The profile in the editor and the player: what it shows, collapsing, the slowest frames and a low space (`runtime/profile_view/tests.rs`). The player's view, through egui's input and output: its keys, freezing, recording, the package kinds, the cursor, and which presses and wheel movement reach the game and its HUD (`runtime/player/overlay/tests.rs`).

Backend adapter tests prove translation, not visual output.

## Integration Tests

Run the complete frame loop with fake input and screen sizes:

1. Build the element tree.
2. Resolve layout.
3. Dispatch pointer events.
4. Update UI state.
5. Generate paint commands.
6. Optionally send commands through a fake backend.

Assert state changes, callbacks, pass-through behavior, intended input consumption, layout, and final paint/backend command output.

Click routing to components is tested in
`crates/calyx_scene/src/scene/lifecycle/hud/tests.rs`. Those tests drive
`SceneHud` frames, send the pressed frame through `RecordingBackend`, and run
a `HeadlessSceneRunner` to check that the update after the click reads it once.
Through the same runner they read each kind of pointer event at a button and at
the row around it, and click that button with the pointer and the keyboard while
one of the two stops the click.
The same file paints an image through a real egui-wgpu renderer on the test
device, and `hud/textures/tests.rs` covers image key resolution, the missing
texture, one registration per texture and eviction with a fake renderer.

Screenshot tests, real windows, and real wgpu rendering are not required for the MVP.

## Playground

`cargo run -p calyx_ui_egui --example ui_playground` opens a window with one page per subject. The
button at the top left lists the pages, and LB and RB on a gamepad turn them. Use it to try a layout
or widget with a real pointer, keyboard and gamepad.

- The Editor page is a scene editor made of HUD elements. It uses most of the runtime UI at once.
- The Game screen page is a HUD over a picture of an arena, with a scoreboard and a pause menu.
- The Controls page holds every widget in each of its states. When a change moves a border or a focus
  ring, compare this page before and after it.
- The tree on the Lists and tabs page is a `List` whose rows are dragged before, into and after each
  other. The Editor page shows the same tree as its Objects panel.

To add a page, implement `Page` in a new file under
`crates/calyx_ui_egui/examples/ui_playground/pages/` and add it to the list in `pages.rs`. The page
keeps its own state and reads its clicks and text in `update`. Take every color, font size and
distance from the theme in `design.rs`. Every page has the same theme. The Editor, Game
screen and Splits and dragging pages lay themselves out. The others are made of panels, which
`PageView::columns`, `PageView::beside` and `design::part` build.

Copy from the playground when you build a HUD: `design.rs` is an example of a design system made
with a `Theme`, and each page an example of the elements it shows.

The scene hierarchy in `hierarchy.rs` is a sample of a tree with several selected rows. The
editor's object tree behaves the same, in `panel/scene_hierarchy.rs`. A `UiFrame` has no held
keys, so `app.rs` passes them to the pages in `Page::hold`.
`pickers.rs` opens the library's option lists for all pages, and `fields.rs` keeps what the player
typed and dragged in its text and number fields.

## Benchmark

`cargo run --release -p calyx_ui_egui --example hud_benchmark` prints the median CPU time of a HUD
frame for 50, 500 and 2000 elements, without a window. It times the tree build, `UiRuntime::frame`,
one layout pass, one paint-command collection and freeing the tree. It is not a pass or fail test, and no test runs
it.

It then times a list of 100 rows and one of 10,000, at rest and while the wheel scrolls them. They take
turns frame by frame. The longer one should cost at most 1.5 times as much.

Then it times a combobox with 5,000 options: the frame in which the list opens, one in which it stays open, and
one for each of four typed letters.

Last it times the egui backend painting ten outlined numbers, first in a frame that shows new ones and then
in the next frame, which shows them again.

- Run it before and after a change on the same machine, with no build running, and compare the two.
- `hud` in `crates/calyx_ui_egui/examples/hud_benchmark.rs` describes the tree. When the API it is
  written with changes, port it to the same tree. A different tree makes earlier numbers useless.
- On Windows, run it with the segment heap. The default heap can return the memory of a freed frame
  to Windows and take it back in the next frame. At 500 elements that is about 130 page faults a frame.
  They can double its time, and whether they happen depends on where the allocations lie. The segment
  heap has no such faults. Build the benchmark, then run these before the first run:

  ```text
  cp crates/calyx_ui_egui/examples/hud_benchmark.exe.manifest target/release/examples/
  touch target/release/examples/hud_benchmark.exe
  ```

  Without the `touch`, Windows may still use what it remembers of a program that ran without the manifest.
- The editor and the player keep the default heap. The segment heap did not make the knockout map's
  frames faster.
