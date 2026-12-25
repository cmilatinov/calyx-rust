//! The button of a combobox, which shows the chosen option.

use super::element::Element;
use super::field_button::FieldButton;
use super::widgets::ElementId;

/// A button that shows the chosen option of an [`OptionList`](super::OptionList) and
/// opens it. A label with too little space ends in an ellipsis.
///
/// ```ignore
/// // build_hud
/// Combobox::new("material", &self.material).placeholder("None").build().children(
///     self.choosing.then(|| {
///         let options = MATERIALS.map(|name| ListOption::new(name, name));
///         OptionList::new("materials").options(options).chosen([&self.material]).build(ui)
///     }),
/// )
///
/// // update
/// if input.hud_clicked("material") {
///     self.choosing = true;
/// }
/// if let Some(material) = input.hud_picked("materials") {
///     self.material = material.to_owned();
/// }
/// if input.hud_close_requested("materials") {
///     self.choosing = false;
/// }
/// ```
pub struct Combobox {
    id: ElementId,
    button: FieldButton,
}

impl Combobox {
    /// A button with the label of the chosen option, or an empty one for none.
    pub fn new(id: impl Into<ElementId>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            button: FieldButton {
                leading: None,
                label: label.into(),
                placeholder: String::new(),
                arrow: true,
            },
        }
    }

    /// Goes before the label, such as the icon of the chosen option.
    pub fn leading(mut self, part: Element) -> Self {
        self.button.leading = Some(part);
        self
    }

    /// Shows, dimmed, while the label is empty.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.button.placeholder = text.into();
        self
    }

    /// The button as an element with the look the theme has for buttons.
    pub fn build(self) -> Element {
        self.button.build().id(self.id)
    }
}
