//! How the last package is going or went, at the end of the Package page.

use calyx_engine::ui::{
    column, row, text, AlignItems, CornerRadius, EdgeInsets, Element, ScrollArea, Theme, UiFrame,
    UiLength,
};

use super::press;
use crate::actions::EditorAction;
use crate::packager::Package;
use crate::packaging::{Packaged, Run};
use crate::ui::theme::{caption, quiet, strong, CANVAS};

const OPEN_FOLDER: &str = "settings/open-folder";
const COPY: &str = "settings/copy-output";

/// The height an error and the names of the assets left out scroll in.
const OUTPUT_HEIGHT: f32 = 130.0;

/// The status of `run`, or nothing before the first package.
pub(super) fn package_status(theme: &Theme, run: &Run) -> Option<Element> {
    let wrapped = |line: Element| line.width(UiLength::Fill).text_wrap(true);
    let error = |message: &str| text(message).text_color(theme.buttons.destructive.resting.text);
    let status = column().width(UiLength::Fill).gap(theme.spacing.md);
    let status = match run {
        Run::None => return None,
        Run::Running { step, .. } => status.child(wrapped(quiet(theme, format!("{step}...")))),
        Run::Failed(output) => status.children([
            heading(
                theme,
                error("Packaging failed"),
                [press(theme, COPY, "Copy")],
            ),
            // Cargo prints warnings before the errors, so it starts at the end.
            lines(theme, "settings/error", output, true),
        ]),
        Run::Finished(Packaged { package, zip }) => {
            let Package { folder, left_out } = package;
            let done = strong(theme, "Packaged");
            let open = press(theme, OPEN_FOLDER, "Open folder");
            let place = wrapped(quiet(theme, folder.display().to_string()));
            let zip = zip.as_ref().map(|zip| match zip {
                Ok(zip) => wrapped(quiet(theme, format!("Zipped to {}", zip.display()))),
                Err(message) => wrapped(error(message)),
            });
            let left_out = (!left_out.is_empty()).then(|| {
                let count = match left_out.len() {
                    1 => "Left out 1 asset that nothing uses:".to_owned(),
                    count => format!("Left out {count} assets that nothing uses:"),
                };
                let names = lines(theme, "settings/left-out", &left_out.join("\n"), false);
                [caption(theme, count), names]
            });
            status
                .child(heading(theme, done, [open]))
                .child(place)
                .children(zip)
                .children(left_out.into_iter().flatten())
        }
    };
    Some(status)
}

/// What the buttons of the status ask for.
pub(super) fn clicked(frame: &UiFrame, run: &Run) -> Option<EditorAction> {
    match run {
        Run::Failed(output) if frame.clicked(COPY) => Some(EditorAction::CopyText(output.clone())),
        Run::Finished(packaged) if frame.clicked(OPEN_FOLDER) => {
            Some(EditorAction::OpenFolder(packaged.package.folder.clone()))
        }
        _ => None,
    }
}

/// How it went, with buttons at the right.
fn heading(theme: &Theme, name: Element, buttons: [Element; 1]) -> Element {
    row()
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .align_items(AlignItems::Center)
        .child(name.width(UiLength::Fill))
        .children(buttons)
}

/// `value` in a box that scrolls and starts at its end with `from_end`.
fn lines(theme: &Theme, id: &str, value: &str, from_end: bool) -> Element {
    let area = ScrollArea::new(id);
    let area = if from_end { area.stick_to_end() } else { area };
    let value = caption(theme, value)
        .width(UiLength::Fill)
        .text_wrap(true)
        .padding(EdgeInsets::all(theme.spacing.md));
    area.build()
        .width(UiLength::Fill)
        .max_height(UiLength::Px(OUTPUT_HEIGHT))
        .background(CANVAS)
        .radius(CornerRadius::all(theme.corners.sm))
        .child(value)
}
