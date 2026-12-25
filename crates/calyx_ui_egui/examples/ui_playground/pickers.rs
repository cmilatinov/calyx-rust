//! The lists that a page opens from its comboboxes and buttons, and their options.

use calyx_ui::{
    Border, Combobox, CornerRadius, EdgeInsets, Element, ListOption, OptionList, Theme, UiColor,
    UiContext, UiCursor, UiFrame, UiLength,
};

use crate::design::{icon, swatch, CONTROL_HEIGHT, POPUP_MOTION};

/// One of the options of a list.
#[derive(Clone, Copy)]
pub struct Choice {
    pub name: &'static str,
    /// The heading it is listed under, or nothing.
    pub group: &'static str,
    /// What the row says at its end, such as a folder.
    pub hint: &'static str,
    pub color: Option<UiColor>,
}

impl Choice {
    pub const fn new(name: &'static str) -> Self {
        Self::under("", name)
    }

    pub const fn under(group: &'static str, name: &'static str) -> Self {
        Self {
            name,
            group,
            hint: "",
            color: None,
        }
    }

    fn option(&self) -> ListOption {
        let mut option = ListOption::new(self.name, self.name).hint(self.hint);
        if !self.group.is_empty() {
            option = option.group(self.group);
        }
        match self.color {
            Some(color) => option.leading(swatch(color)),
            None => option,
        }
    }
}

/// Which list of a page is open. A page has one of these for all of its lists.
#[derive(Default)]
pub struct Pickers {
    /// The id of the combobox or the button it opened from.
    open: Option<String>,
}

fn list_id(id: &str) -> String {
    format!("{id}:list")
}

/// `field` as high as every control, in the look of a text field.
fn styled(theme: &Theme, field: Element) -> Element {
    field
        .look(theme.text_field)
        .border(Border::none())
        .radius(CornerRadius::all(theme.corners.sm))
        .width(UiLength::Fill)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
}

/// A combobox that shows `label` and opens nothing.
pub fn closed(theme: &Theme, id: &str, label: &str) -> Element {
    styled(theme, Combobox::new(id, label).build())
}

impl Pickers {
    /// A combobox that shows `chosen` and opens `choices`.
    pub fn field(&self, ui: &UiContext, id: &str, choices: &[Choice], chosen: &str) -> Element {
        let mut field = Combobox::new(id, chosen);
        let current = choices.iter().find(|choice| choice.name == chosen);
        if let Some(color) = current.and_then(|choice| choice.color) {
            field = field.leading(swatch(color));
        }
        self.attach(ui, styled(ui.theme(), field.build()), id, choices, chosen)
    }

    /// A combobox for several choices. It names two of them, and counts more.
    pub fn field_of_many(
        &self,
        ui: &UiContext,
        id: &str,
        choices: &[Choice],
        chosen: &[&str],
    ) -> Element {
        let label = match chosen {
            [_, _, _, ..] => format!("{} of {} chosen", chosen.len(), choices.len()),
            few => few.join(", "),
        };
        let field = Combobox::new(id, label).placeholder("Nothing chosen");
        let options = choices.iter().map(Choice::option);
        let list = self.list(ui, id, options, |list| {
            list.chosen(chosen.iter().copied()).multiple(true)
        });
        styled(ui.theme(), field.build()).children(list)
    }

    /// A combobox that says `name` and opens things to add.
    pub fn add(&self, ui: &UiContext, id: &str, choices: &[Choice], name: &str) -> Element {
        let plus = icon("plus", 14.0, ui.theme().colors.primary.color);
        let field = Combobox::new(id, name).leading(plus).build();
        self.attach(ui, styled(ui.theme(), field), id, choices, "")
    }

    /// Makes `element` open `choices` when it is clicked.
    pub fn attach(
        &self,
        ui: &UiContext,
        element: Element,
        id: &str,
        choices: &[Choice],
        chosen: &str,
    ) -> Element {
        let options = choices.iter().map(Choice::option);
        let list = self.list(ui, id, options, |list| list.chosen([chosen]));
        element.id(id).cursor(UiCursor::Hand).children(list)
    }

    /// The list that opens from the element `id`, while it is open.
    pub fn list(
        &self,
        ui: &UiContext,
        id: &str,
        options: impl IntoIterator<Item = ListOption>,
        change: impl FnOnce(OptionList) -> OptionList,
    ) -> Option<Element> {
        (self.open.as_deref() == Some(id)).then(|| {
            let list = OptionList::new(list_id(id)).options(options);
            let list = change(list.row_height(CONTROL_HEIGHT)).build(ui);
            list.enter(POPUP_MOTION).leave(POPUP_MOTION)
        })
    }

    /// Opens and closes the list of `id`, and returns the id of the option the player
    /// picked.
    pub fn picked<'a>(&mut self, frame: &'a UiFrame, id: &str) -> Option<&'a str> {
        if frame.clicked(id) {
            self.open = Some(id.to_owned());
        }
        if frame.close_requested(list_id(id)) {
            self.open = None;
        }
        frame.picked(list_id(id))
    }

    /// [`picked`](Self::picked) as the name of one of the `choices`.
    pub fn update(
        &mut self,
        frame: &UiFrame,
        id: &str,
        choices: &[Choice],
    ) -> Option<&'static str> {
        let picked = self.picked(frame, id)?;
        let choice = choices.iter().find(|choice| choice.name == picked);
        choice.map(|choice| choice.name)
    }

    /// Adds the choice the player picked to `chosen`, or takes it out.
    pub fn update_many(
        &mut self,
        frame: &UiFrame,
        id: &str,
        choices: &[Choice],
        chosen: &mut Vec<&'static str>,
    ) {
        let Some(picked) = self.update(frame, id, choices) else {
            return;
        };
        if chosen.contains(&picked) {
            chosen.retain(|name| *name != picked);
        } else {
            chosen.push(picked);
        }
    }
}
