//! Flow layout in the Format pane: a container's Layout section (direction,
//! gap, padding, alignment, columns) and, for a block inside a row, column
//! or grid, its Sizing section (hug, fill or a fixed size, limits, growth).
//! Every field is a typed control; nothing is a free CSS string.

use dioxus::prelude::*;
use scormcraft_core::schema::{
    Block, BlockKind, ContainerLayout, FlowAlign, FlowItem, FlowJustify, Sides, Sizing, Track, MAX_FLOW_PX,
};

use super::block::{chosen, setter, Options};
use super::fields::{Check, NumberField};
use crate::editor::flow as model;
use crate::editor::Doc;
use crate::i18n::{mark, tr};

const MAX_GAP: f64 = 200.0;
const MAX_PADDING: f64 = 500.0;

const LAYOUTS: &Options<ContainerLayout> = &[
    (ContainerLayout::Free, "free", mark("Free (positioned)")),
    (ContainerLayout::Row, "row", mark("Row")),
    (ContainerLayout::Column, "column", mark("Column")),
    (ContainerLayout::Grid, "grid", mark("Grid")),
];

const ALIGNS: &Options<FlowAlign> = &[
    (FlowAlign::Start, "start", mark("Start")),
    (FlowAlign::Center, "center", mark("Centre")),
    (FlowAlign::End, "end", mark("End")),
    (FlowAlign::Stretch, "stretch", mark("Stretch")),
    (FlowAlign::Baseline, "baseline", mark("Baseline")),
];

const JUSTIFYS: &Options<FlowJustify> = &[
    (FlowJustify::Start, "start", mark("Start")),
    (FlowJustify::Center, "center", mark("Centre")),
    (FlowJustify::End, "end", mark("End")),
    (FlowJustify::SpaceBetween, "space-between", mark("Space between")),
    (FlowJustify::SpaceAround, "space-around", mark("Space around")),
    (FlowJustify::SpaceEvenly, "space-evenly", mark("Space evenly")),
];

/// A container's layout fields, borrowed together.
struct Stack<'a> {
    layout: &'a mut ContainerLayout,
    padding: &'a mut f64,
    gap: &'a mut Option<f64>,
    row_gap: &'a mut Option<f64>,
    column_gap: &'a mut Option<f64>,
    sides: &'a mut Option<Sides>,
    align: &'a mut Option<FlowAlign>,
    justify: &'a mut Option<FlowJustify>,
    wrap: &'a mut bool,
    columns: &'a mut Option<Vec<Track>>,
    clip: &'a mut bool,
}

fn stack(x: &mut Block) -> Option<Stack<'_>> {
    let BlockKind::Container {
        layout, padding, gap, row_gap, column_gap, padding_sides, align, justify, wrap, columns, clip_content, ..
    } = &mut x.kind
    else {
        return None;
    };
    Some(Stack { layout, padding, gap, row_gap, column_gap, sides: padding_sides, align, justify, wrap, columns, clip: clip_content })
}

