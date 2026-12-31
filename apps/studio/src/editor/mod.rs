//! The course editor, laid out like PowerPoint: the ribbon on top, slide
//! thumbnails on the left, the canvas with notes and timeline below it, an
//! panels docked around the slide (see `dock`), and the status bar along the bottom.
//! All of it works on one shared document.
//!
//! Every change goes through [`Doc::edit`] as a `scormcraft_edit::Op`, so undo,
//! redo and saving see every edit. The course autosaves shortly after edits
//! stop, if it passes validation (otherwise the top bar says it can't); a save over someone else's newer revision
//! is refused and reported rather than overwriting their work.

pub(crate) mod a11y;
mod accessibility;
mod history;
#[cfg(not(any(feature = "desktop", feature = "try")))] // the page is on a server
mod publish;
pub(crate) mod group;
mod masters;
pub(crate) mod components;
mod objects;
mod phone_view;
pub(crate) mod popout;
mod about;
mod actions;
mod animation_pane;
mod backstage;
mod canvas;
pub(crate) mod color_fixes;
mod cues;
mod designs;
mod dialog;
mod dock;
mod effects;
mod find_replace;
mod save_theme;
mod sources;
mod spelling;
mod flow;
pub mod icons;
mod inspector;
mod interactions;
pub(crate) mod interface;
mod layers;
mod live;
mod notes;
mod playback;
mod player_content;
mod player_page;
mod player_questions;
mod player_skin;
mod pools;
mod question_file;
mod preview;
mod review;
#[cfg(feature = "desktop")]
mod review_document;
#[cfg(feature = "desktop")]
mod video;
#[cfg(feature = "desktop")]
mod review_file;
mod review_progress;
mod ribbon;
mod scripts;
mod simulation;
mod skin_editor;
mod slide_props;
mod styles;
mod statusbar;
mod translate;
mod story;
mod themes;
mod thumbnails;
mod timeline;
mod timing;
mod triggers;
mod ui;
mod variables;
mod voiceover;

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::{Course, Slide};
use scormcraft_core::{Id, Issue, Validate};
use scormcraft_edit::{History, Op};

pub(crate) use inspector::UploadButton;
pub(crate) use ribbon::{MenuItem, PopoverMenu};
pub(crate) use dialog::Dialog;
pub(crate) use review_progress::{percent, ProgressBar};
pub(crate) use icons::Icon;

use crate::i18n::tr;
use crate::trf;
use crate::{api, Session};

/// Whether the author is typing somewhere: a text field or an editable box has focus.
#[cfg(feature = "desktop")]
const TYPING_JS: &str = "const e = document.activeElement; return !!(e && (e.isContentEditable || e.tagName === 'INPUT' || e.tagName === 'TEXTAREA' || e.tagName === 'SELECT'));";

/// How long edits must pause before an autosave.
const AUTOSAVE_MS: u32 = 1500;
/// Autosaves put off by unbroken editing before one is made anyway.
const SAVE_ANYWAY: u32 = 6;
/// How many times others are given to save their own edits.
const SAVE_FOR_OTHERS: u32 = 3;

#[derive(Debug, Clone, PartialEq)]
pub enum SaveState {
    Saved,
    Unsaved,
    Saving,
    /// The course has problems (see `Doc::issues`) and can't be saved until
    /// they are fixed. Any edit sets `Unsaved` again, and the next save
    /// attempt checks again.
    Blocked,
    /// Someone else saved a newer revision.
    Conflict { current: u64 },
    Failed(String),
}

/// The open document and the editor's selection.
#[derive(Clone, Copy)]
pub struct Doc {
    pub course: Signal<Arc<Course>>,
    pub history: Signal<History>,
    pub revision: Signal<u64>,
    /// `history.version()` at the last successful save.
    pub saved_version: Signal<u64>,
    pub save: Signal<SaveState>,
    pub slide: Signal<Id>,
    /// The layer being edited, if any (read it through
    /// `Doc::active_layer`, which checks it is on the current slide).
    pub layer: Signal<Option<Id>>,
    pub selection: Signal<Vec<Id>>,
    pub tenant: Signal<Id>,
    pub last_error: Signal<Option<String>>,
    pub previewing: Signal<bool>,
    /// The language being edited, when not the course's own. Read it
    /// through `Doc::locale`, which checks the course still has it.
    pub edit_locale: Signal<Option<String>>,
    /// Set while this is a component or master being edited on its own (see
    /// `sources.rs`), not a course: it is never saved.
    pub source: Option<sources::SourceKind>,
    /// The others who edit this course; `None` for a source.
    pub live: Option<live::Live>,
}

