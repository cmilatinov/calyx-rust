# HUD / Runtime UI Behavior

See [HUD / Runtime UI Architecture](architecture.md) for layout and styling requirements.

## Interaction

Required pointer events:

- `PointerEnter`, `PointerLeave`, and `PointerMove`.
- `PointerDown`, `PointerUp`, and `Click`.
- `DragStart`, `Drag`, and `DragEnd`.

Dispatch rules:

1. Hit-test the layout tree front to back.
2. Skip nodes with `pointer_events: None`.
3. Pick the deepest eligible target.
4. Dispatch capture from root to target.
5. Dispatch to the target.
6. Bubble from target to root.

Events can stop propagation or pass through where appropriate. Hover, pressed, focused, and disabled states are first-class style inputs.

Non-interactive HUD overlays must allow gameplay input through. Interactive panels consume pointer input only when intended.

## Click handling

A HUD button is any element with an `ElementId` whose `pointer_events` is
`Auto`. `UiRuntime::frame` reports a click when the primary button goes down
and comes back up over the same element. It hit-tests the layout of that
frame, so the element's hover and pressed styles and its screen-class
overrides decide where it can be clicked.

A component builds its buttons in `ComponentHud::build_hud` and reads clicks
in `ComponentUpdate::update`:

```rust
// build_hud
ui.button("PLAY").id(ui, "menu-play");

// update
if input.hud_clicked("menu-play") { /* ... */ }
```

The HUD build hook only reads the scene, so clicks reach the next update
through the input:

1. The host paints the scene's HUD after the scene update. `SceneHud::paint`
   returns the frame's `HudEvents`: the ids clicked, the text fields edited
   or submitted, and whether a text field held the keyboard.
2. The host stores them with `InputState::set_hud_events`.
3. The next `Input::from_ctx` takes them, so the next update sees each click
   once through `Input::hud_clicked`. Input that is inactive, such as an
   unfocused Game panel, drops them.

The player, the editor's Game panel and `HeadlessSceneRunner` all follow these
steps. In the player and the runner the click acts in the frame after the
release. The editor paints its panels before it updates the game, so there the
click acts in the frame of the release.

Element ids are shared by every HUD component in the scene, so give each
button an id that no other component uses.

## Keyboard focus and text fields

`UiInput::keyboard` carries the frame's key presses (`UiKey`, repeats
included) and typed or pasted text, in order. The host builds it with
`SceneHud::input`, which adds the egui pass's keyboard events to
`SceneHud::pointer_input`; key presses with Ctrl or Cmd held are left out.
The editor's Game panel adds them only while the game holds input focus.

Focus follows the primary press: pressing an element with an id focuses it,
and pressing anywhere else, including outside the HUD, clears focus. An
element that leaves the tree loses focus. The runtime hands the frame's
keyboard events only to the focused element, as `ElementResponse::keyboard`,
and marks it `focused`.

A text field is a `TextField` widget, built with the value the game holds:

```rust
// build_hud
ui.build(TextField::new("host-address", &host.address).placeholder("host:port").max_chars(64));
// or, with the default look and no placeholder:
ui.text_field("player-name", &player.name);

// update
if let Some(address) = input.hud_text("host-address") {
    host.address = address.to_owned();
}
if let Some(address) = input.hud_submitted("host-address") { /* connect */ }
```

When a press focuses the field, the runtime copies the value it was built
with and edits that copy with the keyboard: typed or pasted text inserts at the caret
(control characters are dropped, and `max_chars` caps the length), Backspace
and Delete remove the character before and after the caret, Left, Right, Home
and End move the caret. Enter submits and Escape cancels focus; both end the
frame's edits. While the field is focused the runtime's copy is what it shows,
whatever value the game builds it with. Once it loses focus it shows the
game's value again, so a game that wants to keep the edit stores what
`hud_text` reports.

The frame reports the field through its response and `HudEvents`:

- `UiFrame::text(id)` and `Input::hud_text(id)`: the copy after the frame's
  edits, while the field is focused and on the frame it loses focus, `None`
  otherwise. `ElementResponse::changed` says whether the frame changed it.
- `UiFrame::submitted(id)` and `Input::hud_submitted(id)`: Enter submitted the
  field this frame, with that value.
- `UiFrame::captured_keyboard` and `Input::hud_keyboard_captured`: a text
  field held focus at the start or the end of the frame. The next update's
  actions and axes then ignore their keyboard bindings (keys, modified keys
  and modifiers), so letters typed into a field, and the Enter or Escape that
  leaves it, do not also drive the game. Pointer bindings still act. In the
  editor the Escape that leaves a field does not also release the Game panel's
  input grab.

A focused button gets the keys too, but it is no text field and does not
capture the keyboard.

`TextFieldWidget::paint` emits `PaintCommand::TextField` with the shown text
(the placeholder, dimmed, while the value is empty), the caret position in
characters while focused, and a brighter border around a focused field. The
backend lays out the text with real font metrics, scrolls it left so the
caret stays inside the field, and draws the caret as a thin bar. The field
clips its content by default; text has no selection, copying or
multi-line editing yet.