#[component]
pub(super) fn LayoutSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let BlockKind::Container { layout, gutter, padding, gap, row_gap, column_gap, padding_sides, align, justify, wrap, columns, clip_content, .. } =
        &block.kind
    else {
        return rsx! {};
    };
    let (layout, flow) = (*layout, layout.is_flow());
    let grid = layout == ContainerLayout::Grid;
    let done = move |_| doc.seal();
    let sides = *padding_sides;
    // What a grid uses when it sets no gap of its own.
    let base_gap = gap.unwrap_or(if grid { *gutter } else { 0.0 });
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Layout")} }
            label { class: "studio-field wide",
                span { {tr("Arrange children")} }
                select {
                    onchange: setter(doc, &block, "layout", |x, e: FormEvent| {
                        let next = chosen(LAYOUTS, &e.value());
                        if let Some(s) = stack(x) {
                            // A grid needs columns to be useful; start with three.
                            if next == ContainerLayout::Grid && s.columns.is_none() {
                                *s.columns = Some(vec![Track::Fr(1.0); 3]);
                            }
                            *s.layout = next;
                        }
                    }),
                    for (k, v, l) in LAYOUTS {
                        option { key: "{v}", value: *v, selected: *k == layout, {tr(l)} }
                    }
                }
            }
            if flow {
                div { class: "studio-grid",
                    NumberField { label: if grid { tr("Gap") } else { tr("Gap between") }, value: base_gap, on_done: done,
                        on_change: setter(doc, &block, "gap", |x, v: f64| if let Some(s) = stack(x) { *s.gap = Some(v.clamp(0.0, MAX_GAP)) }) }
                    if grid {
                        NumberField { label: tr("Row gap"), value: row_gap.unwrap_or(base_gap), on_done: done,
                            on_change: setter(doc, &block, "rowGap", |x, v: f64| if let Some(s) = stack(x) { *s.row_gap = Some(v.clamp(0.0, MAX_GAP)) }) }
                        NumberField { label: tr("Column gap"), value: column_gap.unwrap_or(base_gap), on_done: done,
                            on_change: setter(doc, &block, "columnGap", |x, v: f64| if let Some(s) = stack(x) { *s.column_gap = Some(v.clamp(0.0, MAX_GAP)) }) }
                    }
                    NumberField { label: tr("Padding"), value: padding_sides.map_or(*padding, |s| s.top), on_done: done,
                        on_change: setter(doc, &block, "padding", |x, v: f64| if let Some(s) = stack(x) {
                            // One value for every side, so the per-side padding goes.
                            *s.padding = v.clamp(0.0, MAX_PADDING);
                            *s.sides = None;
                        }) }
                }
                Check { label: tr("Padding per side"), value: sides.is_some(),
                    on_change: setter(doc, &block, "paddingSides", |x, on: bool| if let Some(s) = stack(x) {
                        *s.sides = on.then(|| {
                            let p = *s.padding;
                            Sides { top: p, right: p, bottom: p, left: p }
                        });
                    }) }
                if let Some(sd) = sides {
                    div { class: "studio-grid",
                        NumberField { label: tr("Top"), value: sd.top, on_done: done,
                            on_change: setter(doc, &block, "paddingSides.top", |x, v: f64| side(x, |s| s.top = v)) }
                        NumberField { label: tr("Right"), value: sd.right, on_done: done,
                            on_change: setter(doc, &block, "paddingSides.right", |x, v: f64| side(x, |s| s.right = v)) }
                        NumberField { label: tr("Bottom"), value: sd.bottom, on_done: done,
                            on_change: setter(doc, &block, "paddingSides.bottom", |x, v: f64| side(x, |s| s.bottom = v)) }
                        NumberField { label: tr("Left"), value: sd.left, on_done: done,
                            on_change: setter(doc, &block, "paddingSides.left", |x, v: f64| side(x, |s| s.left = v)) }
                    }
                }
                div { class: "studio-grid",
                    label { class: "studio-field",
                        span { {tr("Align")} }
                        select {
                            onchange: setter(doc, &block, "align", |x, e: FormEvent| if let Some(s) = stack(x) { *s.align = Some(chosen(ALIGNS, &e.value())) }),
                            for (k, v, l) in ALIGNS {
                                // A grid stretches its cells unless told otherwise.
                                option { key: "{v}", value: *v, selected: *k == align.unwrap_or(if grid { FlowAlign::Stretch } else { FlowAlign::Start }), {tr(l)} }
                            }
                        }
                    }
                    label { class: "studio-field",
                        span { {tr("Justify")} }
                        select {
                            onchange: setter(doc, &block, "justify", |x, e: FormEvent| if let Some(s) = stack(x) { *s.justify = Some(chosen(JUSTIFYS, &e.value())) }),
                            for (k, v, l) in JUSTIFYS {
                                option { key: "{v}", value: *v, selected: *k == justify.unwrap_or_default(), {tr(l)} }
                            }
                        }
                    }
                }
                if grid {
                    TracksField { block: block.clone(), tracks: columns.clone() }
                } else {
                    Check { label: tr("Wrap onto new lines"), value: *wrap,
                        on_change: setter(doc, &block, "wrap", |x, v: bool| if let Some(s) = stack(x) { *s.wrap = v }) }
                }
                Check { label: tr("Clip content to the box"), value: *clip_content,
                    on_change: setter(doc, &block, "clipContent", |x, v: bool| if let Some(s) = stack(x) { *s.clip = v }) }
            }
        }
    }
}

/// Change one side of the per-side padding, within bounds.
fn side(x: &mut Block, f: impl FnOnce(&mut Sides)) {
    if let Some(Stack { sides: Some(sd), .. }) = stack(x) {
        f(sd);
        for v in [&mut sd.top, &mut sd.right, &mut sd.bottom, &mut sd.left] {
            *v = v.clamp(0.0, MAX_PADDING);
        }
    }
}

