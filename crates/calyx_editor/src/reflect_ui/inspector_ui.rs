//! What an inspector draws with: the fields and sections of the inspector, by the id of
//! each value.
//!
//! An inspector is one function that goes over a value and calls the field for each part
//! of it. It runs twice in a frame. The first time each field adds its elements. The
//! second time each field reads what the user did to it in the finished frame and
//! writes the value. The names, the ids and the order of the fields are thereby the
//! same both times.

use std::collections::{HashMap, HashSet};

use calyx_engine::ui::{DragPhase, Element, UiColor, UiContext, UiFrame, UiPoint};
use uuid::Uuid;

use super::curve_editor::KeyDrag;
use super::type_inspector::InspectorResponse;
use crate::selection::{Selection, SelectionType};
use crate::ui::theme::{
    INSPECTOR_WIDTH, LEAST_NAME_COLUMN, MOST_NAME_COLUMN, NAME_SHARE, PANEL_MARGIN,
};
use crate::ui::OBJECT;

pub use self::fields::{Number, Picker, THUMBNAIL};
pub use self::sections::{ElementEdit, SectionHead};

mod fields;
mod sections;

/// What the user opened, closed and selected in an inspector.
#[derive(Default)]
pub struct InspectorView {
    /// The sections that are closed, by their place in the object, so that one closed on
    /// an object is closed on every other.
    closed: HashSet<String>,
    popup: Option<Popup>,
    /// The key selected in each gradient editor.
    pub(super) gradient_keys: HashMap<String, usize>,
    /// The key of a curve or a gradient that the user drags.
    pub(super) key_drag: Option<KeyDrag>,
    /// The list element a dragged one is over, and whether it goes after it.
    drop_mark: Option<(String, bool)>,
    /// The color dragged in the field with this id, which does not have it yet.
    color_draft: Option<(String, UiColor)>,
    /// How wide the inspector was in the last frame, if there was one.
    width: Option<f32>,
    /// The color last picked and the id of its field. The stored color has less of it
    /// at a low alpha, and nothing at alpha 0.
    picked_color: Option<(String, UiColor)>,
    /// The object that the user drags or drops, or the main one of several.
    dragged_object: Option<Uuid>,
}

/// The list, menu or popover that is open.
#[derive(Clone, Debug, PartialEq)]
struct Popup {
    id: String,
    at: UiPoint,
}

impl InspectorView {
    /// Begins to read `frame`, in which the inspector was `width` wide.
    pub fn read(&mut self, frame: &UiFrame, width: f32, selection: &Selection) {
        self.width = Some(width);
        self.drop_mark = None;
        let drag = frame.drag.as_ref();
        let drag = drag.filter(|it| it.value.kind == OBJECT && it.phase != DragPhase::Cancelled);
        let object = drag.and_then(|drag| drag.value.value.parse().ok());
        // A drag of a selected object takes all that are selected.
        self.dragged_object = object.map(|object| {
            let is_selected = selection.contains(SelectionType::GameObject, object);
            let main = selection.first(SelectionType::GameObject);
            main.filter(|_| is_selected).unwrap_or(object)
        });
    }

    fn width(&self) -> f32 {
        self.width.unwrap_or(INSPECTOR_WIDTH)
    }

    /// The width of the column with the names of the fields.
    fn name_width(&self) -> f32 {
        (self.width() * NAME_SHARE).clamp(LEAST_NAME_COLUMN, MOST_NAME_COLUMN)
    }

    /// The width left for a control beside the names.
    fn control_width(&self) -> f32 {
        self.width() - 2.0 * PANEL_MARGIN - self.name_width()
    }

    /// Where the popup `id` opened, while it is open.
    pub fn popup(&self, id: &str) -> Option<UiPoint> {
        let popup = self.popup.as_ref()?;
        (popup.id == id).then_some(popup.at)
    }

    pub fn open_popup(&mut self, id: String, at: UiPoint) {
        self.popup = Some(Popup { id, at });
    }

    pub fn close_popup(&mut self) {
        self.popup = None;
    }
}

/// Which of its two runs an inspector is in.
enum Pass<'a> {
    Build {
        ui: &'a UiContext,
        view: &'a InspectorView,
        elements: Vec<Element>,
    },
    Read {
        frame: &'a UiFrame,
        view: &'a mut InspectorView,
    },
}

