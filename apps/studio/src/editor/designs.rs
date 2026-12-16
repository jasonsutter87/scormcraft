//! Change design: the slide on screen, laid out in every design
//! (`scormcraft_designs`), drawn live in the course's theme. Picking one
//! replaces the slide's layout in one undoable edit; its words, images and
//! buttons stay, and switching back is lossless.

use dioxus::prelude::*;
use scormcraft_designs::{Family, DESIGNS};
use scormcraft_edit::Op;

use super::dialog::Dialog;
use super::themes::TemplateThumb;
use super::ui::Ui;
use super::Doc;
use crate::i18n::tr;
use crate::trf;

/// Width of a design thumbnail.
const THUMB: f64 = 236.0;

/// Open the gallery for the slide on screen.
pub fn open(mut ui: Ui) {
    ui.design_gallery.set(true);
}

#[component]
pub fn DesignGallery() -> Element {
    let doc = use_context::<Doc>();
    let mut ui = use_context::<Ui>();
    let mut family = use_signal(|| doc.current_slide().map_or(Family::Title, |s| scormcraft_designs::suggested(&s)));
    let Some(slide) = doc.current_slide() else { return rsx! {} };
    let course = doc.course.read().clone();
    let current = scormcraft_designs::current(&slide);
    let close = move |_| ui.design_gallery.set(false);

    let shown: Vec<_> = DESIGNS.iter().filter(|d| d.family == family()).collect();
    let built: Vec<_> = shown
        .iter()
        .map(|d| (**d, scormcraft_designs::redesign(&slide, &course.theme, course.stage_size, d.id)))
        .collect();
    let refusal = built.iter().find_map(|(_, r)| r.as_ref().err().cloned());
    let version = doc.history.read().version();

    rsx! {
        Dialog { title: trf!("Change design · {name}", name = slide.base.name), wide: true, on_close: close,
            div { class: "design-head",
                div { class: "review-tabs", role: "tablist",
                    for f in [Family::Title, Family::Content] {
                        button {
                            key: "{f.label()}",
                            r#type: "button",
                            role: "tab",
                            "aria-selected": if family() == f { "true" } else { "false" },
                            onclick: move |_| family.set(f),
                            {tr(f.label())}
                            span { class: "review-badge", "{DESIGNS.iter().filter(|d| d.family == f).count()}" }
                        }
                    }
                }
                p { class: "studio-muted", {tr("Your text, images and buttons stay; only the layout changes. Undo puts it back.")} }
            }
            if let Some(why) = refusal {
                p { class: "studio-notice", role: "status", {trf!("This slide can't change design: {why}.", why = why)} }
            } else {
                div { class: "design-grid",
                    for (d, result) in built {
                        if let Ok(redesigned) = result {
                            button {
                                key: "{d.id}-{version}",
                                r#type: "button",
                                class: if current == Some(d.id) { "design-card current" } else { "design-card" },
                                "aria-label": tr(d.label),
                                onclick: move |_| {
                                    doc.edit(Op::ReplaceSlide { slide: redesigned.clone() }, None);
                                    doc.seal();
                                    doc.select(vec![]);
                                    ui.design_gallery.set(false);
                                },
                                TemplateThumb {
                                    slide: redesigned.clone(),
                                    theme: course.theme.clone(),
                                    fonts: course.fonts.clone(),
                                    components: course.components.clone(),
                                    stage: course.stage_size,
                                    width: THUMB,
                                }
                                span { class: "design-label",
                                    {tr(d.label)}
                                    if current == Some(d.id) { em { " · " {tr("current")} } }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
