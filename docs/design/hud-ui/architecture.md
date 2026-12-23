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
Widget tree -> Layout tree -> Paint commands -> Backend adapter
```

The core UI layer must not depend on egui, wgpu, or Calyx renderer internals. It produces backend-neutral layout, event, and paint data.

Core concepts:

- `Widget`: composable UI components.
- `ElementId`: stable identity for state, focus, hover, and event routing.
- `LayoutNode`: resolved tree with final screen-space rectangles.
- `PaintCommand`: backend-neutral drawing commands.
- `UiRuntime`: retained frame state, focus and pointer capture ([modules](runtime.md#modules)).
- `UiContext`: frame-local API for building UI and receiving events.
- `UiBackend`: adapter that consumes paint commands.

Use `EguiUiBackend` initially. A future `CalyxUiBackend` can translate the same commands into renderer-native primitives.

## Developer Experience

Gameplay code composes typed primitives and custom widgets:

```rust
hud.root()
    .padding(theme.space.lg)
    .child(
        row()
            .align_items(Align::Center)
            .gap(theme.space.md)
            .child(health_bar(player.health))
            .child(ammo_counter(player.ammo, player.reload))
    );
```

Favor typed builders over string-heavy CSS configuration. Provide stable IDs where widgets need state across frames.

## Primitive Widgets

Start with:

- `Container`, `Text`, and `Image`.
- `Row`, `Column`, and `Stack`.
- `Button` and `IconButton`.
- `TextField` for single-line text input ([runtime behavior](runtime.md#text-fields)).
- `ScrollArea` for content taller than its panel ([runtime behavior](runtime.md#scroll-areas)).
- `ProgressBar` for health, reload, and similar meters.
- `Spacer`, `SizedBox`, `Padding`, and `Center`.
- `CustomPaint` for backend-neutral custom HUD visuals.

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

The style fields are declared once, in the `style_fields!` call in `ui/style.rs`: each field's type, its default and how it interpolates. The macro generates `Style`, `StylePatch` with its setters, and the merge, apply and interpolation code. Numbers and colours blend; enums, lengths and flags keep the old value until the transition ends.

Corner radius is a core style and paint-command feature, not an egui detail. Rounded backgrounds and borders are required. Rectangular child clipping is sufficient for the MVP; rounded child masking is deferred until needed.
