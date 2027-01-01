# HUD / Runtime UI Behavior

See [HUD / Runtime UI Architecture](architecture.md) for layout and styling requirements.

## Modules

`UiRuntime::frame` in `calyx_ui/src/runtime.rs` is the sequence of a
frame's steps. Each concern has its own module under `runtime/` there:

- `pointer.rs`: hover, presses, drags and clicks, the dispatch of their
  events, and the mouse cursor.
- `focus.rs`: keyboard focus, the keys that move it, and which element gets a
  key.
- `gamepad.rs`: what the D-pad, the left stick, A and B do, and how a held
  direction repeats.
- `focus_stops.rs`: the elements focus can move to, the nearest one in a
  direction, and the scrolling that shows it.
- `text_editing.rs`: the edits to the focused text field, and undoing them.
- `scrolling.rs`: the wheel and the scrollbars.
- `dialogs.rs`: which dialog or popover is in front, the requests to close it, and
  the focus it gives back.
- `menus.rs`: the open submenus, and the keys and the pointer in a menu.
- `tooltips.rs`: how long the pointer has been on an element with a tooltip.
- `lists.rs`: the rows each list needs, and building the UI again for them.
- `splits.rs`: the line of a split the pointer drags.
- `drag_drop.rs`: the element dragged onto another one, and its picture.
- `options.rs`: the option list in front, its search text and its marked option.
- `sliders.rs`: the slider the pointer drags, and the step a key moves one.
- `numbers.rs`: the number field the pointer drags, and the steps that the arrow keys and
  the right stick of a gamepad change one by.
- `colors.rs`: what the pointer and the arrows change in a color picker.
- `transitions.rs`: the styles on their way to another one.
- `motions.rs`: the elements that enter, leave and slide.

## Interaction

Required pointer events:

- `PointerEnter`, `PointerLeave`, and `PointerMove`.
- `PointerDown`, `PointerUp`, and `Click`.
- `DragStart`, `Drag`, and `DragEnd`.
- `RightClick`.

Dispatch rules:

1. Hit-test the layout tree front to back.
2. Skip nodes with `pointer_events: None`.
3. Pick the deepest eligible target.
4. Dispatch capture from root to target.
5. Dispatch to the target.
6. Bubble from target to root.