impl Doc {
    /// Apply an edit. Coalesce consecutive edits to the same thing (a drag,
    /// typing in one field) under one key so they undo together.
    pub fn edit(mut self, op: Op, coalesce: Option<&str>) -> bool {
        if !self.may_apply(|| Some(op.clone())) {
            return false;
        }
        let mut course = self.course.write();
        let result = self.history.write().apply(Arc::make_mut(&mut course), op, coalesce);
        drop(course);
        match result {
            Ok(()) => {
                self.last_error.set(None);
                self.mark_dirty();
                true
            }
            Err(e) => {
                self.last_error.set(Some(e.to_string()));
                false
            }
        }
    }

    /// Whether an edit leaves alone what others are working on.
    fn may_apply(self, op: impl FnOnce() -> Option<Op>) -> bool {
        let Some(live) = self.live else { return true };
        let course = self.course.peek().clone();
        live.allows(self, &course, || {
            let mut next = (*course).clone();
            scormcraft_edit::apply(&mut next, op()?).ok()?;
            Some(next)
        })
    }

    /// End a coalescing run (pointer up, field blur).
    pub fn seal(mut self) {
        self.history.write().seal();
    }

    pub fn undo(mut self) {
        if !self.may_apply(|| self.history.peek().next(false).cloned()) {
            return;
        }
        let mut course = self.course.write();
        let r = self.history.write().undo(Arc::make_mut(&mut course));
        drop(course);
        self.after_history(r);
    }

    pub fn redo(mut self) {
        if !self.may_apply(|| self.history.peek().next(true).cloned()) {
            return;
        }
        let mut course = self.course.write();
        let r = self.history.write().redo(Arc::make_mut(&mut course));
        drop(course);
        self.after_history(r);
    }

    fn after_history(mut self, r: scormcraft_edit::ops::Result<bool>) {
        match r {
            Ok(true) => {
                self.mark_dirty();
                self.fix_selection();
            }
            Ok(false) => {}
            Err(e) => self.last_error.set(Some(e.to_string())),
        }
    }

    fn mark_dirty(mut self) {
        if !matches!(*self.save.peek(), SaveState::Conflict { .. }) {
            self.save.set(SaveState::Unsaved);
        }
        if let Some(live) = self.live {
            live.edited();
        }
    }

    pub fn dirty(&self) -> bool {
        self.history.read().version() != *self.saved_version.read()
    }

    /// Keep the selection pointing at things that still exist.
    pub fn fix_selection(mut self) {
        let course = self.course.read().clone();
        if course.find_slide(&self.slide.peek()).is_none() {
            if let Some(first) = course.slides().next() {
                self.slide.set(first.id().clone());
            }
        }
        let keep: Vec<Id> =
            self.selection.peek().iter().filter(|id| scormcraft_edit::find_block(&course, id).is_some()).cloned().collect();
        if keep != *self.selection.peek() {
            self.selection.set(keep);
        }
    }

    pub fn current_slide(&self) -> Option<Slide> {
        self.course.read().find_slide(&self.slide.read()).cloned()
    }

    pub fn select(mut self, ids: Vec<Id>) {
        self.selection.set(ids);
    }

    /// The language text is read and written in: the one picked in the
    /// status bar, or the course's own.
    pub fn locale(&self) -> String {
        let course = self.course.read();
        match &*self.edit_locale.read() {
            Some(l) if course.metadata.supported_locales.iter().any(|s| s.as_str() == l) => l.clone(),
            _ => course.metadata.language.to_string(),
        }
    }

    pub fn issues(&self) -> Vec<Issue> {
        self.course.read().check().err().map(|e| e.0).unwrap_or_default()
    }

    /// Whether the course passes validation. If not, says so in the save
    /// state, so the author sees why nothing is being saved.
    fn can_save(mut self) -> bool {
        let valid = self.course.peek().check().is_ok();
        if !valid {
            self.save.set(SaveState::Blocked);
        }
        valid
    }

