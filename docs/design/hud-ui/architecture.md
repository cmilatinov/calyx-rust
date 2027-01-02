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
- Make themes, styles, and layout data serializable where practical.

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
- `Theme`: a game's [design system](#design-system) as plain data: colors, text styles, sizes and widget looks.
- `UiContext`: what the code that builds the HUD and the layout gets. It has the HUD's theme and scale, and measures text.
- `UiBackend`: adapter that consumes paint commands.
- `UiHost`: runs one UI and paints it with egui ([crates](#crates)).

Use `EguiUiBackend` initially. A future `CalyxUiBackend` can translate the same commands into renderer-native primitives.

## Crates

| Crate | What belongs in it | What does not |
|---|---|---|
| `calyx_ui` | Elements, layout, widgets, themes, styles, the runtime, paint commands, the recording backend, and the interfaces a backend implements: `UiBackend` paints and `TextMeasurer` measures text. The gamepad state the runtime reads (`gamepad.rs`) | egui, wgpu, a window, any other Calyx crate |
| `calyx_ui_egui` | Everything that uses egui or wgpu: `EguiUiBackend`, the fonts, text measuring, egui's pointer and keyboard events, registering textures with the egui renderer, and `UiHost` | Scenes, the asset registry, any other Calyx crate than `calyx_ui` |
| `calyx_scene`, exported by `calyx_engine` | What needs a scene, an asset or a device: `ComponentHud`, `SceneHud`, the texture assets of images (`scene/lifecycle/hud/textures.rs`), reading gamepads and `Input` | Widgets, layout and painting |

`calyx_engine::ui` exports both UI crates, and `calyx_engine::input` the gamepad types. Games and the editor use those names and depend on neither crate.

The backend that paints a text also measures it, so the two cannot differ. `ui_context_painted_by` makes the `UiContext` of an egui pass with the bundled fonts, and `ui_context_with_fonts` one with a project's own, which only the scene's HUD uses. `standalone_ui_context` makes one with the bundled fonts for a UI that nothing paints, such as in a test. `UiContext` has no default, since the library has no fonts.

`UiHost` holds the runtime of one UI. Its owner builds the elements, calls `frame` with them and the input, and then `paint` with a function that gives the texture of each image key, or says that it is still loading. `show_cursor` shows the frame's [mouse cursor](runtime.md#mouse-cursor). `SceneHud` is the owner for a scene's HUD.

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
- `TextField`, `ScrollArea`, `List`, `ListRow`, `Split`, `Slider`, `NumberField`, `VectorField`, `ColorField`, `ColorPicker`, `Combobox`, `OptionList`, `Dialog`, `Popover` and `Menu` have options of their own. Set those first, then call `build()` to get the element.
- `Element::new(widget)` makes an element from any `UiWidget`, such as a gauge a game draws itself.
- Text and buttons are measured by the layout. Code needs the `UiContext` that `build_hud` receives only to read the theme or to measure text itself.
- An imported function is hidden by a local variable of the same name. After `let row = ...`, write `ui::row()`.

Element values live for one frame. A widget's code can be in the project DLL, which the editor replaces on a reload ([Project Assembly](../project/project-assembly.md)), so nothing keeps an `Element` between frames. The layout tree and the paint commands hold no widget.

Favor typed builders over string-heavy CSS configuration. Provide stable IDs where widgets need state across frames.

## Primitive Widgets

- `container`, `text` ([fonts, wrapping and outlines](runtime.md#text)) and `image`.
- `row`, `column` and `stack`.
- `wrapping_row`, `grid` and `auto_grid` ([Wrapping rows and grids](#wrapping-rows-and-grids)).
- `panel`, `button`, `icon_button`, `labeled_icon_button`, `ListRow`, `fitted_text`, `tab_controls` and `tab_content` ([Themed widgets](#themed-widgets)).
- `TextField` for single-line text input ([runtime behavior](runtime.md#text-fields)), with an icon, a label or a button in its box. The playground's Text fields page shows them.
- `ScrollArea` for content taller than its panel ([runtime behavior](runtime.md#scroll-areas)).
- `List` for many rows of one height, or tiles in a grid, of which it builds only those in view ([lists and grids](runtime.md#lists-and-grids)). The playground's Scroll areas page has a list of 10,000 rows, and Lists and tabs a grid.
- `Split` for panes with lines between them that the player drags ([splits](runtime.md#splits)). The playground's Splits and dragging page has them, with [drag and drop](runtime.md#drag-and-drop).
- `checkbox`, `radio_button` and `Slider` for settings ([runtime behavior](runtime.md#checkboxes-radio-buttons-and-sliders)).
- `Dialog` and the `tooltip` of an element ([runtime behavior](runtime.md#dialogs-and-tooltips)).
- `NumberField`, `VectorField`, `ColorField` and `ColorPicker` for values the player drags or types ([runtime behavior](runtime.md#number-vector-and-color-fields)). The playground's Text fields page shows them. `color_swatch` is a small box with a color.
- `Combobox` and `OptionList` for picking one or several of many options, with a search ([comboboxes](runtime.md#comboboxes)). The playground's Controls page shows them.
- `Popover` and `Menu`, which open beside an element or at a point ([popovers](runtime.md#popovers), [menus](runtime.md#menus)). The playground's Menus and popovers page shows them.
- `progress_bar` for health, reload, and similar meters.
- `spacer`, `sized_box` and `center`.
- `custom_paint` for backend-neutral custom HUD visuals. Its function receives the rectangle the element was given, inside its padding, and returns the paint commands.

## Themed widgets

These take their look, padding and gaps from the [theme](#design-system). The [playground](testing.md#playground) is the example to copy. The playground's Controls page shows buttons, options, sliders, text fields and list rows in every state, and Lists and tabs shows the other lists.

### Panels and buttons

```rust
panel().children([
    text("Settings").text_style(theme.text.title),
    labeled_icon_button("icons/save", "Save").id("save").look(theme.buttons.primary),
    icon_button("icons/close").id("close"),
])
```

- A `panel` is a `column` with the fill, border, corners, padding and gap of the theme's panels.
- An icon is a texture asset, named as in `image`. The text color of the button's look tints it in every state, so draw icons in white. Its side is 1.2 times the font size, the height of a line of text.
- An icon stands before its label. In a button wider than both, it stays at the left and `text_anchor` places the label in the rest.
- A button takes clicks once it has an id. With `disabled(true)` it takes no clicks or focus.

### List rows

```rust
ListRow::new(text(&server.name))
    .leading(image("icons/server").width(UiLength::Px(24.0)).height(UiLength::Px(24.0)))
    .trailing(button("Join").id("join").stop_going_up(PointerEventKind::Click))
    .build()
    .id("server")
    .width(UiLength::Fill)
    .selected(chosen)
```

- The main content takes the space between the leading and the trailing content. The row fits its content unless it has a width.
- The row takes clicks once it has an id, and `list_row` is its look in each state. Text and icons in it keep their own colors in every state.
- A button in the row reports its own clicks. [Reading pointer events](runtime.md#reading-pointer-events) says when it needs `stop_going_up`.

### Fitted text

`fitted_text(&player.name, 11.0)` is one line of text. When its element is too narrow, its font gets smaller, down to the size given, 11 here. If it is still too wide, it ends in an ellipsis. It keeps the height of its full size, so the rows of a list stay equally high.

Text that fits is measured once in a layout, as any text is. With a pixel width or a maximum width of its own it is measured twice. Text that has to shrink takes one to four more, as it measures each size it tries.

### Tabs

The controls and the content are separate elements. Each gets the id of the selected tab from the game, so they can be anywhere in the HUD, and either works without the other:

```rust
const TABS: [(&str, &str); 2] = [("tab-video", "Video"), ("tab-audio", "Audio")];

// build_hud
tab_controls(theme, self.tab, TABS)
tab_content(self.tab, [("tab-video", video_page()), ("tab-audio", audio_page())])

// update
for (id, _) in TABS {
    if input.hud_clicked(id) {
        self.tab = id;
    }
}
```

The controls are choice buttons. The content is only the selected tab's, so a scroll area or a text field in another tab leaves the tree and starts over when its tab comes back.

## Layout

`layout_tree` in `calyx_ui/src/layout.rs` makes two passes:

1. **Measure**, from the leaves up. Each element's style is resolved once, and its fitting size is worked out from its own content, its children, its padding and its limits.
2. **Place**, from the root down. Each parent turns its children's lengths into rectangles inside its own.

[Fitted text](#fitted-text), wrapped text, a wrapping row and an `auto_grid` need a step in between, as their height or font size depends on their width. Measuring breaks the last three into lines at the most width there can be. Beside a sibling they get less, need more lines and are higher than measured. So before placing, `fit_height` works out the final widths from the root down and the heights that fit them from the leaves up. It visits only elements that wrap or shrink their text, or hold one that does. It measures a text again only when the text got narrower than it measured.

`UiRuntime::frame` lays the tree out and applies the input to that layout. It lays the tree out a second time only when the input or a [transition](runtime.md#transitions) changed something the layout reads, such as which element is hovered, so that the change is painted in the same frame. `InteractionState::lays_out_like` compares the two states field by field. A transition that changes only colors and other paint puts them into the first layout. [Animations](runtime.md#animations) of elements that enter, leave or move only change the paint commands.

### Sizes

An element without a width or height fits its content, whatever container it is and whatever its parent. Filling is always written down:

```rust
column()                                     // as wide as its widest child
    .max_height(UiLength::Px(400.0))         // and no higher than this
    .padding(EdgeInsets::all(16.0))
    .child(text("Players"))
    .child(ScrollArea::new("players").build().height(UiLength::Fill).children(rows))
```

- `Auto`, the default, fits the content. Text and buttons are measured with the font that paints them, at the display's pixel density.
- `Px` is a size in points, padding included. In a theme that [scales with the view](#scale) it is in units of the HUD.
- `Percent` is a part of the parent's content size.
- `Fill` is the parent's content size. Along a row or a column, children that fill share what the others leave, in proportion to `flex_grow`.
- `align_items(AlignItems::Stretch)` on a row or a column fills its cross axis with every child that has no size there. The default is `Start`.
- `min_` and `max_` sizes limit all of these. The maximum wins. What a limit keeps a child from taking goes to the other children.
- Inside a parent that fits its content, a `Percent` or `Fill` child counts at its own fitting size. The parent takes its size from that, and the child then takes its part of the result. So a bar with `width(Fill)` in a fitting column is as wide as the widest child.
- Children of a row or column that need more than there is shrink, down to their minimum sizes. `flex_shrink(0.0)` keeps a child whole.
- A `center` fits its child too, so give it the size to center in.

### Anchors

A child of a `stack` or a `container` lies at its `anchor`: a corner, the middle of an edge, or the center. The default is the top left corner. `offset` then moves it, right and down when positive:

```rust
stack().width(UiLength::Fill).height(UiLength::Fill).children([
    minimap().anchor(Anchor::BottomRight).offset(UiPoint::new(-16.0, -16.0)),
    clock().anchor(Anchor::TopCenter).offset(UiPoint::new(0.0, 12.0)),
])
```

- The same point of the child, with its margin, lies at the anchor. A child at `BottomRight` ends in the corner.
- Later children paint over earlier ones.
- A stack that fits its content leaves offsets out of its size.
- Rows and columns ignore the anchor and the offset of a child. A `center` always centers, and adds the offset.

### Wrapping rows and grids

```rust
// Tags, on as many lines as they need.
wrapping_row().gap(8.0).line_gap(6.0).children(tags)

// A place, a name that takes the rest and points at the right.
grid([UiLength::Px(24.0), UiLength::Fill, UiLength::Auto])
    .width(UiLength::Fill)
    .gap(12.0)
    .children(players.iter().flat_map(|player| [
        text(&player.place),
        text(&player.name),
        text(&player.points).anchor(Anchor::TopRight),
    ]))
```

- `gap` lies between the children of a line and between columns. `line_gap` lies between lines and between rows. It is zero unless set.
- Each line of a wrapping row is laid out as a row as high as its highest child, so `justify_content`, `align_items` and `Fill` work within the line. A child that fills needs the width of its content to stay on a line. A percentage is of the whole row.
- A `grid` gets one width per column. `Px` and `Percent` columns are fixed, an `Auto` column fits its widest cell, and `Fill` columns share what is left in equal parts. The children fill the grid row by row, and a row is as high as its highest cell.
- `auto_grid(min_width)` makes equal columns, as many as fit at that width or more. It never makes more columns than it has children, so a few cards fill the whole width.
- A child lies in its cell as in a stack: it fits its content, `Fill` fills the cell, and `anchor` places it. Cells do not span columns or rows.

### Content that does not fit

- A child of a stack or a grid cell is cut down to the size of the stack or cell. Only its offset can move it out.
- A child wider than its wrapping row gets a line of its own and shrinks to the row, as in a `row`. With `flex_shrink(0.0)` or a minimum width it sticks out at the right.
- In a grid that is too narrow, `Fill` columns get what is left, down to nothing. Then `Auto` columns shrink in proportion to their widths. Fixed columns keep their width and stick out at the right. An `auto_grid` narrower than its minimum width has one column of its own width.
- Lines and rows never shrink in height. When the element is too low for them, they stick out at the bottom. Put it in a `ScrollArea` to scroll them.
- What sticks out is painted, unless `clip(true)` is set on the parent, but takes no pointer input.

### Widgets of a game

A widget reports the size of its own content through `UiWidget::content_size`, without padding and children. The default is zero. An element with `text_wrap` set is asked again when it ends up narrower than its first answer.

Support padding, margin, gap, min/max constraints, auto/fill/percent sizing, flex grow/shrink/basis, axis alignment, stack anchors, and safe-area insets.

Logical pixel units may exist, but common HUD composition should prefer constraints, fill, percent, flex, anchors, and theme tokens.

### Our own layout, not taffy

A trial of the `taffy` 0.17 crate laid out a fitting panel with measured text, a scroll area in a panel with a maximum height, and elements anchored in a stack. We kept our own layout:

- Translating a part of our styles to taffy's and its result back took 144 lines. Margins, minimum sizes, alignment along a row and the interaction state were still missing. All of our layout was 376 lines.
- `Fill` has no counterpart. Its translation depends on the parent and the axis. With a flex basis of zero, a filling scroll area in a fitting panel got no height. With the content as its basis, it squeezed the panel's title.
- A tree of about 500 elements took 300 to 400 microseconds, with the taffy tree built every frame and a stand-in for text measurement. Ours takes about 100 with real measurement.
- Taffy would have brought wrapping rows and a grid. Ours are `calyx_ui/src/layout/wrapping_row.rs` and `calyx_ui/src/layout/grid.rs`.

## Responsive UI

Fill, percent, flex and min/max sizes follow the view. Wrapping rows and `auto_grid` also change the arrangement. These cards lie side by side in a wide view and under each other in a narrow one:

```rust
auto_grid(300.0).width(UiLength::Fill).gap(16.0).line_gap(16.0).children(cards)
```

A theme can also [scale the whole HUD](#scale) with the view.

There are no style overrides per screen size. A HUD that needs another arrangement still reads the size of the viewport `ComponentHud::build_hud` receives:

```rust
let gap = if viewport.width() < 640.0 { 8.0 } else { 20.0 };
```

## Design system

A game defines its look once, in a `Theme`, and every widget follows it. The code is `calyx_ui/src/theme.rs`. A theme holds:

- `colors`: a `ColorRole` for each use, which is a fill and the color of the text on it. The roles are `surface`, `muted`, `field`, `primary`, `secondary` and `destructive`. `border` and `ring` are single colors.
- `text`: a `TextStyle` (font, size and color) for `display`, `title`, `body`, `label` and `caption`.
- `spacing`, `corners` and `borders`: the sizes.
- `buttons`, `text_field`, `list_row`, `option`, `toggle`, `slider` and `split_line`: how each widget looks in each state, and the [transition](runtime.md#transitions) between them.
- `scroll_bar`: the width and color of the bar of a scroll area.
- `dialog`, `popover` and `tooltip`: the fill and border of the three panels. A menu has the look of `popover`. `dialog_dim` is the color laid over the view under a dialog.
- `axes`: the colors of the letters X, Y, Z and W in a `VectorField`.
- `option_gap`: the space between two rows of an `OptionList`.
- `selection`: the fill behind selected text, half as strong as `primary` unless the game changes it.
- `scale`: how large the HUD is in views of different sizes.

### Defining one

`Theme::new` takes the colors and makes the text styles and the looks from them. Change what should differ, and return the theme from the component's `theme` hook:

```rust
const GOLD: ColorRole = ColorRole::new(UiColor::rgba(240, 190, 72, 255), UiColor::rgba(24, 20, 8, 255));

fn game_theme() -> Theme {
    let mut theme = Theme::new(ColorRoles { primary: GOLD, ..Default::default() })
        .scaled_to(UiSize::new(1920.0, 1080.0), 0.6);
    theme.text.title.size = 28.0;
    theme.corners.sm = 10.0;
    // One state of one look.
    theme.buttons.primary.hovered.border = UiColor::WHITE;
    theme
}

impl ComponentHud for ComponentMenu {
    fn theme(_this: HookTarget<Self>, _ctx: ComponentReadContext) -> Theme {
        game_theme()
    }

    fn build_hud(_this: HookTarget<Self>, _ctx: ComponentReadContext, ui: &UiContext, _viewport: UiRect) -> Option<Element> {
        let theme = ui.theme();
        Some(column().gap(theme.spacing.lg).children([
            text("Settings").text_style(theme.text.title),
            text("Changes apply at once."),
            button("Save").id("save").look(theme.buttons.primary),
            button("Back").id("back"),
        ]))
    }
}
```

- A text that sets nothing has the `body` style. A button uses the font and size of `label`, and a text field those of `body`.
- Change colors in the `ColorRoles` given to `Theme::new`. A color changed in the finished theme changes no text style or look, only panels and the focus ring. Sizes can be changed at any time.
- The theme applies to that component's HUD alone, so two components can have different themes. A component without the hook has `Theme::default()`.
- A theme holds values only. The engine copies it for one frame, so nothing points into the project's library after a [reload](../project/project-assembly.md).

### Looks

A `WidgetLook` has a `StateLook` (background, text and border color) for `resting`, `hovered`, `pressed`, `focused`, `selected` and `disabled`. Its `transition` says how the widget changes between them, at once by default. `Theme::eased` sets the same one in every look.

| Look | Use |
|---|---|
| `buttons.primary` | The main action of a screen |
| `buttons.secondary` | An action that stands back, a `Combobox`, a `ColorField`, and every button without a look of its own |
| `buttons.destructive` | An action that declines or deletes something. It is quiet until the player points at it |
| `buttons.choice` | One of several options, with `.selected(true)` on the chosen one |
| `text_field` | A `TextField` or a `NumberField` |
| `list_row` | A `ListRow` or an item of a `Menu`, which have no fill or border while they rest |
| `option` | A row of an `OptionList`. The marked one has the `hovered` look and the chosen ones the `selected` look, which has some of the primary color in it |
| `toggle` | A `checkbox` or a `radio_button`. The background and border are those of the box, the mark has the color of the border, and the text is the label. One that is on has the `selected` look |
| `slider` | A `Slider`. The background and border are those of the track. The text color fills the thumb and the track before it |
| `split_line` | The lines of a `Split`, in the color of the background |

- `look` colors one element. It works on any element, such as a row the player can click.
- `selected(true)` and `disabled(true)` put an element in those states. A disabled element takes no press, click or focus, and keeps them from what is behind it.
- Disabled goes before pressed, then selected, focused, hovered and resting.
- Borders are `borders.thin` wide, and `borders.thick` on a selected element.
- A background, text color or border set on the element itself wins over its look in every state. `hover_style`, `focus_style` and `pressed_style` go over both.
- Keyboard focus also draws a ring around the element, in `colors.ring` and `borders.thick` wide. A text field without a border of its own has none, as its look shows focus. A number field has the ring when the `focused` look of `text_field` is the same as the `resting` one.

### Roles of a game's own

A game's own colors, text styles and looks are constants, used in the same way as the theme's:

```rust
const TREASURE: ColorRole = ColorRole::new(PURPLE, UiColor::WHITE);
const SCORE: TextStyle = TextStyle::new(UiFont::Bold, 40.0, UiColor::WHITE);

text("7").text_style(SCORE)
button("Open").id("open").look(theme.colors.filled(TREASURE))
```

`ColorRoles::filled` makes a look from any color role. A look can also be written out state by state.

### Scale

`scaled_to(reference, min)` makes a HUD as large as written in a view of `reference` size. In another view it is larger or smaller by whichever of the width and height leaves less room, but never below `min` times its size. Without it the HUD keeps its size in every view.

Everything a HUD is built from is in its own units: the viewport `build_hud` gets, sizes, font sizes, measured text and the rectangle of custom painting. `UiContext::scale` is the number of points a unit takes. The engine converts the pointer, the wheel and the paint commands. Text is laid out at the size it is painted, so it stays sharp.

A small minimum keeps the whole HUD in view and makes its text small. A large one keeps text readable, so the HUD needs a layout that fits in fewer units.

The playground's Themes page previews one screen in three themes, and resizes its window.

## Styling

Use a simplified CSS box model without a selector engine. Support display/layout mode, optional positioning, dimensions and constraints, margin, padding, background, border, per-corner radius, opacity, font, text color, and pointer-events behavior.

Colors, text styles and sizes that repeat belong in the [theme](#design-system).

The style fields are declared once, in the `style_fields!` call in `calyx_ui/src/style.rs`: each field's type, its default and how it interpolates. The macro generates `Style`, `StylePatch` with its setters, the same setters on `Element`, and the merge, apply and interpolation code. [What blends](runtime.md#what-blends) lists what happens to each kind of value in a transition.

Corner radius is a core style and paint-command feature, not an egui detail. Rounded backgrounds and borders are required. Rectangular child clipping is sufficient for the MVP; rounded child masking is deferred until needed.
