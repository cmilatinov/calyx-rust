//! The Layout menu: the layouts to choose from, save, rename and delete, and which
//! panels are open.

use calyx_engine::ui::{
    column, container, icon_button, row, text, AlignItems, CornerRadius, EdgeInsets, Element,
    FocusRequest, ListRow, Popover, TextField, Theme, UiContext, UiFrame, UiLength,
};

use super::layouts::Layouts;
use crate::panel::PanelId;
use crate::ui::theme::{
    arrow, caption, hairline, icon, quiet, quiet_look, row_look, CONTROL_HEIGHT, LAYOUTS_WIDTH,
    ROW_BUTTON, ROW_BUTTON_MARGIN, ROW_ICON,
};
use crate::ui::Screen;
use crate::EditorAppState;

const BUTTON: &str = "layout/menu";
const LIST: &str = "layout/list";
const SAVE: &str = "layout/save";
const NAME: &str = "layout/name";
/// What the button says once the user changed the layout.
const CHANGED: &str = "Custom";

fn choose_id(name: &str) -> String {
    format!("layout/choose/{name}")
}

fn rename_id(name: &str) -> String {
    format!("layout/rename/{name}")
}

fn delete_id(name: &str) -> String {
    format!("layout/delete/{name}")
}

fn panel_id(panel: PanelId) -> String {
    format!("layout/panel/{panel:?}")
}

/// The button in the top bar that names the layout in use, and the menu it opens.
#[derive(Default)]
pub(crate) struct LayoutMenu {
    open: bool,
    renaming: Option<Renaming>,
}

/// A layout that gets another name.
struct Renaming {
    name: String,
    /// What the user typed. The layout keeps its name while this is empty.
    text: String,
    /// Whether the field still has to get the focus.
    is_new: bool,
    has_focus: bool,
}

impl Screen for LayoutMenu {
    fn build(&self, _ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        self.button(theme, &state.view.layouts)
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        self.act(frame, &mut state.view.layouts);
    }

    /// The name of a layout can be typed as soon as its field shows.
    fn take_focus_request(&mut self) -> Option<FocusRequest> {
        let renaming = self.renaming.as_mut()?;
        std::mem::take(&mut renaming.is_new).then(|| FocusRequest::Focus(NAME.into()))
    }
}

impl LayoutMenu {
    /// Lets the name being typed stay with its layout when that is one of `renamed`, which
    /// has old and new names.
    pub(crate) fn follow(&mut self, renamed: &[(String, String)]) {
        let Some(renaming) = &mut self.renaming else {
            return;
        };
        if let Some((_, new)) = renamed.iter().find(|(old, _)| *old == renaming.name) {
            renaming.name = new.clone();
        }
    }

    fn button(&self, theme: &Theme, layouts: &Layouts) -> Element {
        row()
            .id(BUTTON)
            // In a narrow window the search field gives way first.
            .flex_shrink(0.0)
            .height(UiLength::Px(CONTROL_HEIGHT))
            .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .look(quiet_look(theme))
            .radius(CornerRadius::all(theme.corners.sm))
            .children([
                quiet(theme, "Layout"),
                text(layouts.chosen().unwrap_or(CHANGED)),
                arrow(theme),
            ])
            .children(self.open.then(|| self.list(theme, layouts)))
    }

    fn list(&self, theme: &Theme, layouts: &Layouts) -> Element {
        let is_chosen = |name: &str| layouts.chosen() == Some(name);
        let built_in = layouts
            .built_in()
            .map(|name| line(theme, name, is_chosen(name)).id(choose_id(name)));
        let saved = layouts.saved().map(|name| match &self.renaming {
            Some(renaming) if renaming.name == name => renaming.field(theme, layouts),
            _ => saved_line(theme, name, is_chosen(name)),
        });
        let accent = theme.colors.primary.color;
        let save = ListRow::new(text("Save this layout").text_color(accent))
            .leading(icon("plus", ROW_ICON, accent));
        let save = as_line(theme, save).id(SAVE);

        let dock = layouts.dock();
        let is_last = dock.panels().len() == 1;
        let panels = PanelId::ALL.map(|panel| {
            let is_open = dock.contains(panel);
            line(theme, panel.name(), is_open)
                .id(panel_id(panel))
                .disabled(is_open && is_last)
        });
        let line = hairline(theme).margin(EdgeInsets::symmetric(0.0, theme.spacing.xs));
        Popover::new(LIST)
            .build()
            .width(UiLength::Px(LAYOUTS_WIDTH))
            .gap(0.0)
            .child(heading(theme, "Layouts"))
            .children(built_in)
            .children(saved)
            .children([save, line, heading(theme, "Panels")])
            .children(panels)
    }