    pub async fn save_now(mut self) {
        if self.source.is_some() {
            return;
        }
        if matches!(*self.save.peek(), SaveState::Saving | SaveState::Conflict { .. }) {
            return;
        }
        match self.live.map(|l| (l, l.way())) {
            Some((live, live::Way::Together)) => return live.save_together(self).await,
            Some((_, live::Way::Later)) => return,
            _ => {}
        }
        if !self.can_save() {
            return;
        }
        let version = self.history.peek().version();
        let course = self.course.peek().clone();
        let (tenant, revision) = (self.tenant.peek().clone(), *self.revision.peek());
        self.save.set(SaveState::Saving);
        match api::save_course(&tenant, &course.id, revision, &course, None).await {
            Ok(saved) => {
                if let Some(live) = self.live {
                    live.saved_alone(course.clone(), saved.revision);
                }
                self.revision.set(saved.revision);
                self.saved_version.set(version);
                let still_dirty = self.history.peek().version() != version;
                self.save.set(if still_dirty { SaveState::Unsaved } else { SaveState::Saved });
            }
            // Someone else's changes to other things and these go together.
            Err(e) if e.status == 409 && cfg!(not(feature = "desktop")) && self.live.is_some() => {
                self.save.set(SaveState::Unsaved);
                let live = self.live.expect("just asked");
                if let Err(e) = live.move_on(self).await {
                    self.save.set(SaveState::Failed(e.describe()));
                }
            }
            Err(e) if e.status == 409 => {
                self.save.set(SaveState::Conflict { current: e.body.current_revision.unwrap_or(revision) })
            }
            Err(e) => self.save.set(SaveState::Failed(e.describe())),
        }
    }
}

#[component]
pub fn EditorPage(course_id: Id) -> Element {
    let session = use_context::<Session>();
    let Some(tenant) = session.tenant.read().clone() else {
        return rsx! { div { class: "studio-empty", {tr("No organisation selected.")} } };
    };
    let tid = tenant.id.clone();
    let cid = course_id.clone();
    let loaded = use_resource(move || {
        let (tid, cid) = (tid.clone(), cid.clone());
        async move { api::get_course(&tid, &cid).await }
    });
    match &*loaded.read_unchecked() {
        None => rsx! { div { class: "studio-empty", {tr("Opening course…")} } },
        Some(Err(e)) => rsx! { div { class: "studio-empty", role: "alert", {trf!("Couldn't open this course: {error}", error = e.describe())} } },
        Some(Ok(rec)) => rsx! {
            Workspace { tenant: tenant.id.clone(), course: Arc::new(rec.course.clone()), revision: rec.revision }
        },
    }
}