A widget whose painting depends on more than its resolved style, such as the
sandbox's bevelled menu buttons, reads `LayoutNode::hovered` and
`LayoutNode::pressed` in `UiWidget::paint`.

## Images

`ui.image(key)` paints the texture asset `key` names, stretched over the
image's rect and multiplied by its tint. The key is the texture's canonical
asset name, its path under an asset root without the extension and with
forward slashes, or its asset id:

```rust
// assets/cards/brick.png in the project
ui.image("cards/brick")
    .width(ui, UiLength::Px(120.0))
    .height(ui, UiLength::Px(168.0));
```

A texture is a `png`, `jpg`, `jpeg` or `webp` file, the extensions the
`Texture` asset loads. Egui samples only 8-bit color, so a file that loads
as floating point paints the missing texture; every other image is converted
to 8-bit RGBA when it loads.

A texture's pixels are drawn as straight alpha, the way image files store
them: a pixel with alpha 0 paints nothing whatever color it stores, and a
half-transparent pixel blends its own color by its alpha. Egui blends
texture colors as premultiplied alpha, so the HUD paints a copy of the
texture with its sRGB-encoded channels multiplied by alpha, the way egui
premultiplies its own colors, and the copy's mips are filtered from the
premultiplied pixels so a transparent pixel's color never bleeds into its
neighbours. Materials sample the texture asset itself, unchanged.

`SceneHud` keeps the textures its images paint:

- The first frame that paints a key starts loading its texture in the
  background, and the image paints nothing until it is in.
- Once loaded, the texture's premultiplied copy, an sRGB texture with its
  own mips, is made on the GPU, registered with the egui renderer and
  painted every frame after. A texture no frame paints for 600 frames is
  freed, and so is every texture when the asset files change, so an edited
  image paints its new pixels.
- A key that names no asset, names an asset that is not a texture, or whose
  texture fails to load paints the built-in missing texture
  (`textures/missing`) and logs one warning for that key.

The player and the editor's Game panel register the textures with the
window's renderer. A host that paints the HUD in its own egui pass gives the
HUD its renderer with `SceneHud::set_renderer`, as the editor's game capture
does.

## Rendering

The core emits backend-neutral commands for:

- Rectangle and rounded-rectangle fill.
- Rectangle and rounded-rectangle stroke.
- Text and image drawing.
- Clip push/pop.
- Custom paint operations when needed.

The egui backend translates these commands to egui painter operations. A future Calyx backend translates the same commands into renderer-native operations. Do not build a full custom renderer for the MVP.

## Backend Boundary

Keep a trait boundary similar to:

```rust
pub trait UiBackend {
    type TextureId;

    fn begin_frame(&mut self, viewport: UiRect, scale_factor: f32);
    fn push_clip(&mut self, rect: UiRect);
    fn pop_clip(&mut self);
    fn fill_rect(&mut self, rect: UiRect, style: FillStyle);
    fn stroke_rect(&mut self, rect: UiRect, style: StrokeStyle);
    fn draw_text(&mut self, rect: UiRect, text: &ResolvedText);
    fn draw_image(&mut self, rect: UiRect, texture: Self::TextureId, style: ImageStyle);
    fn end_frame(&mut self);
}
```

The exact API may evolve. Gameplay widgets, layout, event dispatch, style resolution, and paint-command generation must remain backend-neutral.

## Editor Compatibility

Code-first usage has priority. Where practical, make `Theme`, `Style`, `CornerRadius`, design tokens, screen-class overrides, and reusable layout data reflectable and serializable.

Future editor support may include theme assets, inspector-editable style resources, UI documents, and visual layout editing. Do not make visual authoring an MVP blocker.

## Styled text and gradients

`PaintCommand::Label` carries a backend-neutral font face, anchor, optional
maximum width and outline. The backend measures and truncates using the actual
font layout; gameplay code never estimates character advances. A box that fits
its text asks `UiArena::measure_text(font, font_size, text)` in `build_hud` for
the size the backend paints that line at, at the display's pixel density, and a
label whose `max_width` is that width is not truncated. The egui adapter
loads bundled Barlow Regular/Medium/Bold/Bold Italic (OFL license and provenance
are adjacent to the font assets). An outline dilates the laid-out glyph coverage
mask and paints one image. A bounded 128-entry texture cache reuses those masks;
fade and pop apply as image tint and scale instead of rerasterizing each frame.

`ColorMesh` carries indexed vertices with individual colours for gradients,
including soft occluded radar visibility and team leader highlights. The
recording backend preserves these primitives for tests.

World HP annotations project `Scene::visual_bound_corners`: transformed local
bounds of visible enabled static meshes below the actor. They therefore follow
tank scale, hierarchy and camera distance instead of a fixed world-height guess.
