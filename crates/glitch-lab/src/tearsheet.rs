//! Static reports over validated archived comparisons.

pub mod run;

use crate::compare::Comparison;

pub fn html(comparison: &Comparison) -> String {
    let study = html_text(&comparison.study);
    let metric = html_text(&comparison.metric);
    let summary = html_text(&summary(comparison));
    let mut report = format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{study}</title>\n\
         <style>body{{font:1rem system-ui;max-width:70rem;margin:2rem auto;padding:0 1rem}}\
         table{{border-collapse:collapse;width:100%}}\
         th,td{{text-align:left;border-bottom:1px solid #888;padding:.6rem;white-space:pre-line}}\
         rect{{fill:#45727f}} svg{{margin-left:.5rem;vertical-align:middle}}</style>\n\
         </head><body><main><h1>{study}</h1><p>{summary}</p>\n\
         <table><thead><tr><th scope=\"col\">Run</th><th scope=\"col\">N</th>\
         <th scope=\"col\">{metric}</th><th scope=\"col\">Notes</th></tr></thead><tbody>\n"
    );
    let max_n = u128::from(comparison.rows.iter().map(|row| row.n).max().unwrap_or(0)).max(1);
    for row in &comparison.rows {
        let width = u128::from(row.n) * 80 / max_n;
        report.push_str(&format!(
            "<tr><th scope=\"row\">{}</th><td>{}<svg aria-hidden=\"true\" width=\"80\" height=\"8\">\
             <rect width=\"{width}\" height=\"8\"/></svg></td><td>{}</td><td>{}</td></tr>\n",
            html_text(&row.id),
            row.n,
            html_text(row.score.as_deref().unwrap_or("Unavailable")),
            html_text(row.note.as_deref().unwrap_or("")),
        ));
    }
    report.push_str("</tbody></table></main></body></html>\n");
    report
}

pub fn markdown(comparison: &Comparison) -> String {
    let study = markdown_text(&comparison.study);
    let metric = markdown_text(&comparison.metric);
    let summary = markdown_text(&summary(comparison));
    let mut report = format!(
        "# {study}\n\n{summary}\n\n| Run | N | {metric} | Notes |\n| --- | ---: | ---: | --- |\n"
    );
    for row in &comparison.rows {
        report.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            markdown_text(&row.id),
            row.n,
            markdown_text(row.score.as_deref().unwrap_or("Unavailable")),
            markdown_text(row.note.as_deref().unwrap_or("")),
        ));
    }
    report
}

fn summary(comparison: &Comparison) -> String {
    format!(
        "Selection adjustment: {}. N counts {}. Live eligible: false.",
        comparison.selection_adjustment, comparison.sample_unit
    )
}

pub(crate) fn html_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(crate) fn markdown_text(text: &str) -> String {
    let mut escaped = String::new();
    for ch in text.chars() {
        if matches!(ch, '\r' | '\n') {
            escaped.push(' ');
        } else if matches!(
            ch,
            '&' | '<' | '>' | '|' | '\\' | '*' | '_' | '`' | '[' | ']' | '~'
        ) {
            escaped.push_str(&format!("&#{};", u32::from(ch)));
        } else {
            escaped.push(ch);
        }
    }
    escaped
}
