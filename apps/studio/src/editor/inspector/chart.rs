//! The Format pane's section for a chart: what kind it is, its numbers as a
//! small table, and how it looks.

use dioxus::prelude::*;
use scormcraft_core::schema::{
    Block, BlockKind, BlockLocalizedString, ChartKind, ChartRow, ChartSeries, Localized, MAX_CHART_LABEL, MAX_CHART_ROWS, MAX_CHART_SERIES, MAX_CHART_TITLE, MAX_CHART_UNIT,
};
use scormcraft_core::Color;

use super::super::Doc;
use super::block::{chosen, setter, Options};
use super::fields::{set_text, Check, ColorField, NumberField, TextField};
use crate::i18n::{mark, tr};
use crate::trf;

const KINDS: &Options<ChartKind> = &[
    (ChartKind::Column, "column", mark("Columns")),
    (ChartKind::Bar, "bar", mark("Bars")),
    (ChartKind::Line, "line", mark("Lines")),
    (ChartKind::Pie, "pie", mark("Pie")),
];

/// The series and rows of a chart block.
fn data(b: &mut Block) -> Option<(&mut Vec<ChartSeries>, &mut Vec<ChartRow>)> {
    match &mut b.kind {
        BlockKind::Chart { series, rows, .. } => Some((series, rows)),
        _ => None,
    }
}

/// A number as people and spreadsheets write it: `1,200`, `12,5`, `$40`, `15 %`.
fn parse(text: &str) -> Option<f64> {
    let t: String = text.trim().replace('\u{2212}', "-").chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-')).collect();
    if text.chars().any(char::is_alphabetic) {
        return None;
    }
    let plain = match (t.rfind(','), t.rfind('.')) {
        // The later of the two is the decimal sign.
        (Some(c), Some(p)) if c > p => t.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => t.replace(',', ""),
        (Some(c), None) if t.matches(',').count() > 1 || t.len() - c == 4 => t.replace(',', ""),
        (Some(_), None) => t.replace(',', "."),
        _ => t,
    };
    plain.parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() <= 1e12)
}

fn cut(s: String, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Series and rows from cells copied out of a spreadsheet: labels in the
/// first column, a series in each of the others, named by the first row when
/// it has words, nothing above the labels, or years over values that aren't. `None` when there are no numbers in it.
fn from_cells(text: &str, locale: &str) -> Option<(Vec<ChartSeries>, Vec<ChartRow>)> {
    let sep = if text.contains('\t') { '\t' } else { ';' };
    let mut cells: Vec<Vec<&str>> = text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.split(sep).map(str::trim).collect()).collect();
    let first = cells.first()?;
    let years = |r: &[&str]| r.len() > 1 && r[1..].iter().all(|c| c.len() == 4 && c.parse::<u32>().is_ok_and(|y| (1900..2100).contains(&y)));
    let head = first[0].is_empty() || first.iter().skip(1).any(|c| !c.is_empty() && parse(c).is_none()) || (years(first) && !cells[1..].iter().all(|r| years(r)));
    let names = if head { Some(cells.remove(0)) } else { None };
    let n = (cells.iter().map(Vec::len).max()?.checked_sub(1)?).min(MAX_CHART_SERIES);
    let text = |s: &str| -> BlockLocalizedString { Localized::single(locale, s.chars().take(MAX_CHART_LABEL).collect::<String>()) };
    let rows: Vec<ChartRow> = cells
        .iter()
        .take(MAX_CHART_ROWS)
        .map(|r| ChartRow { label: text(r[0]), values: (1..=n).map(|i| r.get(i).and_then(|c| parse(c))).collect(), color: None })
        .collect();
    if !rows.iter().any(|r| r.values.iter().any(Option::is_some)) {
        return None;
    }
    let series = (1..=n)
        .map(|i| {
            let name = names.as_ref().and_then(|r| r.get(i).copied()).filter(|s| !s.is_empty());
            ChartSeries { label: text(&name.map_or_else(|| trf!("Series {n}", n = i), str::to_owned)), color: None }
        })
        .collect();
    Some((series, rows))
}