    fn act(&mut self, frame: &UiFrame, layouts: &mut Layouts) {
        if frame.clicked(BUTTON) {
            self.open = true;
        }
        if !self.open {
            return;
        }
        self.act_on_name(frame, layouts);
        let names = layouts.built_in().chain(layouts.saved());
        let names: Vec<_> = names.map(str::to_owned).collect();
        for name in names {
            if frame.clicked(choose_id(&name)) {
                layouts.choose(&name);
                self.close();
            } else if frame.clicked(rename_id(&name)) {
                self.renaming = Some(Renaming::of(&name, &name));
            } else if frame.clicked(delete_id(&name)) {
                layouts.delete(&name);
            }
        }
        if frame.clicked(SAVE) {
            self.renaming = Some(Renaming::of(&layouts.save(), ""));
        }
        for panel in PanelId::ALL {
            if frame.clicked(panel_id(panel)) {
                if layouts.dock().contains(panel) {
                    layouts.close(panel);
                } else {
                    layouts.show(panel);
                }
            }
        }
        if frame.close_requested(LIST) {
            self.close();
        }
    }

    /// Takes the name being typed. Enter and a press elsewhere keep it, and Escape does
    /// not.
    fn act_on_name(&mut self, frame: &UiFrame, layouts: &mut Layouts) {
        let Some(renaming) = &mut self.renaming else {
            return;
        };
        if let Some(text) = frame.text(NAME) {
            renaming.text = text.to_owned();
        }
        let had_focus = std::mem::replace(
            &mut renaming.has_focus,
            frame.focused().is_some_and(|id| *id == NAME.into()),
        );
        if frame.submitted(NAME) || had_focus && !renaming.has_focus {
            layouts.rename(&renaming.name, &renaming.text);
            self.renaming = None;
        }
    }

    fn close(&mut self) {
        self.open = false;
        self.renaming = None;
    }
}

impl Renaming {
    fn of(name: &str, text: &str) -> Self {
        Self {
            name: name.to_owned(),
            text: text.to_owned(),
            is_new: true,
            has_focus: false,
        }
    }

    fn field(&self, theme: &Theme, layouts: &Layouts) -> Element {
        let field = TextField::new(NAME, &self.text)
            .placeholder(self.name.as_str())
            .max_chars(40)
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Px(CONTROL_HEIGHT));
        let is_taken = layouts.is_taken(&self.name, &self.text);
        let problem = is_taken.then(|| {
            let red = theme.buttons.destructive.resting.text;
            caption(theme, "Another layout has this name")
                .text_color(red)
                .padding(EdgeInsets::symmetric(theme.spacing.md, theme.spacing.xs))
        });
        column()
            .width(UiLength::Fill)
            .child(field)
            .children(problem)
    }
}

fn heading(theme: &Theme, name: &str) -> Element {
    caption(theme, name).padding(EdgeInsets {
        top: theme.spacing.md,
        left: theme.spacing.md,
        bottom: theme.spacing.xs,
        right: theme.spacing.md,
    })
}

fn as_line(theme: &Theme, row: ListRow) -> Element {
    row.build()
        .look(row_look(theme))
        .width(UiLength::Fill)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
        .gap(theme.spacing.md)
        .align_items(AlignItems::Center)
        .radius(CornerRadius::all(theme.corners.sm))
}

/// The check mark at the end of a line, or the room for one.
fn mark(theme: &Theme, is_on: bool) -> Element {
    if is_on {
        icon("check", ROW_ICON, theme.colors.primary.color)
    } else {
        container().width(UiLength::Px(ROW_ICON))
    }
}

fn line(theme: &Theme, name: &str, is_on: bool) -> Element {
    as_line(theme, ListRow::new(text(name)).trailing(mark(theme, is_on)))
}

/// A layout the user saved, with buttons to rename and delete it.
fn saved_line(theme: &Theme, name: &str, is_on: bool) -> Element {
    let tool = |icon: &str, id: String, what: &str| {
        icon_button(icon)
            .id(id)
            .look(quiet_look(theme))
            .width(UiLength::Px(ROW_BUTTON))
            .height(UiLength::Px(ROW_BUTTON))
            .padding(EdgeInsets::all(ROW_BUTTON_MARGIN))
            .radius(CornerRadius::all(theme.spacing.xs))
            .tooltip(text(what))
    };
    let end = row()
        .gap(theme.spacing.xs)
        .align_items(AlignItems::Center)
        .children([
            tool("pencil", rename_id(name), "Rename"),
            tool("bin", delete_id(name), "Delete"),
            mark(theme, is_on),
        ]);
    as_line(theme, ListRow::new(text(name)).trailing(end)).id(choose_id(name))
}

#[cfg(test)]
mod tests;