/// The fields of an inspector, one under the other.
pub struct InspectorUi<'a> {
    pass: Pass<'a>,
    /// The id of the value at hand: that of the inspected thing and the way to the value.
    id: String,
    /// The length of the first part of `id`, which names the inspected thing.
    owner: usize,
    label: String,
    /// How far the names at hand are from those of the section.
    indent: f32,
    disabled: bool,
    /// The list element whose name comes next.
    handle: Option<sections::Handle>,
    /// Whether the control at hand is too wide to be beside its name.
    is_wide: bool,
    response: InspectorResponse,
}

impl<'a> InspectorUi<'a> {
    /// Builds the elements of the inspected thing `owner`, whose ids start with that.
    pub fn build(ui: &'a UiContext, view: &'a InspectorView, owner: String) -> Self {
        let elements = Vec::new();
        Self::new(Pass::Build { ui, view, elements }, owner)
    }

    /// Reads what the user did in `frame`, after [`InspectorView::read`].
    pub fn read(frame: &'a UiFrame, view: &'a mut InspectorView, owner: String) -> Self {
        Self::new(Pass::Read { frame, view }, owner)
    }

    fn new(pass: Pass<'a>, owner: String) -> Self {
        Self {
            pass,
            owner: owner.len(),
            id: owner,
            label: String::new(),
            indent: 0.0,
            disabled: false,
            handle: None,
            is_wide: false,
            response: InspectorResponse::NONE,
        }
    }

    pub fn into_elements(self) -> Vec<Element> {
        match self.pass {
            Pass::Build { elements, .. } => elements,
            Pass::Read { .. } => Vec::new(),
        }
    }

    /// The id of the value at hand.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The id of the `part` of the field at hand, such as its list.
    pub fn part(&self, part: &str) -> String {
        format!("{}:{part}", self.id)
    }

    /// The name of the field at hand.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The frame, while the inspector reads what the user did.
    pub fn frame(&self) -> Option<&'a UiFrame> {
        match &self.pass {
            Pass::Build { .. } => None,
            Pass::Read { frame, .. } => Some(frame),
        }
    }

    pub fn view(&self) -> &InspectorView {
        match &self.pass {
            Pass::Build { view, .. } => view,
            Pass::Read { view, .. } => view,
        }
    }

    /// The view, while the inspector reads what the user did.
    pub fn view_mut(&mut self) -> Option<&mut InspectorView> {
        match &mut self.pass {
            Pass::Build { .. } => None,
            Pass::Read { view, .. } => Some(view),
        }
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Puts the controls at hand below their name where fewer than `width` units are left
    /// beside it.
    pub fn needs(&mut self, width: f32) {
        self.is_wide = self.view().control_width() < width;
    }

    /// Adds the element that `make` returns, while the inspector builds.
    pub fn add(&mut self, make: impl FnOnce(&UiContext, &InspectorView) -> Element) {
        if let Pass::Build { ui, view, elements } = &mut self.pass {
            elements.push(make(ui, view));
        }
    }

    /// Runs `show` for the value `key` inside the one at hand, with the name `label`.
    pub fn value<R>(&mut self, key: &str, label: &str, show: impl FnOnce(&mut Self) -> R) -> R {
        let length = self.id.len();
        self.id.push('/');
        self.id.push_str(key);
        let label = std::mem::replace(&mut self.label, label.to_owned());
        let shown = show(self);
        self.label = label;
        self.id.truncate(length);
        shown
    }

    /// Runs `show`, whose fields the user cannot use while `disabled` is true.
    pub fn disabled_if<R>(&mut self, disabled: bool, show: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.disabled;
        self.disabled |= disabled;
        let shown = show(self);
        self.disabled = before;
        shown
    }

    /// The elements that `show` adds, in place of adding them here.
    pub fn elements_of(&mut self, show: impl FnOnce(&mut Self)) -> Vec<Element> {
        let mut outside = Vec::new();
        if let Pass::Build { elements, .. } = &mut self.pass {
            outside = std::mem::take(elements);
        }
        show(self);
        match &mut self.pass {
            Pass::Build { elements, .. } => std::mem::replace(elements, outside),
            Pass::Read { .. } => outside,
        }
    }

    /// Reports what a field did to its value.
    pub fn report(&mut self, response: InspectorResponse) {
        self.response |= response;
    }

    /// Reports that a value was changed at once, not over several frames.
    pub fn report_change(&mut self) {
        self.report(InspectorResponse::CHANGED);
    }

    /// What the fields did since this was last called.
    pub fn take_response(&mut self) -> InspectorResponse {
        std::mem::take(&mut self.response)
    }
}
