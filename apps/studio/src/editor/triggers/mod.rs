//! Triggers: what happens on a slide, written the way a course designer
//! says it. "Jump to slide Results, when the user clicks Button 1, if score
//! is at least 80."
//!
//! The pure parts (names, sentences, grouping, list edits, checks, the
//! variable reference scan) have their own modules and plain Rust tests.
//! The pane lists a slide's triggers; the editor dialog builds one; the
//! variables manager in `editor::variables` shares the pickers and the
//! reference scan. Every change is an op, so undo and redo cover it.

mod action_fields;
mod all;
mod condition_fields;
mod editor;
mod event_fields;
mod kinds;
mod lookup;
mod model;
mod pane;
mod pick;
mod refs;
mod sentence;

#[cfg(test)]
pub(crate) use lookup::fixture;

use dioxus::prelude::*;
use scormcraft_core::schema::Trigger;
use scormcraft_core::Id;

pub use all::Filter;
pub use pane::TriggersPane;
pub use pick::{Opt, Select, ValueField};
pub use refs::{check_name, default_for, delete_ops, missing_learner_variables, missing_score_variables, new_variable, places_of, usage_of, Usage};
pub use model::{comparisons_for, type_name};
pub use condition_fields::{op_key, op_label};

use super::ui::Ui;
use super::variables::VariablesDialog;

/// A trigger being edited in the dialog. The dialog works on its own copy
/// of the trigger and saves it on OK.
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerDraft {
    /// The slide the trigger belongs to.
    pub slide: Id,
    pub trigger: Trigger,
    /// Added to the slide on OK, rather than replacing one.
    pub is_new: bool,
    /// The block selected on the canvas when the dialog opened.
    pub selected: Option<Id>,
}

/// The dialogs the Triggers pane and the toolbar open.
#[component]
pub fn TriggerOverlays() -> Element {
    let mut ui = use_context::<Ui>();
    rsx! {
        // Under the editor, which opens over it to change one of its triggers.
        if (ui.trigger_list)() {
            all::AllTriggers {}
        }
        if let Some(draft) = (ui.trigger_editor)() {
            editor::TriggerEditor { key: "{draft.trigger.id}", draft }
        }
        if (ui.variables_dialog)() {
            VariablesDialog { on_close: move |_| ui.variables_dialog.set(false) }
        }
    }
}

/// Show or hide the Triggers pane.
pub fn toggle_pane(ui: Ui) {
    ui.toggle(super::dock::PanelId::Triggers);
}