#[component]
fn Workspace(tenant: Id, course: Arc<Course>, revision: u64) -> Element {
    let live = live::use_state(&course, revision);
    let first_slide = course.slides().next().map(|s| s.id().clone()).expect("a valid course has a slide");
    let doc = Doc {
        course: use_signal(|| course.clone()),
        history: use_signal(History::default),
        revision: use_signal(|| revision),
        saved_version: use_signal(|| 0),
        save: use_signal(|| SaveState::Saved),
        slide: use_signal(|| first_slide),
        layer: use_signal(|| None),
        selection: use_signal(Vec::new),
        tenant: use_signal(|| tenant.clone()),
        last_error: use_signal(|| None),
        previewing: use_signal(|| false),
        edit_locale: use_signal(|| None),
        source: None,
        live: Some(live),
    };
    use_context_provider(|| doc);
    use_context_provider(themes::Packs::new);
    live::use_live(doc, live);

    // Autosave once edits pause, if the course is valid.
    use_future(move || async move {
        let mut seen = doc.history.peek().version();
        let mut waited = 0;
        loop {
            scormcraft_platform::sleep(AUTOSAVE_MS).await;
            let now = doc.history.peek().version();
            let quiet = now == seen;
            seen = now;
            let own = doc.dirty() && *doc.save.peek() == SaveState::Unsaved;
            // Together, someone may never pause: then it is saved now and then.
            let together = matches!(live.way(), live::Way::Together);
            waited = if (own && !quiet) || live.unsaved() { waited + 1 } else { 0 };
            if own && (quiet || (together && waited >= SAVE_ANYWAY)) {
                doc.save_now().await;
                waited = 0;
            } else if !own && waited >= SAVE_FOR_OTHERS && *doc.save.peek() == SaveState::Saved {
                // Whoever made these edits hasn't saved them: they may be gone.
                live.save_together(doc).await;
                waited = 0;
            }
        }
    });

    // Desktop: an AI assistant saved this course over its connection
    // (`desktop::bridge`). With nothing unsaved here, show its version;
    // with unsaved edits, say so as a conflict rather than overwrite either.
    #[cfg(feature = "desktop")]
    use_future(move || async move {
        let mut doc = doc;
        loop {
            scormcraft_platform::sleep(1000).await;
            let id = doc.course.peek().id.clone();
            let Some(rev) = crate::desktop::bridge::external_revision(&id) else { continue };
            if rev <= *doc.revision.peek() || matches!(*doc.save.peek(), SaveState::Saving | SaveState::Conflict { .. }) {
                continue;
            }
            // Typing in a text box (on the slide or in a panel) isn't in the
            // document until the box is left: wait for that, then decide.
            if scormcraft_platform::eval::<bool>(TYPING_JS).await.unwrap_or(true) {
                continue;
            }
            if doc.dirty() {
                doc.save.set(SaveState::Conflict { current: rev });
                continue;
            }
            let tenant = doc.tenant.peek().clone();
            if let Ok(rec) = api::get_course(&tenant, &id).await {
                if doc.dirty() || rec.revision <= *doc.revision.peek() {
                    continue;
                }
                // One undoable step: ⌘Z takes the assistant's change back (and
                // the autosave then saves that as a new revision).
                let applied = {
                    let mut course = doc.course.write();
                    let r = doc.history.write().apply(Arc::make_mut(&mut course), Op::ReplaceCourse { course: Box::new(rec.course.clone()) }, None);
                    r.is_ok()
                };
                if !applied {
                    doc.course.set(Arc::new(rec.course));
                    doc.history.set(History::default());
                }
                doc.seal();
                doc.revision.set(rec.revision);
                doc.saved_version.set(doc.history.peek().version());
                doc.save.set(SaveState::Saved);
                doc.fix_selection();
            }
        }
    });

    let ui = use_context_provider(ui::Ui::new);
    use_context_provider(|| scormcraft_render::components::StatePreview(ui.state_preview));
    interface::use_sync(ui);
    spelling::use_language(doc, ui);
    review::use_review(doc, ui);
    playback::use_playback(doc, ui);
    // Pop-out windows go with the editor.
    use_drop(move || popout::dock_all(ui));

    dock::use_layout(ui);

    // The canvas and the like take the language once, when made: they are made
    // anew when another is picked.
    let locale = use_memo(move || doc.locale());
    // The Classic skin lays the editor out like an Office app, with a ribbon;
    // the others have a floating toolbar.
    let office = ribbon::is_office();
    let simple = interface::simple();
    let show = move |p| interface::pane_visible(p, simple);
    if let Some(source) = (ui.source)() {
        return rsx! { sources::SourceEditor { source } };
    }
    rsx! {
        div {
            class: if office { "editor office" } else { "editor" },
            onkeydown: move |e| shortcuts(doc, ui, e),
            if office {
                ribbon::OfficeTop {}
                ribbon::DocTabs {}
            } else {
                ribbon::Ribbon {}
            }
            div { id: dock::MAIN_ID, class: "editor-main",
                onpointermove: move |e| dock::follow(ui, &e),
                onpointerup: move |_| dock::release(ui),
                onpointercancel: move |_| { dock::cancel_drag(ui); },
                dock::DockArea { side: dock::Side::Left }
                div { class: "editor-center",
                    dock::DockArea { side: dock::Side::Top }
                    interface::AdvancedNotice {}
                    if (ui.phone_view)() {
                        for l in [locale()] { phone_view::PhoneCanvas { key: "{l}" } }
                    } else {
                        for l in [locale()] { canvas::Canvas { key: "{l}" } }
                    }
                    dock::DockArea { side: dock::Side::Bottom }
                }
                dock::DockArea { side: dock::Side::Right }
                if office && show(interface::Pane::Story) && (ui.story)() {
                    for l in [locale()] { story::StoryView { key: "{l}" } }
                }
                dock::Floats {}
            }
            statusbar::StatusBar { on_issues: move |_| { let mut b = ui.backstage; b.set(true); } }
            if (ui.backstage)() {
                backstage::Backstage {}
            }
            if !office && show(interface::Pane::Story) && (ui.story)() {
                for l in [locale()] { story::StoryView { key: "{l}" } }
            }
            live::ChatWindows {}
            slide_props::SlideProps {}
            layers::LayerProps {}
            voiceover::VoiceoverDialog {}
            if (doc.previewing)() {
                preview::Preview {}
            }
            if (ui.design_gallery)() {
                designs::DesignGallery {}
            }
            if (ui.pool_dialog)() {
                pools::PoolDialog {}
            }
            if (ui.question_file)() {
                question_file::QuestionFileDialog {}
            }
            if (ui.scripts_dialog)() {
                scripts::ScriptsDialog {}
            }
            if (ui.simulation)() {
                simulation::SimulationDialog {}
            }
            triggers::TriggerOverlays {}
            if (ui.spelling_dialog)() {
                spelling::CheckSpelling {}
            }
            if (ui.find_dialog)() {
                find_replace::FindReplace {}
            }
            if (ui.save_theme)() {
                save_theme::SaveThemeDialog {}
            }
            if (ui.masters_dialog)() {
                sources::MastersDialog {}
            }
            if (ui.about_dialog)() {
                about::AboutDialog {}
            }
        }
    }
}

