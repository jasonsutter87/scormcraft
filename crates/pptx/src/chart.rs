//! PowerPoint charts, from the values saved with the slide (`c:strCache` and
//! `c:numCache`), so the embedded workbook is never opened.

use roxmltree::Node;
use scormcraft_core::schema::{ChartKind, MAX_CHART_LABEL, MAX_CHART_ROWS, MAX_CHART_SERIES};

use crate::xml;

#[derive(Clone)]
pub struct Found {
    pub kind: ChartKind,
    pub title: Option<String>,
    pub names: Vec<String>,
    pub rows: Vec<(String, Vec<Option<f64>>)>,
    pub prefix: &'static str,
    pub suffix: &'static str,
    /// Something in it was left out or is drawn another way.
    pub simplified: bool,
}

/// The points of a cache by position.
fn points<'a>(n: Node<'a, 'a>) -> Vec<(usize, String)> {
    // Grouped labels come in levels; the first is the one by the axis.
    let holder = xml::find(n, "lvl").unwrap_or(n);
    xml::descendants(holder, "pt")
        .filter_map(|p| Some((xml::attr(p, "idx")?.parse().ok()?, xml::child(p, "v").map(xml::text_of)?.trim().to_owned())))
        .filter(|(i, _)| *i < 100_000)
        .collect()
}

pub fn read(root: Node) -> Option<Found> {
    let plot = xml::find(root, "plotArea")?;
    let mut groups = plot.children().filter(|n| n.is_element() && n.tag_name().name().ends_with("Chart"));
    let group = groups.next()?;
    let (kind, alike) = match group.tag_name().name() {
        "barChart" | "bar3DChart" => {
            let lying = xml::child(group, "barDir").and_then(|d| xml::attr(d, "val")) == Some("bar");
            let stacked = xml::child(group, "grouping").and_then(|d| xml::attr(d, "val")).is_some_and(|g| g.ends_with("tacked"));
            (if lying { ChartKind::Bar } else { ChartKind::Column }, !stacked)
        }
        "lineChart" => (ChartKind::Line, true),
        "areaChart" | "area3DChart" | "line3DChart" => (ChartKind::Line, false),
        "pieChart" => (ChartKind::Pie, true),
        "pie3DChart" | "doughnutChart" => (ChartKind::Pie, false),
        _ => return None,
    };
    let mut simplified = !alike || groups.next().is_some();
    let all: Vec<Node> = xml::children(group, "ser").collect();
    simplified |= all.len() > MAX_CHART_SERIES;
    let series = &all[..all.len().min(MAX_CHART_SERIES)];
    let mut labels: Vec<(usize, String)> = Vec::new();
    let mut columns = Vec::new();
    let mut names = Vec::new();
    let mut format = String::new();
    for s in series {
        if labels.is_empty() {
            labels = xml::child(*s, "cat").map(points).unwrap_or_default();
        }
        let val = xml::child(*s, "val")?;
        if format.is_empty() {
            format = xml::find(val, "formatCode").map(xml::text_of).unwrap_or_default();
        }
        columns.push(points(val));
        names.push(xml::child(*s, "tx").and_then(|t| xml::find(t, "v")).map(xml::text_of).unwrap_or_default().trim().chars().take(MAX_CHART_LABEL).collect());
    }
    let count = columns.iter().chain([&labels]).flatten().map(|(i, _)| i + 1).max()?;
    simplified |= count > MAX_CHART_ROWS;
    let percent = format.contains('%');
    let at = |points: &[(usize, String)], i: usize| points.iter().find(|(n, _)| *n == i).map(|(_, v)| v.clone());
    let rows: Vec<(String, Vec<Option<f64>>)> = (0..count.min(MAX_CHART_ROWS))
        .map(|i| {
            let values = columns
                .iter()
                .map(|c| at(c, i)?.parse::<f64>().ok().map(|v| if percent { (v * 1e8).round() / 1e6 } else { v }).filter(|v| v.is_finite() && v.abs() <= 1e12))
                .collect();
            (at(&labels, i).unwrap_or_else(|| (i + 1).to_string()).chars().take(MAX_CHART_LABEL).collect(), values)
        })
        .collect();
    if !rows.iter().any(|r| r.1.iter().any(Option::is_some)) {
        return None;
    }
    Some(Found {
        kind,
        title: None,
        names,
        rows,
        prefix: if format.contains('$') { "$" } else if format.contains('£') { "£" } else if format.contains('€') { "€" } else { "" },
        suffix: if percent { "%" } else { "" },
        simplified,
    })
}
