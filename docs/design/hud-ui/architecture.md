# HUD / Runtime UI Architecture

Related guidance:

- [Runtime and backend](runtime.md)
- [Testing strategy](testing.md)
- [HUD visual direction and concepts](visual-direction.md)

## Goals

- Provide a code-first runtime UI system for Calyx HUDs.
- Keep gameplay composition simple and ergonomic.
- Support responsive layouts without relying on hardcoded pixel placement.
- Keep rendering backend-swappable between egui and a future Calyx renderer backend.
- Reuse existing rendering capabilities instead of building a custom renderer for the MVP.
- Make themes, styles, and layout data reflectable and serializable where practical.

## Pipeline

Use a Flutter-inspired pipeline:

```text
Element tree -> Layout tree -> Paint commands -> Backend adapter
```

The core UI layer must not depend on egui, wgpu, or Calyx renderer internals. It produces backend-neutral layout, event, and paint data.

Core concepts:

- `Element`: one element of a HUD as a plain value. It owns its widget, its styles and its children.
- `UiWidget`: how an element lays out and paints. The engine's widgets implement it, and a game implements it for its own.
- `ElementId`: stable identity for state, focus, hover, and event routing.
- `LayoutNode`: resolved tree with final screen-space rectangles.
- `PaintCommand`: backend-neutral drawing commands.
- `UiRuntime`: retained frame state, focus and pointer capture ([modules](runtime.md#modules)).
- `UiContext`: what the host gives the code that builds the HUD. It measures text.
- `UiBackend`: adapter that consumes paint commands.

Use `EguiUiBackend` initially. A future `CalyxUiBackend` can translate the same commands into renderer-native primitives.

## Developer Experience

A HUD is a tree of `Element` values. A function makes each kind of element, and its methods set the id, the styles and the children:

```rust
use calyx_engine::ui::{button, column, row, text, Element, UiLength};

fn lobby(players: &[Player]) -> Element {
    column()
        .gap(8.0)
        .child(text("Lobby").font_size(26.0))
        .children(players.iter().map(player_row))
        .child(button("Ready").id("ready"))
}

fn player_row(player: &Player) -> Element {
    row().gap(8.0).children([
        text(&player.name).width(UiLength::Px(200.0)),
        text(&player.status),
    ])
}
```

- `ComponentHud::build_hud` returns the root `Element`, or `None` to draw nothing.
- A reusable part of a HUD is a function, or a method on a game type, that returns an `Element`.
- `child` adds one element. `children` adds any number, so an `Option` adds an element only when it holds one.
- `style` takes over the fields a `StylePatch` sets. Each style field also has a method of its own name, such as `gap` or `background`.
- `TextField` and `ScrollArea` have options of their own. Set those first, then call `build()` to get the element.
- `Element::new(widget)` makes an element from any `UiWidget`, such as the sandbox's bevelled menu button.
- Only text measurement needs the `UiContext` that `build_hud` receives, so other code does not pass it on.
- An imported function is hidden by a local variable of the same name. After `let row = ...`, write `ui::row()`.

Element values live for one frame. A widget's code can be in the project DLL, which the editor unloads on a reload ([Project Assembly](../project/project-assembly.md)), so nothing keeps an `Element` between frames. The layout tree and the paint commands hold no widget.

Favor typed builders over string-heavy CSS configuration. Provide stable IDs where widgets need state across frames.

## Primitive Widgets

- `container`, `text` and `image`.
- `row`, `column` and `stack`.
- `button`.
- `TextField` for single-line text input ([runtime behavior](runtime.md#text-fields)).
- `ScrollArea` for content taller than its panel ([runtime behavior](runtime.md#scroll-areas)).
- `progress_bar` for health, reload, and similar meters.
- `spacer`, `sized_box` and `center`.
- `custom_paint` for backend-neutral custom HUD visuals.

## Layout

Use Flutter-style constraints with flexbox-inspired containers:

- A parent gives child constraints.
- A child returns its desired size.
- The parent assigns final rectangles.

Support padding, margin, gap, min/max constraints, auto/fill/percent sizing, flex grow/shrink/basis, axis alignment, stack anchors, and safe-area insets.

Logical pixel units may exist, but common HUD composition should prefer constraints, fill, percent, flex, anchors, and theme tokens.

## Responsive UI

Fill, percent, flex and min/max sizes follow the view. A HUD that needs a different arrangement reads the size of the viewport `ComponentHud::build_hud` receives:

```rust
let gap = if viewport.width() < 640.0 { 8.0 } else { 20.0 };
```

## Styling

Use a simplified CSS box model without a selector engine. Support display/layout mode, optional positioning, dimensions and constraints, margin, padding, background, border, per-corner radius, opacity, font, text color, and pointer-events behavior.

Use token-first themes for colors, spacing, fonts, radii, and HUD-specific values.

The style fields are declared once, in the `style_fields!` call in `ui/style.rs`: each field's type, its default and how it interpolates. The macro generates `Style`, `StylePatch` with its setters, the same setters on `Element`, and the merge, apply and interpolation code. Numbers and colours blend; enums, lengths and flags keep the old value until the transition ends.

Corner radius is a core style and paint-command feature, not an egui detail. Rounded backgrounds and borders are required. Rectangular child clipping is sufficient for the MVP; rounded child masking is deferred until needed.