/// Editor-wide keyboard shortcuts. Typing in a field never triggers them:
/// those keys are handled where they originate and don't reach here.
fn shortcuts(mut doc: Doc, mut ui: ui::Ui, e: KeyboardEvent) {
    let cmd = e.modifiers().meta() || e.modifiers().ctrl();
    match e.key() {
        // F5 plays from the beginning, Shift+F5 from this slide, as in PowerPoint.
        Key::F5 => {
            e.prevent_default();
            ui.preview_from.set(e.modifiers().shift().then(|| doc.slide.peek().clone()));
            doc.previewing.set(true);
        }
        Key::Escape if dock::cancel_drag(ui) => {}
        // The innermost thing open closes first: the slide show, dialogs, then Story View.
        Key::Escape if *doc.previewing.peek() => doc.previewing.set(false),
        Key::Escape if *ui.voiceover.peek() => ui.voiceover.set(false),
        Key::Escape if *ui.design_gallery.peek() => ui.design_gallery.set(false),
        Key::Escape if ui.slide_props.peek().is_some() => ui.slide_props.set(None),
        Key::Escape if ui.layer_props.peek().is_some() => ui.layer_props.set(None),
        Key::Escape if *ui.story.peek() => ui.story.set(false),
        Key::Escape if ui.panel.peek().is_some() => ui.panel.set(None),
        // Cmd/Ctrl+Shift+T, or Alt+Shift+T where the browser keeps the first.
        Key::Character(c) if (cmd && e.modifiers().shift() && c.eq_ignore_ascii_case("t")) => {
            e.prevent_default();
            if !interface::simple() { triggers::toggle_pane(ui) }
        }
        _ if e.modifiers().alt() && e.modifiers().shift() && e.code() == Code::KeyT => {
            e.prevent_default();
            if !interface::simple() { triggers::toggle_pane(ui) }
        }
        Key::Character(c) if cmd && c.eq_ignore_ascii_case("z") => {
            e.prevent_default();
            if e.modifiers().shift() { doc.redo() } else { doc.undo() }
        }
        Key::Character(c) if cmd && c.eq_ignore_ascii_case("y") => {
            e.prevent_default();
            doc.redo();
        }
        Key::Character(c) if cmd && c.eq_ignore_ascii_case("g") => {
            e.prevent_default();
            if e.modifiers().shift() { actions::ungroup_selected(doc) } else { actions::group_selected(doc) }
        }
        // Ctrl+H is Replace on Windows and Linux; ⌘H hides the app on a Mac.
        Key::Character(c) if (cmd && c.eq_ignore_ascii_case("f")) || (e.modifiers().ctrl() && c.eq_ignore_ascii_case("h")) => {
            e.prevent_default();
            ui.find_dialog.set(true);
        }
        Key::F7 => {
            e.prevent_default();
            ui.spelling_dialog.set(true);
        }
        Key::Character(c) if cmd && c.eq_ignore_ascii_case("s") => {
            e.prevent_default();
            spawn(doc.save_now());
        }
        _ => {}
    }
}