/// One cell for a number. What is typed stays as typed (`1.` on the way to
/// `1.5`) until the value is changed from elsewhere, by undo for one.
#[component]
fn ValueCell(label: String, value: Option<f64>, on_change: EventHandler<Option<f64>>, on_done: EventHandler<()>) -> Element {
    let show = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
    let mut text = use_signal(|| show(value));
    if parse(&text.peek()) != value {
        text.set(show(value));
    }
    rsx! {
        input {
            r#type: "text",
            inputmode: "decimal",
            class: "chart-value",
            "aria-label": "{label}",
            value: "{text}",
            oninput: move |e| {
                let typed = e.value();
                let v = parse(&typed);
                // Not a number (yet): keep the last one.
                if v.is_some() || typed.trim().is_empty() {
                    text.set(typed);
                    on_change.call(v);
                }
            },
            onblur: move |_| on_done.call(()),
            onkeydown: move |e| e.stop_propagation(),
        }
    }
}

#[component]
fn WordCell(label: String, value: String, on_change: EventHandler<String>, on_done: EventHandler<()>) -> Element {
    rsx! {
        input {
            r#type: "text",
            "aria-label": "{label}",
            value: "{value}",
            oninput: move |e| on_change.call(e.value()),
            onblur: move |_| on_done.call(()),
            onkeydown: move |e| e.stop_propagation(),
        }
    }
}