An element can stop an event on its way down or up ([Reading pointer events](#reading-pointer-events)). Hover, pressed, focused, and disabled states are first-class style inputs.

Non-interactive HUD overlays must allow gameplay input through. Interactive panels consume pointer input only when intended.

## Click handling

A HUD button is any element with an `ElementId` whose `pointer_events` is
`Auto`. `UiRuntime::frame` reports a click when the primary button goes down
and comes back up over the same element. It hit-tests the layout of that
frame, so the element's hover and pressed styles decide where it can be
clicked.

A component builds its buttons in `ComponentHud::build_hud` and reads clicks
in `ComponentUpdate::update`:

```rust
// build_hud
button("PLAY").id("menu-play")

// update
if input.hud_clicked("menu-play") { /* ... */ }
```

The HUD build hook only reads the scene, so clicks reach the next update
through the input:

1. The host paints the scene's HUD after the scene update. `SceneHud::paint`
   returns the frame's `HudEvents`: the ids clicked, the pointer events, the
   text fields edited or submitted, the sliders moved, the element holding focus, and which keys the HUD used.
2. The host stores them with `InputState::set_hud_events`.
3. The next `Input::from_ctx` takes them, so the next update sees each click
   once through `Input::hud_clicked` and each pointer event once through
   `Input::hud_pointer_events`. Input that is inactive, such as an
   unfocused Game panel, drops them.

The player, the editor's Game panel and `HeadlessSceneRunner` all follow these
steps. In the player and the runner the click acts in the frame after the
release. The editor paints its panels before it updates the game, so there the
click acts in the frame of the release.

Element ids are shared by every HUD component in the scene, so give each
button an id that no other component uses.

## Reading pointer events

`Input::hud_pointer_events(id)` gives an update every pointer event that
reached the element `id`, in order. Each is a `UiEventRecord` with its `kind`,
its `phase` and its `target`, the element it started on:

- `Capture`: the event is on its way down to an element inside `id`.
- `Target`: it started on `id`.
- `Bubble`: it is on its way back up from an element inside `id`.

Only elements with an id get events. The element a press started on gets the
drag events, the release and the click. It gets them also when the pointer has
left it, except for the click. Enter and leave events do not travel. Every
element the pointer enters or leaves gets its own, in the `Target` phase, so a
row is not left while the pointer moves onto a button inside it.

An event passes through every element unless one stops it:

- `.stop_going_up(kind)` keeps it from the elements around this one, whether it
  started on this element or on one inside it. Those elements still see it in
  the `Capture` phase.
- `.stop_going_down(kind)` keeps it from the elements inside this one.

Stopping an event changes only who reads it. The element pressed still gets its
pressed style and keyboard focus.

A row that can be clicked and holds a button:

```rust
// build_hud
row().id("server").children([
    text(&server.name),
    button("Join").id("join").stop_going_up(PointerEventKind::Click),
])

// update
if input.hud_clicked("join") { /* join the server */ }
let row_clicked = input.hud_pointer_events("server").any(|event| {
    event.kind == PointerEventKind::Click && event.phase != EventPhase::Capture
});
```

Leave out the `Capture` phase, as here, to act on a click only once and only
when nothing inside stopped it. Without `stop_going_up`, a click on Join also
sets `row_clicked`.

`Input::hud_clicked(id)` reports only clicks that started on `id`, not those
from elements inside it. It reports none that an element around `id` stopped on
the way down. Enter and Space, and A on a gamepad, on a visibly focused element send the same `Click`
event along the same path as the pointer.

### Right clicks

`Input::hud_right_clicked(id)` or `UiFrame::right_clicked(id)` gives the point of
the view where a right click on the element `id` landed. It is `None` in every
other frame. The button has to go down and come up over the same element, as for a
click. A disabled element reports none.

The elements around it get a `PointerEventKind::RightClick` along the same path as
a `Click`. `Input::pointer_pos` then has the place.

A right click changes nothing else. It moves no focus, presses no element, and the
game's own bindings on the right button still act.

### Double clicks and the place of the pointer

`UiFrame::double_clicked(id)` is true in the frame of the click on the element `id`
that ends a double-click. That click also counts as a `clicked`.

`UiFrame::pointer` is the point of the view the pointer is at, or `None` when there is
none. An element that paints itself, such as a graph, compares it with its rectangle
in `UiFrame::layout`.

## Mouse cursor

A `UiCursor` says which mouse cursor shows over an element: `Arrow`, `Hand`,
`Text`, `ResizeHorizontal`, `ResizeVertical`, `Grab`, `Grabbing` or
`NotAllowed`. Widgets have one without the game's help:

| Element with an id | Cursor |
|---|---|
| `button`, `icon_button`, `labeled_icon_button`, tab controls, `checkbox`, `radio_button`, `ListRow`, `MenuItem`, `Slider`, `Combobox`, an option of an `OptionList`, `ColorField`, the area and the bars of a `ColorPicker` | `Hand` |
| `TextField` | `Text` |
| The line of a `Split` | `ResizeHorizontal` or `ResizeVertical` |
| `NumberField` | `ResizeHorizontal`, and `Text` while its text is edited |
| Any other element, and a disabled one | None |

`Element::cursor` sets another, also on a disabled element. A drag handle that
closes its hand while it is held:

```rust
image("card").id("card").cursor(if self.dragging {
    UiCursor::Grabbing
} else {
    UiCursor::Grab
})
```

- The innermost element under the pointer that has a cursor decides. It is found
  with the hit test of the clicks, so a dialog or an element in front hides the
  cursor of what it covers.
- A disabled element without a cursor hides the cursors of the elements around
  it, as a press on it does not reach them.
- The element that holds the pointer keeps its cursor until the button comes up,
  wherever the pointer goes. The game can change that cursor meanwhile.

`UiFrame::cursor` reports the cursor, and `SceneHud::cursor` the one of a scene's
HUD. It is `None` where no element has one, such as over the world, and the HUD
then leaves the cursor alone. The host shows it with `UiHost::show_cursor`, after
the frame:

- The player calls it after it paints the HUD.
- The Game panel calls it only while the pointer is on the game view, or holds a
  press that began there. The HUD also gets the pointer over other panels.
- A host that hides the mouse sets `egui::CursorIcon::None` before that call in
  each pass, and `show_cursor` keeps it hidden. A mouse hidden only with
  `ViewportCommand::CursorVisible(false)` comes back when the cursor changes, as
  egui shows the mouse with each new cursor.
- A game that looks around with the mouse calls `InputState::capture_mouse` on
  every update. The host then hides the cursor and locks it in place with
  `InputState::apply_mouse_capture`, and `Input::pointer_motion` goes on. On X11,
  which cannot lock it, the mouse stays inside the window instead. The mouse
  is free again after a frame without the call, on pause, while a scene loads, when
  the window loses focus, and when Escape takes the input from the Game panel.

When the window loses the focus, the system releases the keys. The host releases the mouse
buttons (`release_buttons_without_focus`), as the window may never hear of a button that is
released over another one. When it does, that second release is dropped.
`UiInput::pointer_cancelled` tells the HUD, which then lets go of everything the pointer
holds: a pressed element is not clicked, and a drag ends as `DragPhase::Cancelled`.

## Keyboard focus

`UiInput::keyboard` carries the frame's key presses (`UiKey`, repeats
included except of Enter, Space and Escape), typed or pasted text, and the copy,
cut, select-all, undo and redo shortcuts, in order. The host builds it with
`SceneHud::input`, which adds the egui pass's keyboard events to
`SceneHud::pointer_input`. Of the other key presses with Ctrl or Cmd held, only
those that move or delete [by words](#words-and-undo) are in it. Alt+Tab is left
out. A host gets all of it from `InputState::hud_input`, which adds the
[gamepad](#gamepad) and what the game's side says about focus. The editor's Game
panel leaves the keys and the gamepad out while the game does not hold input
focus.

An element can hold focus when it takes clicks: it has an id, its
`pointer_events` is `Auto`, and a click at its center reaches it or an element
inside it. That leaves out empty and clipped elements and those a modal dialog
covers. An element that a [scroll area](#scroll-areas) hides can take focus too, and is
then scrolled into view. An element that stops taking clicks, is scrolled out of
view or leaves the tree loses focus.
The runtime hands keyboard events only to the focused element, as
`ElementResponse::keyboard`, and marks it `focused`.

Focus moves in four ways:

- **Pointer.** A primary press on an element focuses it, and a press anywhere
  else, including outside the HUD, clears focus.
- **Tab** moves to the next tab stop in tree order and **Shift+Tab** to the
  previous one, wrapping around. With nothing focused they start at the first
  and the last. Every element that can hold focus is a tab stop unless it was
  built with `.tab_stop(false)`; use that for a panel that takes clicks
  only to keep them off the game.
- **A direction on a gamepad** moves to the [nearest](#gamepad) tab stop that way.
- **Game code** calls `resources.input.focus_hud(id)` or
  `resources.input.clear_hud_focus()` in an update. The next HUD frame applies
  it, also when the element first appears in that frame, and after that
  frame's pointer press. A call that moves focus drops the frame's keyboard
  events and gamepad presses, so the key that opened a chat is neither typed into it nor submits
  it. `Input::hud_focused(id)` reads who holds focus.

```rust
// update
if input.action("open_chat").just_pressed() {
    chat.open = true;
    resources.input.focus_hud("chat");
}
```

### Visible focus and the focus keys

Focus shows on a text field, and on any other element when Tab, a gamepad or game
code moved it there. A press on a button gives it focus that does not show: it is
where Tab starts from and nothing more, so a player who clicks a button and
then presses Space jumps instead of clicking it again.

While focus shows on an element that is no text field:

- Enter and Space click it, reported exactly as a pointer click
  (`Input::hud_clicked`).
- Escape releases focus, unless it asks a [dialog](#dialogs-and-tooltips) to
  close.
- `UiFrame::captured_focus_keys` is set, and the next update's actions and axes
  ignore bindings on Tab, Enter, Space and Escape without Ctrl or Cmd. Every
  other binding still acts.
- On a slider, Left and Right move it. `UiFrame::captured_slider_keys` is set,
  and bindings on those two keys are ignored in the same way.
- The HUD also takes the [gamepad](#gamepad).

Visible focus gives a widget the focused [look](architecture.md#looks) of its
theme and draws a ring just outside the element. The ring lies over the HUD, under
an open dialog that does not hold the element, so no neighbour covers it. A parent
that clips cuts the ring only on the sides where it cuts the element itself, and at
the edge of the view the ring moves in. Its width and its distance from the element
are whole pixels, so the distance is the same on every side at any scale. A
rounded corner of the ring has the radius of that corner of the element plus the
distance, and a square one stays square. The ring goes along with an element that
enters or slides, inside what clips the element. An
element with a `focus_style` gets that patch instead, applied over its hover
style and under its pressed style; an empty patch draws nothing, for a widget
that reads `LayoutNode::focus_visible` in `UiWidget::paint`. The look
of a text field marks focus with its border in place of the ring, unless the
field has a `border` of its own.

### Games that bind Tab

A HUD does not take Tab from a game that uses it. When the action map binds
Tab in any action or axis, with or without modifiers other than Ctrl and Cmd,
Tab moves focus only while an element visibly holds it, a text field included,
or a [dialog](#dialogs-and-tooltips) is open.
The rest of the time, Tab is the game's. Such a game starts keyboard use of a
menu with `focus_hud` on its first button; from there Tab, Enter and Space work,
and Escape or `clear_hud_focus` gives Tab back. A game that does not bind Tab
has nothing to set up.

### Gamepad

`UiInput::gamepad` carries the state of the gamepad in this frame and the last.
The runtime acts on it like this:

| Input | Effect |
|---|---|
| D-pad or left stick | Moves focus to the nearest tab stop in that direction. With nothing focused it goes to the first one in tree order. |
| Left and right on a focused slider | Moves the slider one step. A new press at the end of its range moves focus to what lies beside it. |
| A | Clicks the focused element. |
| B | Asks the [dialog](#dialogs-and-tooltips) in front to close. Without one that can be closed it releases focus. |

A direction acts at once, again after 0.4 seconds, and then every 0.1 seconds
while it is held. The stick points in a direction from half of its travel, and
until it is back within 0.3 of its center. On a diagonal it keeps the direction it
had until it points clearly another way. Up and down leave a slider, and every
direction leaves a text field.

The nearest tab stop is found with these rules, in the points of the view:

- It has to start where the focused element ends, or lie over it with its middle
  further that way.
- The distance is the gap between the two in that direction. A gap to the side
  counts twice. Of two at the same distance, the one whose middle is less far to
  the side wins.
- Left and right skip what lies as far to the side as ahead or farther, such as a
  button in a distant line. Up and down reach everything that way.
- An element around the focused one, such as a row around its button, comes last.
  Left and right go into a focused element also when what it holds lies in its
  middle.
- Up and down stay in the scroll area until nothing in it is left that way. From
  outside an area, what it hides counts as at its edge, plus how far it has to
  scroll.
- With nothing that way, focus stays where it is.

When focus shows or a dialog is open, the next update's actions and axes read the
D-pad, the left stick, A and B as at rest. Other buttons and the right stick still
act, except that a [number field](#number-vector-and-color-fields) with focus takes the
right stick and the right trigger. What the player holds when that ends stays
hidden from the game until they let go of it, so the A that starts a match does
not also fire. In the other direction, a direction held for the game before focus
showed or a dialog opened does nothing in the HUD until the player presses it again.

At other times the inputs are the game's, except that a D-pad or a left stick the
game does not bind moves focus. As with [Tab](#games-that-bind-tab), a game that
binds it starts gamepad use of a menu with `focus_hud`. Binding one button of the
D-pad keeps all four. Bindings on A and B always act then.

### Egui's own focus

Egui also moves its widget focus on Tab, the arrow keys and Escape. In the
standalone player the game view is the only widget, so this changes nothing.
The editor's Game panel locks egui's focus to the game view while the game
holds input focus, so Tab and the arrows do not move to another panel. Egui
does not remove those key presses from the input either way.

## Text fields

A text field is a `TextField` widget, built with the value the game holds:

```rust
// build_hud
TextField::new("host-address", &host.address)
    .placeholder("host:port")
    .max_chars(64)
    .build()
    .width(UiLength::Px(320.0))

// update
if let Some(address) = input.hud_text("host-address") {
    host.address = address.to_owned();
}
if let Some(address) = input.hud_submitted("host-address") { /* connect */ }
```

When the field gets focus, the runtime copies the value it was built
with and edits that copy with the keyboard: typed or pasted text replaces the
selection or inserts at the caret (control characters are dropped, and
`max_chars` caps the length), Backspace and Delete remove the selection, or
the character before and after the caret, Left, Right, Home and End move the
caret. Ctrl acts [on words](#words-and-undo). Enter submits and Escape cancels focus; both end the
frame's edits. A field built with `keep_focus_on_submit()` keeps focus when
Enter submits it, and in the next frame starts over from the value the game
builds it with, so a chat that clears its stored draft on a submit clears the
field. While the field is focused the runtime's copy is what it shows,
whatever value the game builds it with. Once it loses focus it shows the
game's value again, so a game that wants to keep the edit stores what
`hud_text` reports.

### Parts in the box of a field

A field takes an element before its text and one after it:

```rust
TextField::new("search", &self.search)
    .placeholder("Search")
    .leading(image("icons/search").width(UiLength::Px(16.0)).height(UiLength::Px(16.0)))
    .trailing(icon_button("icons/close").id("search-clear"))
    .build()

TextField::new("position-x", &self.x).leading(text("X").text_color(RED)).build()
```

- The field is one control with one box. The focus mark goes around the box.
- A press anywhere in the box edits the text. A press left of the text puts the
  caret at its start, and one right of it at its end.
- A part that takes clicks of its own, such as a button with an id, keeps its
  presses. A press on it takes focus from the text, as on any other button. A clear
  button sets the game's value, and the game can call `focus_hud` to go on typing.
- The text takes the width the parts leave, and scrolls in there. The theme's
  `spacing.md` is between them, unless the field sets a `gap`.
- A part with a height makes the field at least that high.

### Words and undo

Ctrl with Left and Right moves the caret by a word, and with Shift also selects.
Ctrl+Backspace and Ctrl+Delete delete from the caret to the start of the word or to
the next one. A word is letters, digits and `_`, or a run of punctuation. The spaces
after a word go with it.

Ctrl+Z undoes and Ctrl+Y or Ctrl+Shift+Z redoes:

- Typed text comes back a word at a time. A run of Backspace or of Delete is one
  step, and so is a paste or a cut. The caret and the selection come back too.
- The runtime keeps the last 100 steps of the focused field. They are gone when the
  field loses focus or starts over after a submit.
- `Input::hud_text` reports the value after an undo as after any other edit.
- While a field has focus these shortcuts are its own, also with nothing to undo.
  `UiFrame::captured_undo` says so, and `UiHost::paint` takes them out of egui's
  input. Undo in the editor therefore does not change the scene while the player
  types in the Game panel. A host that paints a frame in another way does the same.

### Selection and the clipboard

Only text in a text field can be selected. The runtime keeps the caret and the
selection of the focused field, and drops both when the field loses focus. Both
are positions in that copy of the value, so a value the game changes meanwhile
does not move them.

- A press puts the caret between the characters it lands on, and dragging from
  there selects up to the pointer, also outside the field. The selection grows
  when the pointer moves, so holding it still beyond the edge does not scroll
  on.
- A double-click selects the word under the pointer: letters, digits and `_`.
  Between words it selects the spaces or the punctuation there. It acts when
  the button comes up the second time.
- Shift with Left, Right, Home and End moves the caret and leaves the other end
  of the selection where it is. Ctrl+A selects everything. Left and Right
  without Shift end a selection at its left or right side.
- Copy and cut do nothing while nothing is selected.

Egui reports copy, cut and paste as `Event::Copy`, `Event::Cut` and
`Event::Paste` in place of the key presses. `egui_keyboard_events` turns them,
and Ctrl+A, into `UiKeyboardEvent`s, which reach a field as its keys do.
`UiFrame::copied_text` is what a frame copied or cut. `SceneHud::paint` hands it
to the egui context it paints with, and eframe writes it to the system
clipboard, so the player and the editor's Game panel need nothing of their own.
`UiHost::paint` does this for every UI. A host that calls `UiRuntime::frame`
itself passes `copied_text` to `egui::Context::copy_text`. It also sets
`UiInput::double_clicked`.

### What a frame reports

The frame reports the field through its response and `HudEvents`:

- `UiFrame::text(id)` and `Input::hud_text(id)`: the copy after the frame's
  edits, while the field is focused and on the frame it loses focus, `None`
  otherwise. `ElementResponse::changed` says whether the frame changed it.
- `UiFrame::submitted(id)` and `Input::hud_submitted(id)`: Enter submitted the
  field this frame, with that value.
- `UiFrame::captured_keyboard` and `Input::hud_keyboard_captured`: a text
  field held focus at the start or the end of the frame, a part of a color picker
  visibly did, or a menu or an option list was open. The next update's
  actions and axes then ignore their keyboard bindings (keys, modified keys
  and modifiers), so letters typed into a field, and the Enter or Escape that
  leaves it, do not also drive the game. Pointer bindings still act. In the
  editor the Escape that leaves a field or a visibly focused button does not also release the Game panel's
  input grab.

`TextFieldWidget::paint` emits `PaintCommand::TextField` with the shown text
(the placeholder, dimmed, while the value is empty), the selection and the caret
position in characters while focused. The runtime measures the text with the `UiContext` passed to
`UiRuntime::frame` to find the character under the pointer and to scroll the
text only as far as the caret needs. The backend lays out the same text, fills
the selection behind it in the theme's `selection` color, and draws the caret as
a thin bar. The field clips its
text to the space between its parts. There is no multi-line editing.

A widget whose painting depends on more than its resolved style reads `LayoutNode::hovered`,
`LayoutNode::pressed` and `LayoutNode::focus_visible` in `UiWidget::paint`.

## Checkboxes, radio buttons and sliders

The game holds each value and passes it in every frame. A control never changes
its own value. It shows a new one once the game passes it:

```rust
// build_hud
checkbox("V-sync", self.vsync).id("vsync")
radio_button("Low", self.quality == Quality::Low).id("quality-low")
radio_button("High", self.quality == Quality::High).id("quality-high")
Slider::new("volume", self.volume, 0.0..=100.0).step(5.0).build()

// update
if input.hud_clicked("vsync") {
    self.vsync = !self.vsync;
}
if input.hud_clicked("quality-low") {
    self.quality = Quality::Low;
}
if input.hud_clicked("quality-high") {
    self.quality = Quality::High;
}
if let Some(volume) = input.hud_slider("volume") {
    self.volume = volume;
}
```

- **Checkboxes and radio buttons** report clicks as a button does. The label is
  part of the control, so a click on it counts. An empty label leaves only the
  box. A radio button knows nothing of the others: the game passes `true` to the
  chosen one.
- **A slider** reports a value in each frame the player changes it, through
  `Input::hud_slider(id)` or `UiFrame::slider(id)`, and `None` in every other
  frame.
  - Its thumb can be dragged, also with the pointer off the track. A press beside
    the thumb brings it to the pointer. A thumb held beside its middle does not
    jump.
  - With `step`, it stops only at whole steps from the start of the range and at
    the end of the range.
  - Left and Right, on the keyboard or a gamepad, move it one step, or a 20th of the range without `step`, while
    its [focus shows](#visible-focus-and-the-focus-keys). A press gives it focus
    that does not show, so the arrows then stay the game's.
  - A value outside the range shows at the nearest end.
- `.disabled(true)` keeps clicks, drags, keys and focus from any of them.

`UiRuntime::step_value` in `calyx_ui/src/runtime/sliders.rs` moves the focused slider, or
the focused part of a color picker, one step. The keyboard and the gamepad go through it.

## Number, vector and color fields

These fields hold a value of the game, as the controls above do, for settings and
inspectors. The playground's Text fields page has all of them.

```rust
// build_hud
NumberField::new("speed", self.speed).range(0.0..=20.0).step(0.5).build()
VectorField::new("position", &self.position).build(ui.theme())
ColorField::new("tint", self.tint).build().children(self.picking.then(|| {
    ColorPicker::new("tint-picker", self.tint).build(ui)
}))

// update
if let Some(speed) = input.hud_number("speed") {
    self.speed = speed;
}
if let Some(position) = input.hud_vector("position", self.position) {
    self.position = position;
}
if input.hud_clicked("tint") {
    self.picking = true;
}
if let Some(tint) = input.hud_color("tint-picker") {
    self.tint = tint;
}
if input.hud_close_requested("tint-picker") {
    self.picking = false;
}
```

- **A number field** changes by one step for every point that the pointer drags it.
  - Up and Down change the number with focus by a step. The right stick of a gamepad
    changes it by up to 30 steps a second.
  - Shift makes all these steps ten times finer, and so does the right trigger for the
    stick. In a drag and with the stick, steps smaller than the last decimal add up. A
    step with Up or Down is always at least 1 in the last decimal, so in a field of whole
    numbers it is 1, with or without Shift.
  - A press that moves less than 3 points is a click. It selects the number for typing.
    Tab does the same.
  - Enter, Tab and a press elsewhere take the typed number over, within the range and
    with the decimals of the field. Text that is no number leaves the value as it was.
  - Escape drops what was typed. During a drag it reports the number from before the
    drag.
  - Zeros at the end do not show. `min_decimals(1)` keeps the one of "2.0".
  - `mixed(true)` shows a dash, for a field that stands for the numbers of several
    selected objects. `UiFrame::number_change` then tells whether to add an amount to
    each of them, after a drag or a step, or to set them all to what was typed.
  - `unit("°")` shows "70°", and a unit of letters has a space before it, as in "20 ms".
    The player edits only the number, and can type the unit with it or leave it out.
  - `leading` puts a letter or an icon in the box, as in a
    [text field](#parts-in-the-box-of-a-field).
- **A vector field** is a row of up to four number fields, with the ids `position-x`,
  `position-y`, `position-z` and `position-w`. Each has its letter in the box, in one
  of the theme's `axes` colors.
- **A color field** is a button. The game opens a `ColorPicker` from it, which is a
  [popover](#popovers) with an area for the saturation and the brightness, a bar for the
  hue, one for the alpha and a field for the hex value. `alpha(false)` leaves the alpha
  out and keeps the one the color has.
  - Arrow keys and a gamepad move the part whose focus shows.
  - The hex field takes 3, 6 or 8 digits. With 3 or 6 the alpha stays as it is.
  - The runtime remembers the hue of the color last picked, because grey and black have
    none. It needs [`build_frame`](#widgets-that-the-runtime-keeps-something-for) for that.

`hud_number`, `hud_vector` and `hud_color` report a value in each frame in which the
player changes it. `hud_edit_ended(id)` is true in the frame in which they let go of the
field, enter what they typed or take back a drag. It comes with the last change or after
it. An editor makes one undo step of everything between two ends. An edit that changes
nothing has no end.

## Comboboxes

A `Combobox` is a button that shows the chosen option. An `OptionList` is the popover
that the game opens from it, or from any other button. The playground's Controls page
picks an asset, a value of an enum, several layers, one of 5,000 textures and a component
to add. Its Editor page opens lists from a toolbar and an inspector.

```rust
// build_hud
Combobox::new("material", &self.material).placeholder("None").build().children(
    self.choosing.then(|| {
        let options = self.materials.iter().map(|material| {
            ListOption::new(&material.id, &material.name).hint(&material.folder)
        });
        OptionList::new("materials").options(options).chosen([&self.material]).build(ui)
    }),
)

// update
if input.hud_clicked("material") {
    self.choosing = true;
}
if let Some(id) = input.hud_picked("materials") {
    self.material = id.to_owned();
}
if input.hud_close_requested("materials") {
    self.choosing = false;
}
```

- An option has an id and a label. It can have a group, a hint and a leading element
  such as an icon. The name of a group is over its first option, so options of one group
  have to follow each other.
- A list of more than five options has a search field, which holds focus while the list is
  open. An option matches when its label contains the typed text, in upper or lower case.
  The part that matches is bold and in the primary color. When nothing matches, the list
  says so.
- One option is marked. Up, Down, the D-pad and the left stick move the mark, also while
  the player types. The pointer marks an option when it moves over it. After a change to
  the search the first match is marked.
- Enter, A on a gamepad and a click pick the marked option. Space does too in a list
  without a search field. The list then asks to be closed.
- An option with `disabled(reason)` shows the reason in place of its hint. The mark passes
  over it and nothing picks it.
- With `multiple(true)` it stays open. The game adds the picked id to those it passes to
  `chosen`, or takes it away.
- Chosen options have a check mark and the `selected` look of the theme's `option`. The
  marked one has the `hovered` look, and a chosen one that is marked has more of the
  primary color. The list opens with the first chosen option marked and in the middle.
- The theme's `option_gap` is the space between two rows, rounded to whole pixels.
- The list is at least as wide as its button, and wider for long labels, up to 30 font
  sizes. A label that does not fit ends in an ellipsis. The hint gives way first.
- It lies below its button. It lies above when it does not fit below and there is more
  room above. It stays on that side while the search makes it shorter.
- All keys are the HUD's while a list is open.

The rows are a [`List`](#lists-and-grids), which builds only those in view. The name of a
group takes a row of the same height. The arrows go through the options and not through
the rows, so they reach options that are not built.

The runtime keeps what the player types until the list leaves the tree, and marks and
picks in `runtime/options.rs`. Each frame makes and filters all options again, which
nothing caches. With 5,000 options that takes about 2 milliseconds, and 5 to 7 in a frame
that opens the list or searches it, as such a frame builds the UI up to three times.

### Widgets that the runtime keeps something for

The search text and the picked hue are in the runtime, and the elements are built from
them, as the rows of a [list](#lists-and-grids) are built from its place.
`UiRuntime::build_frame` takes the code that builds the UI in place of the elements.
It gives that code a `UiContext` that has all of this. It runs the code again when the
frame changes the text or the hue, so that a typed letter filters the list in the same
frame, and when a list lacks rows. Hosts call `UiHost::build_frame`. `SceneHud` does, so a
`ComponentHud` has nothing to set up, but its `build_hud` can run more than once in a
frame.

## Scroll areas

A `ScrollArea` is a column whose children keep their own heights and scroll
when they are taller than it:

```rust
ScrollArea::new("chat-log")
    .stick_to_end()
    .build()
    .height(UiLength::Px(300.0))
    .children(lines)
```

The runtime keeps the place scrolled to while the area is in the tree, so the
game stores nothing. An area that leaves the tree starts over. With
`stick_to_end()` it starts at the end and follows new content, unless the
player scrolled away from the end; then what they read stays in place.

- **The wheel** scrolls the innermost area under the pointer that has something
  to scroll to. While the pointer is over any area, `Input::scroll_delta` is
  zero, also when all the content shows, so the same movement does not zoom the
  game's camera. As with clicks, the update sees the pointer of the HUD frame
  before it.
- **The scrollbar** shows while there is something to scroll to. It can be
  dragged, and a press on its track brings the thumb there. It leaves keyboard
  focus alone, so a chat stays open while its log is scrolled. It lies over the
  right edge of the content, so leave that room in the children.
  The theme's `scroll_bar` sets its width and color, a faint text color by
  default. `bar_width` and `bar_color` change one area's.

An area without a height fits its content and never scrolls, unless a maximum
height or its parent leaves it less. In a panel that grows up to a limit, give
the area `height(UiLength::Fill)`, so the panel's other children keep their
size.

When Tab, a gamepad or `focus_hud` moves focus to an element that is not in view,
every area around it scrolls as far as it takes to show it. A gamepad has no other
way to scroll, so it does not reach text beyond the last element that takes focus.

A focused text field that goes out of view in a scroll area reports its text through
`hud_text` in the frame in which it gives up focus. It makes no difference whether the
player or the game scrolled, the content changed or the area got smaller. A field in a
[list](#lists-and-grids) also does so when its row is no longer built, unless the list is
gone too.

A child's percentage or `Fill` height is of the part in view. There is no
horizontal scrolling yet.

## Lists and grids

A `List` is a scroll area for many rows of one height. It takes the height, a
count and a function that makes one row, and calls it for the rows in view and two
more at each end. Ten thousand rows cost what a hundred do:

```rust
List::new("objects", 28.0, self.objects.len())
    .build(ui, |index| {
        let object = &self.objects[index];
        ListRow::new(text(&object.name)).build().id(format!("object-{}", object.id))
    })
    .width(UiLength::Fill)
    .height(UiLength::Fill)

// Tiles 92 high, in as many columns as fit at 92 or wider.
List::grid("assets", 92.0, 92.0, self.assets.len()).gap(8.0).build(ui, |index| tile(index))
```

- `ui` is the `UiContext` that `build_hud` gets. It knows the place each list was
  scrolled to and its size. The function is called inside `build` and not kept, so it
  can borrow what it reads.
- Give a list a height or a parent that limits it. One that fits its rows builds them
  all. Give it a width too.
- The list sets the height, width and margin of its rows. Its `gap` is the space
  between them. While its scrollbar shows, the rows end before it.
- Make ids from what a row shows and not from its index. Focus, hover and animations
  then stay with it when others come before it.
- The wheel, the scrollbar and `stick_to_end` act as in any scroll area. Tab and a
  gamepad go on past the last row in view, and the list scrolls along. They only reach
  rows that are built, which are those in view and two more at each end:
  - Tab from before the list goes to the first built row, and Shift+Tab from after it to
    the last built one. These need not be the first and the last row of the list.
  - More than two rows in a run that take no focus, such as headings, can end the way.
    With none built behind them that takes focus, Tab leaves the list there.
- `InputState::show_hud_row("objects", index)` scrolls a row into view in the next HUD
  frame, as little as it takes. A `focus_hud` in the same update can name something in
  that row.
- Scrolling plays no `enter` and no `leave` animation of a row. A row that comes into
  view shows at rest at once, and one that goes out of view is gone at once. A row that is
  added between the others plays its `enter`, and one that is removed in view plays its
  `leave`. So does a row that new rows push out of view in one frame, as the list cannot
  tell it from a removed one.

A frame can turn out to need other rows than it was built with: the first one of a
list, or one in which it is scrolled far, gets larger or loses rows. `UiRuntime`
then builds the UI and lays it out again before it paints, so no frame shows an empty
place. For that it needs the code that builds the UI and not only its elements, so the
host has to call [`build_frame`](#widgets-that-the-runtime-keeps-something-for).

## Splits

A `Split` shares its space between two or more panes, with a line between them that
the player drags. The game holds the shares:

```rust
// build_hud
Split::row("main")
    .pane(self.shares[0], 160.0, objects)
    .pane(self.shares[1], 240.0, scene)
    .build()

// update
if let Some(shares) = input.hud_split("main") {
    self.shares.copy_from_slice(shares);
}
```

- Each pane has a share, which counts relative to the others, and a minimum size. A
  pane that needs its minimum takes the rest from the others.
- When all minimums together do not fit, the panes shrink in proportion to them, and
  their lines cannot be dragged. The shares stay as they are for when there is room.
- A line changes only the two panes beside it. `hud_split` reports the shares of all
  panes in each frame in which it moves. They add up to 1.
- A split fills its parent. A pane fills its part and cuts off what sticks out.
- `Split::column` has its panes under each other. A pane can hold another split.
- The theme's `split_line` colors the lines, which light up under the pointer. They lie
  in the `gap` of the split, `spacing.sm` by default, and can be dragged by all of it.
  The mouse has a resize cursor there and for the whole drag.

## Drag and drop

The player drags an element onto another one. The first carries a value, which has a
kind and a string such as an id. The second names the kinds it takes:

```rust
// build_hud
ListRow::new(text(&object.name)).build().id(&row_id)
    .draggable("object", object.id.to_string())
    .accept_drops(["object"])

// update
if let Some((value, at)) = input.hud_dropped_on(&row_id) {
    // Before the row in its upper quarter, after it in the lower one, else into it.
}
```

- A press becomes a drag once the pointer has moved 4 points. Before that it is a
  click, and afterwards no longer. That also holds when a slow frame brings the movement
  together with the release: the frame then reports the drop. The press has to start on
  the element itself, so what takes presses inside it keeps them.
- `hud_dragged_over(id)` gives the value and the pointer's place in the element while it
  is over it, to mark where it would go. `hud_dropped_on(id)` gives them once, when the
  player lets go there. The place goes from 0 at the left and top edge to 1 at the right
  and bottom edge.
- The innermost element under the pointer that takes the kind is the target. An element
  is no target for itself. To refuse a value for another reason, leave out
  `accept_drops` while `hud_drag()` reports it, so that the element is not marked, and
  check the value again when it is dropped. A drag that begins and ends in one frame
  drops before the HUD could leave anything out.
- A picture of the element follows below and to the right of the pointer, over
  everything else, so that the target stays readable. It is as wide as the content of the
  element, up to 240 units, and shows the element at rest as it was when the drag began.
  The element may leave the HUD meanwhile. A list row without a fill gets the panel of the
  theme's `popover` behind it. `drag_picture(element)` shows another element instead, such
  as the row without its buttons.
- The mouse cursor is `Grabbing` while the element is dragged. Before that it is the one
  the element has.
- Near the top or bottom edge of a scroll area or a list the drag scrolls it.
- Escape cancels the drag and does nothing else, also in the frame of the release. So does a dialog that opens.
- A drop outside every target does nothing by itself. `hud_drag()` reports it with
  `DragPhase::Dropped` and no target, for a game that wants to act on it.

## Dialogs and tooltips

A dialog is a panel in front of the HUD of every component. The game decides
whether it is open by building it or not:

```rust
// build_hud
column().child(menu).children(self.quitting.then(|| {
    Dialog::new("quit").build().children([
        text("Quit the match?").text_style(theme.text.title),
        button("Quit").id("quit-yes").look(theme.buttons.destructive),
    ])
}))

// update
if input.hud_close_requested("quit") || input.hud_clicked("quit-yes") {
    self.quitting = false;
}
```

- It can be a child of any element. It takes no space there, and that element
  neither clips it nor gets its events. A host that calls `UiRuntime::frame`
  itself must not pass a dialog as the root.
- It lies in the middle of the view. `anchor` and `offset` place it elsewhere.
- It covers the view with the theme's `dialog_dim` color.
- A dialog that opens later lies in front of the others. Only the one in front
  takes input. Dialogs that open in the same frame are in tree order.

### Input while a dialog is open

- The pointer hovers, presses and scrolls only what is in the dialog. Tab and a
  gamepad stay inside it, and `focus_hud` cannot focus an element outside it.
- Escape, a click outside the dialog and B on a gamepad ask the game to close it.
  `Input::hud_close_requested(id)` or `UiFrame::close_requested(id)` reports that.
  A click outside goes down and comes up outside the dialog and inside the view.
- With `Dialog::new(id).closable(false)` none of these ask. Escape and B then
  release focus.
- Escape asks also while a text field in the dialog has focus.
- The next update ignores bindings on Tab, Enter, Space, Escape and what the HUD
  takes of a [gamepad](#gamepad), and `Input::scroll_delta` is zero. Other bindings
  still act, those on pointer buttons too, so a game that pauses behind a dialog
  stops them itself.

When a dialog opens, the runtime ends the press or drag the pointer holds,
without a click. Focus moves to the first tab stop of the dialog if it showed
before. Otherwise nothing has focus until the player presses Tab or a direction on
a gamepad, or the game calls `focus_hud`. When the dialog closes, focus returns to the element that had it, and
shows if it showed there. A `focus_hud` in the same update wins.

The player made the keys and the presses of the frame in which a dialog opens or
closes before they saw the change. The HUD drops them, so the Escape that opens a
pause dialog does not close it. An [option list](#comboboxes) that opens takes the keys,
as players type at once.

### Popovers

A popover is a panel beside the element it is a child of. It uses the same layers as
dialogs, and the game opens and closes it in the same way:

```rust
// build_hud
button("Filter").id("filter").children(self.filtering.then(|| {
    Popover::new("filter-options").side(PopoverSide::Below).build().children(options)
}))

// update
if input.hud_clicked("filter") {
    self.filtering = true;
}
if input.hud_close_requested("filter-options") {
    self.filtering = false;
}
```

- It opens on the side asked for, or on the opposite side when only that one has
  room. It moves to stay inside the view. When neither side has room it can cover its
  element. One larger than the view gets the size of the view.
- `at(point)` opens it at a point of the view, such as where a
  [right click](#right-clicks) landed.
- It dims nothing. Input stays inside it as in a dialog, and the game's other
  bindings still act.
- Escape, B on a gamepad and a press outside ask to close it. It asks when the
  button goes down, where a dialog waits for the whole click. That press does
  nothing else, so a press on the button that opened it does not open it again. A
  right press goes on to what lies there once the popover is closed.
- A popover can open from an element in a dialog or in another popover. Closing asks
  only the one in front, and focus returns to where it was before that one opened.
- Popovers are painted over the dialog they open from. Tooltips are painted over
  both.

### Menus

A menu is a popover with a list of items:

```rust
// build_hud
button("Scene").id("scene").children(self.menu.then(|| {
    Menu::new("scene-menu").items([
        MenuItem::new("save", "Save").shortcut("Ctrl+S"),
        MenuItem::new("recent", "Open recent").submenu(recent_items),
        MenuItem::separator(),
        MenuItem::new("undo", "Undo").disabled("There is nothing to undo"),
        MenuItem::new("grid", "Show grid").checked(self.grid),
    ]).build()
}))

// update
if input.hud_close_requested("scene-menu") {
    self.menu = false;
}
if input.hud_clicked("grid") {
    self.grid = !self.grid;
}
```

- Picking an item reports a click on it and asks to close the menu, in the same
  frame. An item in a submenu asks for the whole menu.
- The game holds whether the menu is open. The runtime holds which submenus are, so
  the game gets no requests for those.
- A shortcut is only text. The game binds the keys itself.
- A disabled item cannot be picked. Its tooltip gives the reason passed to
  `disabled`. It lies beside the menu, on the right or on the left when only that side
  has room, so it covers none of the menu's items.
- A submenu opens when the pointer has been on its item for 0.2 seconds, or at once
  with a click. It closes when the pointer has been on another item for as long.
- Up and Down move through the items and wrap around. They go on from the item under
  the pointer. Enter and Space pick. Right and Enter open a submenu. Left and Escape
  close it, and Escape in the first menu asks to close that one. The D-pad, the left
  stick, A and B do the same.
- A press outside a menu and its submenus closes them all. A popover the menu opened
  from stays open.
- While a menu is open, all keyboard bindings of the game are ignored.
- A menu higher than the view scrolls.

### Tooltips

```rust
button("Build").id("build").tooltip(column().children([
    text("Road"),
    text("1 wood, 1 brick").text_style(theme.text.caption),
]))
```

- The element needs an id. A tooltip holds any element, in a panel with the theme's
  `tooltip` look.
- It shows once the pointer has been on the element for 0.4 seconds, and at once
  while the element [visibly](#visible-focus-and-the-focus-keys) holds focus.
- It shows for disabled elements and those without pointer events too. Of
  elements inside each other, the innermost with a tooltip shows it. An element
  that another one covers does not show it to the pointer.
- It lies above the element, or below when there is only room there, and moves to
  stay inside the view.
- It is painted over all dialogs and takes no input.

## Transitions

A style changes at once unless it has a `transition`, which is a duration in seconds and an `Easing`:

```rust
// build_hud
column()
    .id("card")
    .transition(Transition::new(0.3, Easing::EaseOut))
    .width(UiLength::Px(if self.open { 340.0 } else { 140.0 }))
    .background(if self.open { GOLD } else { GREY })
```

- The element needs an id. The runtime keeps the style each such element shows by that id.
- Every change of its style eases, whatever causes it: hover, press, focus, a `selected` or `disabled` element, another theme, or other values from the game.
- The easings are `Linear`, `EaseIn`, `EaseOut` and `EaseInOut`, the default.
- The style an element changes to decides how. With `Transition::NONE` in its `hover_style`, a button lights up at once and fades back with its own transition.
- A `WidgetLook` has a `transition` for every widget with that look. `Theme::eased` sets it in all looks of a theme. A theme eases nothing by default. The element's own transition goes first.
- When the style changes again partway, the element goes on from what is on screen and takes the whole duration of the new change. A style that changes in every frame therefore lags behind, so leave the transition off a value the game animates itself.
- An element that enters the tree, or comes back to it, has its style at once. [Animations](#animations) bring it in.
- Set the transition on the element in every frame, not only in the frame of the change. The runtime remembers the style only of elements that have one in their style, a state style or their look. A transition that arrives together with a new style eases the change after it.

### What blends

- Numbers, colors, corners, borders, insets, offsets, outlines and transforms blend.
- Two lengths in `Px` blend, and so do two in `Percent`.
- Everything else takes its new value in the first frame of the change: enums, flags, the font, and a length that changes between `Px`, `Percent`, `Fill` and `Auto`. Other values of the same change still blend.
- A color that fades in from a transparent one, or out to it, keeps its hue.
- What is no style changes at once, such as the value of a progress bar or a slider, the focus ring and the dimmed view under a dialog.

### Layout and input

The layout uses the style on screen, so an element that grows pushes its neighbours along in each frame, and the pointer hits what the player sees. A frame lays out again only when a transition changed a value the layout reads. `Style::take_paint_from` lists the others: background, text color, border, corners, opacity, text outline and transform.

## Animations

An element can animate as it enters the HUD, as it leaves it, and when the layout moves it:

```rust
// build_hud
let pop = Motion::new(Transition::new(0.2, Easing::EaseOut))
    .opacity(0.0)
    .scale(0.9)
    .offset(UiPoint::new(0.0, 16.0));
column().children(self.players.iter().map(|player| {
    player_row(player)
        .id(format!("player-{}", player.id))
        .enter(pop)
        .leave(pop)
        .movement(Transition::new(0.3, Easing::EaseInOut))
}))
```

- A `Motion` says how the element looks outside the HUD: its opacity, its scale around its middle, and how far from its place it is. `enter` goes from there to the element's place, and `leave` goes back. What is inside the element goes along.
- `movement` slides the element from its old place to its new one.
- The element needs an id. Set its animations in every frame, as the runtime follows only elements that have one.
- Animations change only what is painted. The layout has every element at its final place from the first frame, and an animation never causes a second layout. An element that enters or slides takes input at its final place.
- An element that turns around partway goes on from what is on screen and takes the whole duration of the new motion. One that returns without an `enter` uses the transition of its `leave`.
- A fade multiplies the opacity of each thing the element paints, so where two of them overlap the one behind shows through.
- A screenshot through `HudCapture` shows the HUD with every animation at its end.

### Even steps

With vertical sync a program can prepare several frames right after each other and then wait. The screen still shows them at even times, so an animation that moves on by the time between two frames looks uneven.

- `UiHost::frame` and `UiHost::build_frame` move everything timed in the UI on by the mean of the last 30 times between frames: animations, transitions, the delay of tooltips and the repeats of a gamepad. The scene's HUD goes through it in the player and in the Game panel.
- A time of more than 0.1 seconds is a pause. It passes at once and does not count for the mean, so the steps after it are the usual ones. `HudCapture` uses this to put every animation at its end.
- After a change of the frame rate the steps take 30 frames to follow.
- `UiHost::step` gives the step of the last frame, for an owner that animates something itself. A component that builds a HUD cannot read it.
- This was measured in the playground at 100 Hz, where the times were about 30, 2, 2 and 7 ms.
- The game's clock has even steps of its own, in `Time::update_time` of `calyx_core`, so what a script moves by `delta_time` looks even too. These steps add up to the real time: the clock is never more than one frame behind it. A frame more than 1.5 times as long as the longest of the last 30 counts in full at once. In a player at 100 Hz whose times were 2 to 30 ms, the steps were 10 ms with a standard deviation of 0.4 ms.

### Elements that leave

The runtime paints a leaving element from its last paint commands. It keeps no widget and no closure between frames, as their code can be in a project assembly that a reload replaces. `PaintCommand` holds only data for the same reason.

- The element is gone for the game, the layout and the input from the frame the game stops building it. The pointer goes through it, Tab and a gamepad pass over it, and it loses focus.
- It shows its last frame, so its content does not change any more.
- It is painted over the other children of the nearest element around it that has an id, inside that element's clip. Give a container that clips an id. When that element is gone too, it is painted over the whole tree, under the dialogs.
- An element inside one that leaves goes along in the picture of the outer one, and its own `leave` does not play. When the outer element has no `leave`, the inner one leaves by itself.
- When the whole HUD goes away, its elements still leave.

### Dialogs and tooltips that animate

- The dim of a dialog fades over the duration of its `enter` and `leave`, whatever their opacity is.
- A dialog that closes gives the input back in that frame. A dialog that opens meanwhile lies over the one that leaves.
- `enter`, `leave` and `movement` on the content of a tooltip move its panel too. The content needs an id.

### What counts as movement

- Only a change of place in the layout does. An element that keeps an edge or its middle in place and changes its size does not slide. A new size shows at once, unless a [transition](#transitions) eases it.
- Scrolling does not slide the elements in a scroll area. A new order in it does.
- An element inside one that has `movement` goes along with it, and slides only when its place in it changes.
- When the view changes its size or the HUD its scale, everything is at its new place at once.
- An element that moves in every frame lags behind, as each move starts the duration again. Leave `movement` off the neighbours of an element that eases its size.

## Images

`image(key)` paints the texture asset `key` names, stretched over the
image's rect and multiplied by its tint, the element's `text_color`. It is white
unless the element sets it. The key is the texture's canonical
asset name, its path under an asset root without the extension and with
forward slashes, or its asset id:

```rust
// assets/cards/brick.png in the project
image("cards/brick")
    .width(UiLength::Px(120.0))
    .height(UiLength::Px(168.0))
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
  (`engine/textures/missing`) and logs one warning for that key.

The player and the editor's Game panel register the textures with the
window's renderer. A host that paints the HUD in its own egui pass gives the
HUD its renderer with `SceneHud::set_renderer`, as `HudCapture` does for the
screenshots of the editor and the player. It paints until
`SceneHud::images_loading` is false, so a capture leaves no image out.

## Rendering

The core emits backend-neutral commands for:

- Rectangle and rounded-rectangle fill.
- Rectangle and rounded-rectangle stroke.
- Text and image drawing.
- Clip push/pop.
- Custom paint operations when needed.

A border lies inside its element and takes no space there, so a parent that clips leaves the border of a child at its edge whole. Give an element with a border padding, or children at its edge paint over the border. An element with `clip` paints its border over its children.

The egui backend translates these commands to egui painter operations. A transform applies to all of them: boxes keep their rounded corners, text keeps its lines and scales with its box, and clips move along. Egui clips only to upright rectangles, so a rotated clip is the smallest one around it. A future Calyx backend translates the same commands into renderer-native operations. Do not build a full custom renderer for the MVP.

## Backend Boundary

Keep a trait boundary similar to:

```rust
pub trait UiBackend {
    type TextureId;

    fn begin_frame(&mut self, viewport: UiRect, scale_factor: f32);
    fn push_clip(&mut self, rect: UiRect);
    fn pop_clip(&mut self);
    fn push_transform(&mut self, rect: UiRect, transform: UiTransform);
    fn pop_transform(&mut self);
    fn fill_rect(&mut self, rect: UiRect, style: FillStyle);
    fn stroke_rect(&mut self, rect: UiRect, style: StrokeStyle);
    fn draw_text(&mut self, text: &PaintText);
    fn draw_image(&mut self, rect: UiRect, texture: Self::TextureId, style: ImageStyle);
    fn end_frame(&mut self);
}
```

The exact API may evolve. Gameplay widgets, layout, event dispatch, style resolution, and paint-command generation must remain backend-neutral.

## Editor Compatibility

Code-first usage has priority. `Theme`, `Style`, `CornerRadius` and the other style data can be serialized. They have no reflection, which would tie the library to the engine.

Future editor support may include theme assets, inspector-editable style resources, UI documents, and visual layout editing. Do not make visual authoring an MVP blocker.

## Text

`text` is the one text element, and a `button` styles its label the same way:

```rust
text(&card.description)
    .font(UiFont::Medium)
    .font_size(18.0)
    .max_width(UiLength::Px(240.0))
    .text_wrap(true)
    .text_anchor(Anchor::TopCenter)
    .text_outline(TextOutline::solid(UiColor::BLACK, 2.0))
```

- `font` picks one of the bundled Barlow faces: Regular, Medium, Bold or Bold
  Italic. Without it, the text has the body style of the [theme](architecture.md#design-system). A character Barlow lacks,
  such as an emoji, comes from egui's own fonts. The faces' license and origin
  are beside the font files. A project draws its HUD with fonts of its own by calling
  `HudFontRegistration::register_hud_fonts` in its `plugin_main`. The editor's screens and the
  player's overlay keep Barlow.
- `text_anchor` says where in its element the text sits, and which side its
  lines align to. It shows when the element is larger than the text, or the
  text has more than one line.
- Text is never wider than its element. Without wrapping it is cut to one line
  that ends in an ellipsis. [`fitted_text`](architecture.md#fitted-text)
  gets smaller first. With `text_wrap(true)` it wraps between words, and
  inside a word only when the word alone is too wide.
- A line break in the text always starts a new line.
- `text_outline` lies outside the measured size, so leave room for it. A
  container with `clip` cuts it off.

These are style fields, so a hover style can change them and
the theme's body style sets the font, size and color of every element that does not.
A `TextStyle` sets all three at once with `text_style`.

All text is one paint command, `PaintCommand::Text(PaintText)`, for elements
and custom painting alike. The backend lays it out with the fonts that measured
it; gameplay code never estimates character advances. Custom painting that fits
a box to its text asks `UiContext::measure_text(font, font_size, text)` in
`build_hud`, or `measure_wrapped_text` for text that wraps at a width. Both give
the size the backend paints the text at, at the display's pixel density. A
`PaintText` whose `max_width` is the measured width is neither cut nor wrapped
again.

An outlined text is one image, so that its fill and its outline fade together.
For a new text the backend reads the laid-out glyphs from egui's font atlas in
place and dilates each one on its own, line by line. That takes about 0.03 ms
for a number of five characters, so a game can show several new ones in a frame.
It costs more with the size of the text and the width of its outline. A bounded
128-entry texture cache keeps the images; fade and pop apply as image tint and
scale instead of rerasterizing each frame.

## Gradients

`ColorMesh` carries indexed vertices with individual colours for gradients,
including soft occluded radar visibility and team leader highlights. The
recording backend preserves these primitives for tests.

World HP annotations project `Scene::visual_bound_corners`: transformed local
bounds of visible enabled static meshes below the actor. They therefore follow
tank scale, hierarchy and camera distance instead of a fixed world-height guess.
