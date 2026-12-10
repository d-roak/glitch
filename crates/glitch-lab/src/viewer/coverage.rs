use std::{fmt, fmt::Write, ops::Range};

use glitch_data::pm_archive::{BookResolution, RegimeTag, TwapCoverage};

use super::standalone_report;
use crate::{catalog::Entry, tearsheet::html_text};

pub(super) fn page<'a>(
    entries: impl Iterator<Item = &'a Entry>,
    mock: bool,
) -> Result<String, fmt::Error> {
    let mut body = String::from(
        "<p><a href=\"/strategies\">Strategies</a></p>\
         <p>Registered windows and documented gaps. A registered window does not establish continuous usable coverage.</p>",
    );
    if mock {
        body.push_str("<p><strong>Mock snapshot · synthetic fixtures</strong></p>");
    }
    let mut entries = entries.peekable();
    if entries.peek().is_none() {
        body.push_str("<p>No datasets registered in this snapshot.</p>");
    }
    for entry in entries {
        dataset(&mut body, entry)?;
    }
    Ok(standalone_report("Dataset coverage", &body))
}

fn dataset(body: &mut String, entry: &Entry) -> fmt::Result {
    let id = html_text(entry.record().id());
    let window = entry.record().coverage_ms();
    let archive = entry.archive();
    let coarse = match archive.map(|data| &data.provenance().book_resolution) {
        Some(BookResolution::Coarse) => "true",
        Some(BookResolution::Event) => "false",
        Some(BookResolution::Unavailable) | None => "unavailable",
    };
    let pre_twap = archive.map_or("unavailable", |data| flag(data.pre_twap()));
    write!(
        body,
        "<section id=\"{id}\"><h2><code>{id}</code></h2>\
         <p>Registered window · {}–{} Unix ms</p>\
         <p>coarse: {coarse} · pre_twap: {pre_twap} · pre_framework_inspected: {}</p>",
        window.start,
        window.end,
        entry.pre_framework_inspected()
    )?;
    timeline(body, entry, &window)?;
    body.push_str("<h3>Documented gaps</h3>");
    match entry.gaps() {
        None => body.push_str("<p>Gap evidence unavailable.</p>"),
        Some([]) => body.push_str("<p>No gaps documented in the registered manifest.</p>"),
        Some(gaps) => {
            body.push_str("<ul>");
            for gap in gaps {
                write!(
                    body,
                    "<li>{}–{} ({} ms)</li>",
                    gap.start,
                    gap.end,
                    gap.end.saturating_sub(gap.start)
                )?;
            }
            body.push_str("</ul>");
        }
    }
    body.push_str("<h3>Regime windows</h3>");
    if let Some(data) = archive.filter(|data| !data.provenance().regimes.is_empty()) {
        body.push_str("<ul>");
        for regime in &data.provenance().regimes {
            let twap = match regime.twap {
                TwapCoverage::PreTwap => "pre_twap",
                TwapCoverage::Unavailable => "unavailable",
                TwapCoverage::Prospective => "prospective",
            };
            let rule = match &regime.tag {
                RegimeTag::Unavailable => "Settlement rule unavailable".into(),
                RegimeTag::Documented(tag) => html_text(&tag.settlement_rule),
            };
            write!(
                body,
                "<li>{} · {}–{} · TWAP: {twap} · {rule}</li>",
                html_text(&regime.id),
                regime.window.start_ms,
                regime.window.end_ms
            )?;
        }
        body.push_str("</ul>");
    } else {
        body.push_str("<p>Regime evidence unavailable.</p>");
    }
    body.push_str("</section>");
    Ok(())
}

fn flag(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn timeline(body: &mut String, entry: &Entry, window: &Range<u64>) -> fmt::Result {
    // Scale Unix milliseconds using integers. Exact timestamps stay in the text.
    let x = |time: u64| {
        let offset = time.clamp(window.start, window.end) - window.start;
        960 * u128::from(offset) / u128::from(window.end - window.start)
    };
    body.push_str(
        "<figure><svg role=\"img\" aria-label=\"Timeline of the registered window, documented gaps and regime boundaries\" \
         width=\"100%\" height=\"28\" viewBox=\"-2 0 964 28\" preserveAspectRatio=\"none\">\
         <rect x=\"0\" y=\"8\" width=\"960\" height=\"12\" rx=\"2\" fill=\"#6da7bb\"/>",
    );
    for gap in entry.gaps().into_iter().flatten() {
        let left = x(gap.start);
        let width = (x(gap.end) - left).max(1);
        write!(
            body,
            "<rect x=\"{left}\" y=\"3\" width=\"{width}\" height=\"22\" fill=\"#b23a27\"/>"
        )?;
    }
    if let Some(archive) = entry.archive() {
        for regime in &archive.provenance().regimes {
            for boundary in [regime.window.start_ms, regime.window.end_ms] {
                let position = x(boundary);
                write!(
                    body,
                    "<path d=\"M{position},0 V28\" stroke=\"#334155\" stroke-dasharray=\"3 2\"/>"
                )?;
            }
        }
    }
    body.push_str(
        "</svg><figcaption>Blue: registered window · red: documented gap · dashed line: regime boundary</figcaption></figure>",
    );
    Ok(())
}
