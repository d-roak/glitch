use std::{fmt::Write as _, path::Path};

use super::{ViewerError, standalone_report};
use crate::maker_report::{Input, MakerReport};
use crate::tearsheet::html_text;

pub fn maker_competition_html(path: &Path) -> Result<String, ViewerError> {
    let input = Input::read(path)?;
    render(&input.report()?)
}

fn render(report: &MakerReport<'_>) -> Result<String, ViewerError> {
    let sensitivity = &report.sensitivity;
    let model = &sensitivity.model;
    let mut body = format!(
        "<p><strong class=\"badge\">HYPOTHETICAL</strong> · Live eligible: {}</p>\
         <p>Engine <code>{}</code> · Input SHA-256 <code>{}</code></p>\
         <p>Seed {} · Declared intensity {} bps · Arrival rate {} ppm/s · Competitor size {} lots</p>\
         <p>Net profit includes the reserve for losses from blocked baseline fills. Fill counts are hypothetical and exclude blocked episodes.</p>",
        sensitivity.live_eligible,
        sensitivity.engine_id,
        report.input_sha256,
        model.seed,
        model.intensity_bps,
        model.arrival_rate_ppm_per_second,
        model.competitor_lots,
    );
    for strategy in &sensitivity.strategies {
        let gate = match strategy.stress_gate_passed {
            Some(true) => "Pass",
            Some(false) => "Fail",
            None => "Disabled",
        };
        write!(
            body,
            "<section><h2>{}</h2><p>Positive profit at 1x · {gate}</p>\
             <table><thead><tr><th>Intensity</th><th>Net profit ({})</th><th>Fills</th><th>Blocked loss reserve</th></tr></thead><tbody>",
            html_text(strategy.id),
            html_text(strategy.quote_unit)
        )?;
        for level in &strategy.levels {
            write!(
                body,
                "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}</td></tr>",
                level.relative_intensity,
                level.net_profit,
                level.fill_count,
                level.blocked_loss_reserve,
            )?;
        }
        body.push_str("</tbody></table></section>");
    }
    Ok(standalone_report("Maker competition", &body))
}
