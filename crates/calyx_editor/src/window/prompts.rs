//! The questions the editor asks before it goes on: about a newer recovery save, and
//! about the unsaved changes of the open prefab and the open scene.

use calyx_engine::ui::{
    row, Dialog, EdgeInsets, Element, JustifyContent, Theme, UiContext, UiFrame, UiLength,
    WidgetLook,
};

use crate::actions::{EditorAction, RecoveryAnswer};
use crate::asset_open::SceneSwitchAnswer;
use crate::prefab_mode::PrefabPromptAnswer;
use crate::ui::theme::{action, quiet, title, DIALOG_MARGIN, DIALOG_MOTION, PROMPT_WIDTH};
use crate::ui::Screen;
use crate::EditorAppState;

/// A question, its text and the actions that answer it.
struct Prompt {
    id: &'static str,
    title: &'static str,
    lines: Vec<String>,
    /// The answers from left to right. The last is the one the editor suggests.
    answers: Vec<EditorAction>,
    /// The answer of Escape. Without one the user has to choose.
    cancel: Option<EditorAction>,
}

/// The id of the button that answers the prompt `prompt` with `answer`.
pub(super) fn answer_id(prompt: &str, answer: &EditorAction) -> String {
    format!("{prompt}/{}", answer.label())
}

/// The question that waits on an answer. One shows at a time.
fn open_prompt(state: &EditorAppState) -> Option<Prompt> {
    let session = &state.session;
    if let Some(recovery) = session.document.recovery() {
        return Some(Prompt {
            id: "recovery-prompt",
            title: "Recover the scene?",
            lines: vec![
                format!(
                    "A newer recovery save exists for {}.",
                    recovery.source_file.display()
                ),
                recovery.autosave_file.display().to_string(),
            ],
            answers: [RecoveryAnswer::Discard, RecoveryAnswer::Recover]
                .map(EditorAction::AnswerRecoveryPrompt)
                .to_vec(),
            cancel: None,
        });
    }
    let unsaved = |id, title, name: &str, question: &str, answers: [EditorAction; 3]| Prompt {
        id,
        title,
        lines: vec![format!("{name} has unsaved changes. {question}")],
        cancel: Some(answers[0].clone()),
        answers: answers.to_vec(),
    };
    if let Some(prefab) = session.prefab_mode.waits_on_answer() {
        return Some(unsaved(
            "prefab-prompt",
            "Save the prefab?",
            prefab.label(),
            "Save them to the prefab asset before closing it?",
            [
                PrefabPromptAnswer::Cancel,
                PrefabPromptAnswer::Discard,
                PrefabPromptAnswer::Save,
            ]
            .map(EditorAction::AnswerPrefabPrompt),
        ));
    }
    session.scene_switch.pending()?;
    Some(unsaved(
        "scene-prompt",
        "Save the scene?",
        &state.view.active_scene.scene_label(),
        "Save them before opening another scene?",
        [
            SceneSwitchAnswer::Cancel,
            SceneSwitchAnswer::Discard,
            SceneSwitchAnswer::Save,
        ]
        .map(EditorAction::AnswerScenePrompt),
    ))
}

/// Draws the question that waits on an answer, if one does.
#[derive(Default)]
pub(super) struct Prompts;

impl Prompts {
    /// The dialog of the open question.
    pub(super) fn dialog(&self, theme: &Theme, state: &EditorAppState) -> Option<Element> {
        let prompt = open_prompt(state)?;
        let lines = prompt
            .lines
            .iter()
            .map(|line| quiet(theme, line).width(UiLength::Fill).text_wrap(true));
        let last = prompt.answers.len() - 1;
        let answers = prompt.answers.iter().enumerate().map(|(index, answer)| {
            let look: WidgetLook = if index == last {
                theme.buttons.primary
            } else {
                theme.buttons.secondary
            };
            action(theme, answer.label())
                .id(answer_id(prompt.id, answer))
                .look(look)
        });
        let answers = row()
            .gap(theme.spacing.md)
            .width(UiLength::Fill)
            .padding(EdgeInsets {
                top: theme.spacing.sm,
                ..EdgeInsets::ZERO
            })
            .justify_content(JustifyContent::End)
            .children(answers);
        let dialog = Dialog::new(prompt.id)
            .closable(prompt.cancel.is_some())
            .build()
            .enter(DIALOG_MOTION)
            .leave(DIALOG_MOTION)
            .width(UiLength::Px(PROMPT_WIDTH))
            .padding(EdgeInsets::all(DIALOG_MARGIN))
            .gap(theme.spacing.lg)
            .child(title(theme, prompt.title))
            .children(lines)
            .child(answers);
        Some(dialog)
    }
}

impl Screen for Prompts {
    fn build(&self, _ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        row().children(self.dialog(theme, state))
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        let Some(prompt) = open_prompt(state) else {
            return;
        };
        let clicked = prompt
            .answers
            .into_iter()
            .find(|answer| frame.clicked(answer_id(prompt.id, answer)));
        let closed = prompt.cancel.filter(|_| frame.close_requested(prompt.id));
        if let Some(answer) = clicked.or(closed) {
            state.request(answer);
        }
    }
}