/// Grid columns typed as `1fr 2fr 240px auto`. Text that isn't a list of
/// tracks is flagged and not applied.
#[component]
fn TracksField(block: Block, tracks: Option<Vec<Track>>) -> Element {
    let doc = use_context::<Doc>();
    let shown = tracks.as_deref().map(model::format_tracks).unwrap_or_default();
    let mut text = use_signal(|| shown.clone());
    let valid = model::parse_tracks(&text()).is_some();
    let set = setter(doc, &block, "columns", |x, t: Vec<Track>| if let Some(s) = stack(x) { *s.columns = Some(t) });
    let mut set = set;
    rsx! {
        label { class: "studio-field wide",
            span { {tr("Columns (1fr 2fr 240px auto)")} }
            input {
                r#type: "text",
                class: if valid { "" } else { "invalid" },
                "aria-invalid": if valid { "false" } else { "true" },
                value: "{text}",
                oninput: move |e| {
                    text.set(e.value());
                    if let Some(t) = model::parse_tracks(&e.value()) {
                        set(t);
                    }
                },
                onblur: move |_| {
                    doc.seal();
                    // Settle on what was applied.
                    if !valid {
                        text.set(shown.clone());
                    }
                },
                onkeydown: move |e| e.stop_propagation(),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Sizing
// ---------------------------------------------------------------------------

const MODES: &[(&str, &str)] = &[("fixed", mark("Fixed")), ("hug", mark("Hug contents")), ("fill", mark("Fill space"))];

fn mode_of(s: Sizing) -> &'static str {
    match s {
        Sizing::Fixed(_) => "fixed",
        Sizing::Hug => "hug",
        Sizing::Fill => "fill",
    }
}

/// The sizing a mode name stands for; a fixed size starts at `px`.
fn sizing_of(mode: &str, px: f64) -> Sizing {
    match mode {
        "hug" => Sizing::Hug,
        "fill" => Sizing::Fill,
        _ => Sizing::Fixed(px.clamp(1.0, MAX_FLOW_PX)),
    }
}

/// The block's flow item for editing; one with nothing set is dropped again
/// by [`tidy`].
fn item(x: &mut Block) -> &mut FlowItem {
    x.base.flow.get_or_insert_with(FlowItem::default)
}

fn tidy(x: &mut Block) {
    if x.base.flow.as_ref().is_some_and(|f| *f == FlowItem::default()) {
        x.base.flow = None;
    }
}

/// A limit field: zero or less clears it.
fn limit(v: f64) -> Option<f64> {
    (v > 0.0).then(|| v.min(MAX_FLOW_PX))
}

#[component]
pub(super) fn SizingSection(block: Block) -> Element {
    let doc = use_context::<Doc>();
    let Some(slot) = model::flow_slot(&doc.course.read(), block.id()) else { return rsx! {} };
    let parent = slot.layout;
    let grid = parent == ContainerLayout::Grid;
    let done = move |_| doc.seal();
    let flow = block.base.flow.clone().unwrap_or_default();
    let (w, h) = (model::effective_width(&block, parent), model::effective_height(&block));
    rsx! {
        section { class: "studio-section",
            h3 { {sizing_title(parent)} }
            div { class: "studio-grid",
                label { class: "studio-field",
                    span { {tr("Width")} }
                    select {
                        onchange: setter(doc, &block, "flow.width", |x, e: FormEvent| {
                            let px = x.base.size.width;
                            item(x).width = Some(sizing_of(&e.value(), px));
                        }),
                        for (v, l) in MODES {
                            option { key: "{v}", value: *v, selected: *v == mode_of(w), {tr(l)} }
                        }
                    }
                }
                if let Sizing::Fixed(p) = w {
                    NumberField { label: tr("Width (px)"), value: p, on_done: done,
                        on_change: setter(doc, &block, "flow.width", |x, v: f64| item(x).width = Some(sizing_of("fixed", v))) }
                }
                label { class: "studio-field",
                    span { {tr("Height")} }
                    select {
                        onchange: setter(doc, &block, "flow.height", |x, e: FormEvent| {
                            let px = x.base.size.height;
                            item(x).height = Some(sizing_of(&e.value(), px));
                        }),
                        for (v, l) in MODES {
                            option { key: "{v}", value: *v, selected: *v == mode_of(h), {tr(l)} }
                        }
                    }
                }
                if let Sizing::Fixed(p) = h {
                    NumberField { label: tr("Height (px)"), value: p, on_done: done,
                        on_change: setter(doc, &block, "flow.height", |x, v: f64| item(x).height = Some(sizing_of("fixed", v))) }
                }
            }
            div { class: "studio-grid",
                NumberField { label: tr("Min width"), value: flow.min_width.unwrap_or(0.0), on_done: done,
                    on_change: setter(doc, &block, "flow.minWidth", |x, v: f64| { item(x).min_width = limit(v); tidy(x) }) }
                NumberField { label: tr("Max width"), value: flow.max_width.unwrap_or(0.0), on_done: done,
                    on_change: setter(doc, &block, "flow.maxWidth", |x, v: f64| { item(x).max_width = limit(v); tidy(x) }) }
                NumberField { label: tr("Min height"), value: flow.min_height.unwrap_or(0.0), on_done: done,
                    on_change: setter(doc, &block, "flow.minHeight", |x, v: f64| { item(x).min_height = limit(v); tidy(x) }) }
                NumberField { label: tr("Max height"), value: flow.max_height.unwrap_or(0.0), on_done: done,
                    on_change: setter(doc, &block, "flow.maxHeight", |x, v: f64| { item(x).max_height = limit(v); tidy(x) }) }
            }
            div { class: "studio-grid",
                if !grid {
                    NumberField { label: tr("Grow"), value: flow.grow.unwrap_or(0.0), on_done: done,
                        on_change: setter(doc, &block, "flow.grow", |x, v: f64| { item(x).grow = (v > 0.0).then(|| v.min(100.0)); tidy(x) }) }
                }
                label { class: "studio-field",
                    span { {tr("Align self")} }
                    select {
                        onchange: setter(doc, &block, "flow.alignSelf", |x, e: FormEvent| {
                            item(x).align_self = ALIGNS.iter().find(|o| o.1 == e.value()).map(|o| o.0);
                            tidy(x);
                        }),
                        option { value: "", selected: flow.align_self.is_none(), {tr("Container's setting")} }
                        for (k, v, l) in ALIGNS {
                            option { key: "{v}", value: *v, selected: Some(*k) == flow.align_self, {tr(l)} }
                        }
                    }
                }
                if grid {
                    NumberField { label: tr("Column span"), value: block.base.col_span.unwrap_or(0) as f64, on_done: done,
                        on_change: setter(doc, &block, "colSpan", |x, v: f64| x.base.col_span = (v >= 1.0).then(|| v.min(24.0) as u32)) }
                    NumberField { label: tr("Row span"), value: flow.row_span.unwrap_or(0) as f64, on_done: done,
                        on_change: setter(doc, &block, "flow.rowSpan", |x, v: f64| { item(x).row_span = (v >= 1.0).then(|| v.min(24.0) as u32); tidy(x) }) }
                }
            }
            p { class: "studio-muted", {tr("Position is ignored here: drag the block, or press the arrow keys, to change its place.")} }
        }
    }
}

fn sizing_title(layout: ContainerLayout) -> &'static str {
    match layout {
        ContainerLayout::Row => tr("Sizing in the row"),
        ContainerLayout::Column => tr("Sizing in the column"),
        _ => tr("Sizing in the grid"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::{Position, Size};

    fn block() -> Block {
        Block::new(Position::default(), Size { width: 50.0, height: 20.0 }, crate::editor::actions::new_shape(scormcraft_core::schema::ShapeKind::Circle))
    }

    #[test]
    fn modes_map_to_sizing_and_back() {
        for (mode, want) in [("hug", Sizing::Hug), ("fill", Sizing::Fill), ("fixed", Sizing::Fixed(80.0))] {
            let s = sizing_of(mode, 80.0);
            assert_eq!(s, want);
            assert_eq!(mode_of(s), mode);
        }
        assert_eq!(sizing_of("fixed", 0.0), Sizing::Fixed(1.0));
        assert_eq!(sizing_of("fixed", 1e9), Sizing::Fixed(MAX_FLOW_PX));
        assert_eq!(sizing_of("nonsense", 5.0), Sizing::Fixed(5.0));
    }

    #[test]
    fn an_emptied_flow_item_is_removed_so_old_documents_stay_as_they_were() {
        let mut b = block();
        item(&mut b).min_width = limit(10.0);
        assert!(b.base.flow.is_some());
        item(&mut b).min_width = limit(0.0);
        tidy(&mut b);
        assert!(b.base.flow.is_none());
        assert_eq!(limit(-3.0), None);
        assert_eq!(limit(1e9), Some(MAX_FLOW_PX));
    }

    #[test]
    fn side_padding_stays_in_bounds() {
        let (kind, size) = model::new_container(ContainerLayout::Row);
        let mut b = Block::new(Position::default(), size, kind);
        stack(&mut b).unwrap().sides.replace(Sides::default());
        side(&mut b, |s| s.left = 9999.0);
        side(&mut b, |s| s.top = -4.0);
        let BlockKind::Container { padding_sides: Some(s), .. } = &b.kind else { panic!() };
        assert_eq!((s.left, s.top), (MAX_PADDING, 0.0));
        assert!(stack(&mut block()).is_none());
    }
}