#[component]
pub(super) fn ChartSection(block: Block, locale: String) -> Element {
    let doc = use_context::<Doc>();
    let mut unread = use_signal(|| false);
    let BlockKind::Chart { chart, title, series, rows, show_values, prefix, suffix, font_size, text_color } = block.kind.clone() else { return rsx! {} };
    let pie = chart == ChartKind::Pie;
    let done = move |_: ()| doc.seal();
    let said = |s: &BlockLocalizedString| s.get(&locale).unwrap_or_default().to_owned();
    let loc = locale.clone();
    // A pie draws the first series only.
    let shown = if pie { 1 } else { series.len() };
    rsx! {
        section { class: "studio-section",
            h3 { {tr("Chart")} }
            label { class: "studio-field wide",
                span { {tr("Type")} }
                select {
                    onchange: setter(doc, &block, "chart", |x, e: FormEvent| if let BlockKind::Chart { chart, .. } = &mut x.kind { *chart = chosen(KINDS, &e.value()) }),
                    for (kind, value, label) in KINDS.iter().copied() {
                        option { key: "{value}", value, selected: kind == chart, {tr(label)} }
                    }
                }
            }
            TextField {
                label: tr("Title"),
                value: title.as_ref().map(said).unwrap_or_default(),
                on_change: setter(doc, &block, "title", move |x, v: String| if let BlockKind::Chart { title, .. } = &mut x.kind {
                    let mut t = title.take().unwrap_or_default();
                    set_text(&mut t, &loc, cut(v, MAX_CHART_TITLE));
                    t.0.retain(|_, s| !s.is_empty());
                    *title = (!t.0.is_empty()).then_some(t);
                }),
                on_done: done,
            }
            div { class: "chart-data",
                table {
                    thead {
                        tr {
                            td {}
                            for (s, one) in series.iter().take(shown).enumerate() {
                                th { key: "{s}", scope: "col",
                                    WordCell {
                                        label: trf!("Name of series {n}", n = s + 1),
                                        value: said(&one.label),
                                        on_change: { let (b, loc) = (block.clone(), locale.clone()); move |v: String| super::block::patch(doc, &b, &format!("series.{s}.label"), |x| if let Some((ss, _)) = data(x) { set_text(&mut ss[s].label, &loc, cut(v, MAX_CHART_LABEL)) }) },
                                        on_done: done,
                                    }
                                }
                            }
                            td {}
                        }
                    }
                    tbody {
                        for (i, r) in rows.iter().enumerate() {
                            tr { key: "{i}",
                                th { scope: "row",
                                    WordCell {
                                        label: trf!("Label of row {n}", n = i + 1),
                                        value: said(&r.label),
                                        on_change: { let (b, loc) = (block.clone(), locale.clone()); move |v: String| super::block::patch(doc, &b, &format!("rows.{i}.label"), |x| if let Some((_, rs)) = data(x) { set_text(&mut rs[i].label, &loc, cut(v, MAX_CHART_LABEL)) }) },
                                        on_done: done,
                                    }
                                }
                                for (s, v) in r.values.iter().copied().take(shown).enumerate() {
                                    td { key: "{s}",
                                        ValueCell {
                                            label: trf!("Row {row}, series {series}", row = i + 1, series = s + 1),
                                            value: v,
                                            on_change: { let b = block.clone(); move |v: Option<f64>| super::block::patch(doc, &b, &format!("rows.{i}.{s}"), |x| if let Some((_, rs)) = data(x) { rs[i].values[s] = v }) },
                                            on_done: done,
                                        }
                                    }
                                }
                                td {
                                    button {
                                        r#type: "button",
                                        "aria-label": trf!("Remove row {n}", n = i + 1),
                                        disabled: rows.len() <= 1,
                                        onclick: setter(doc, &block, "rows.remove", move |x, _: MouseEvent| if let Some((_, rs)) = data(x) { rs.remove(i); }),
                                        "✕"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "studio-row",
                button {
                    r#type: "button",
                    class: "studio-button small ghost",
                    disabled: rows.len() >= MAX_CHART_ROWS,
                    onclick: { let loc = locale.clone(); setter(doc, &block, "rows.add", move |x, _: MouseEvent| if let Some((ss, rs)) = data(x) {
                        rs.push(ChartRow { label: Localized::single(&loc, "New row"), values: vec![Some(0.0); ss.len()], color: None });
                    }) },
                    {tr("+ Row")}
                }
                if !pie {
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        disabled: series.len() >= MAX_CHART_SERIES,
                        onclick: { let loc = locale.clone(); setter(doc, &block, "series.add", move |x, _: MouseEvent| if let Some((ss, rs)) = data(x) {
                            ss.push(ChartSeries { label: Localized::single(&loc, format!("Series {}", ss.len() + 1)), color: None });
                            rs.iter_mut().for_each(|r| r.values.push(Some(0.0)));
                        }) },
                        {tr("+ Series")}
                    }
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        disabled: series.len() <= 1,
                        onclick: setter(doc, &block, "series.remove", |x, _: MouseEvent| if let Some((ss, rs)) = data(x) {
                            ss.pop();
                            rs.iter_mut().for_each(|r| { r.values.pop(); });
                        }),
                        {tr("Remove last series")}
                    }
                }
            }
            if pie && rows.iter().any(|r| r.values.first().copied().flatten().is_some_and(|v| v < 0.0)) {
                p { class: "studio-muted", {tr("A pie leaves out values below zero.")} }
            }
            details { class: "studio-details",
                summary { {tr("Paste from a spreadsheet")} }
                p { class: "studio-muted", {tr("Copy the cells, labels in the first column, and paste them here. They replace the numbers above.")} }
                textarea {
                    rows: "3",
                    "aria-label": tr("Cells from a spreadsheet"),
                    value: "",
                    oninput: {
                        let (b, loc) = (block.clone(), locale.clone());
                        move |e: FormEvent| {
                            let text = e.value();
                            if text.trim().is_empty() {
                                return;
                            }
                            let got = from_cells(&text, &loc);
                            unread.set(got.is_none());
                            if let Some((ss, rs)) = got {
                                super::block::patch(doc, &b, "paste", |x| if let Some((to_s, to_r)) = data(x) { (*to_s, *to_r) = (ss, rs) });
                                doc.seal();
                            }
                        }
                    },
                    onkeydown: move |e| e.stop_propagation(),
                }
                if unread() {
                    p { class: "studio-muted", role: "status", {tr("No numbers were found in that. It needs at least two columns: labels and values.")} }
                }
            }
            Check {
                label: tr("Show the values"),
                value: show_values,
                on_change: setter(doc, &block, "showValues", |x, v: bool| if let BlockKind::Chart { show_values, .. } = &mut x.kind { *show_values = v }),
            }
            div { class: "studio-grid",
                TextField {
                    label: tr("Before each value"),
                    value: prefix,
                    on_change: setter(doc, &block, "prefix", |x, v: String| if let BlockKind::Chart { prefix, .. } = &mut x.kind { *prefix = v.chars().take(MAX_CHART_UNIT).collect() }),
                    on_done: done,
                }
                TextField {
                    label: tr("After each value"),
                    value: suffix,
                    on_change: setter(doc, &block, "suffix", |x, v: String| if let BlockKind::Chart { suffix, .. } = &mut x.kind { *suffix = v.chars().take(MAX_CHART_UNIT).collect() }),
                    on_done: done,
                }
                NumberField {
                    label: tr("Text size"),
                    value: font_size,
                    on_change: setter(doc, &block, "fontSize", |x, v: f64| if let BlockKind::Chart { font_size, .. } = &mut x.kind { *font_size = v.clamp(6.0, 200.0) }),
                    on_done: done,
                }
            }
            ColorField {
                label: tr("Text colour"),
                value: text_color,
                on_change: setter(doc, &block, "textColor", |x, v: Option<Color>| if let BlockKind::Chart { text_color, .. } = &mut x.kind { *text_color = v }),
                on_done: done,
            }
            details { class: "studio-details",
                summary { {tr("Colours")} }
                if pie {
                    for (i, r) in rows.iter().enumerate() {
                        ColorField {
                            key: "{block.id()}-r{i}",
                            label: if said(&r.label).is_empty() { trf!("Row {n}", n = i + 1) } else { said(&r.label) },
                            value: r.color.clone(),
                            on_change: { let b = block.clone(); move |c: Option<Color>| super::block::patch(doc, &b, &format!("rows.{i}.color"), |x| if let Some((_, rs)) = data(x) { rs[i].color = c }) },
                            on_done: done,
                        }
                    }
                } else {
                    for (i, s) in series.iter().enumerate() {
                        ColorField {
                            key: "{block.id()}-s{i}",
                            label: if said(&s.label).is_empty() { trf!("Series {n}", n = i + 1) } else { said(&s.label) },
                            value: s.color.clone(),
                            on_change: { let b = block.clone(); move |c: Option<Color>| super::block::patch(doc, &b, &format!("series.{i}.color"), |x| if let Some((ss, _)) = data(x) { ss[i].color = c }) },
                            on_done: done,
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_spreadsheets_write_them() {
        for (t, want) in [("12", 12.0), ("1,200", 1200.0), ("12,5", 12.5), ("1.234,5", 1234.5), ("1,234.5", 1234.5), ("$40", 40.0), ("15 %", 15.0), ("-3", -3.0), ("\u{2212}3", -3.0), ("1.", 1.0), ("1,234,567", 1234567.0)] {
            assert_eq!(parse(t), Some(want), "{t}");
        }
        for t in ["", "-", "north", "Q1", "1e400", "9999999999999"] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn cells_become_series_and_rows() {
        let (s, r) = from_cells("Region\t2025\t2026 est.\nNorth\t1,200\t\nSouth\t900\t950\n", "en").unwrap();
        assert_eq!(s.iter().filter_map(|s| s.label.get("en")).collect::<Vec<_>>(), ["2025", "2026 est."]);
        assert_eq!((r[0].label.get("en"), &r[0].values, &r[1].values), (Some("North"), &vec![Some(1200.0), None], &vec![Some(900.0), Some(950.0)]));
        let (s, r) = from_cells("A\t1\nB\t2", "en").unwrap();
        assert_eq!((s.len(), r.len()), (1, 2));
        let names = |t: &str| from_cells(t, "en").unwrap().0.iter().filter_map(|s| s.label.get("en").map(str::to_owned)).collect::<Vec<_>>();
        assert_eq!(names("Team\t2025\t2026\nNorth\t1,200\t1,450"), ["2025", "2026"]);
        assert_eq!(names("\t1\t2\nNorth\t5\t6"), ["1", "2"]);
        assert_eq!(names("Founded\t1999\nMoved\t2004"), ["Series 1"], "years as the values");
        assert!(from_cells("just words", "en").is_none() && from_cells("a\tb\nc\td", "en").is_none() && from_cells("", "en").is_none());
        let wide = format!("x{}", "\t1".repeat(40));
        assert_eq!(from_cells(&vec![wide; 60].join("\n"), "en").map(|(s, r)| (s.len(), r.len())), Some((MAX_CHART_SERIES, MAX_CHART_ROWS)));
    }
}
