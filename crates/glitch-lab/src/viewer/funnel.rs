use std::{collections::BTreeMap, fmt::Write};

use glitch_store::Record;

use crate::{
    evidence::trials::{Event, all_entries},
    tearsheet::html_text,
};

const STAGES: [&str; 6] = [
    "Hypotheses written",
    "Coded and backtested",
    "Profitable after 2× costs",
    "Unseen data gate (Sharpe ≥ 0.5)",
    "Profitable in 5 of 6 windows",
    "t > 3 and DSR ≥ 0.95",
];

const GATES: [(&str, &str); 8] = [
    ("sample_size", "Sample size"),
    ("costs", "2× costs"),
    ("unseen_data", "Unseen data"),
    ("walk_forward", "Walk-forward"),
    ("significance", "t-statistic"),
    ("selection_bias", "Deflated Sharpe"),
    ("look_ahead", "One-bar delay"),
    ("beats-ladder", "Beats baseline ladder"),
];

pub(super) fn render(records: &[Record]) -> Result<String, super::ViewerError> {
    let entries = all_entries(records)?;
    let mut runs = BTreeMap::<_, Vec<_>>::new();
    let mut started = BTreeMap::new();
    let mut verdicts = BTreeMap::new();
    for entry in &entries {
        let digest = &entry.declaration_sha256;
        match &entry.event {
            Event::IdeaWritten {
                idea,
                inputs,
                n_trials_to_date,
            } => {
                runs.entry(&idea.run)
                    .or_default()
                    .push((idea, digest, inputs, n_trials_to_date));
            }
            Event::GateStarted {
                n_trials_to_date, ..
            } => {
                started.insert(digest, n_trials_to_date);
            }
            Event::Gated { verdict } => {
                verdicts.insert(digest, verdict);
            }
            _ => {}
        }
    }
    let mut html = String::from("<p>Paper research · Live eligible: false.</p>");
    if runs.is_empty() {
        html.push_str("<p>No hypotheses journaled in this snapshot.</p>");
    }
    for (run, ideas) in runs {
        let mut counts = [0_usize; STAGES.len()];
        let mut rows = String::new();
        for (idea, digest, inputs, written_n) in ideas {
            let verdict = verdicts.get(digest).copied();
            let gates = verdict.map(|verdict| &verdict["gates"]);
            let passed = |key: &str| {
                gates
                    .and_then(|gates| gates.get(key))
                    .is_some_and(|gate| gate["status"] == "PASS")
            };
            let backtested = gates
                .and_then(|gates| gates.get("sample_size"))
                .is_some_and(|gate| gate["value"].is_u64());
            let costs = backtested && passed("costs");
            let unseen = costs && passed("unseen_data");
            let windows = unseen && passed("walk_forward");
            let survivor = windows && verdict.is_some_and(|verdict| verdict["status"] == "PASS");
            for (count, reached) in counts
                .iter_mut()
                .zip([true, backtested, costs, unseen, windows, survivor])
            {
                *count += usize::from(reached);
            }
            let n = started.get(digest).copied();
            let status = match (verdict, n, survivor) {
                (Some(verdict), _, _) if verdict["status"] == "CONTAMINATED" => {
                    "CONTAMINATED · exploratory only"
                }
                (_, _, true) => "Passed",
                (Some(_), _, false) => "Rejected",
                (None, Some(_), false) => "Started · verdict missing",
                (None, None, false) => "Written · pending",
            };
            write!(
                rows,
                "<details><summary>{} · {status}</summary><p>{}</p><p><strong>Rationale</strong> {}</p>\
                 <p><strong>Failure mode</strong> {}</p><p>Declaration SHA-256 <code>{digest}</code></p>\
                 <p>Trials to date at writing: {written_n}{}</p>",
                html_text(&idea.id),
                html_text(&idea.hypothesis),
                html_text(&idea.rationale),
                html_text(&idea.failure_mode),
                n.map_or_else(String::new, |n| format!(" · at trial start: {n}"))
            )?;
            if let (Some(model), Some(cutoff)) = (&idea.proposer_model, idea.knowledge_cutoff) {
                write!(
                    rows,
                    "<p>Proposer <strong>{}</strong> · Knowledge cutoff <code>{cutoff}</code> (UTC Unix ms)</p>",
                    html_text(model)
                )?;
            } else {
                rows.push_str(
                    "<p>Proposer knowledge cutoff unavailable in legacy journal record.</p>",
                );
            }
            if let Some(gates) = gates {
                rows.push_str("<ul>");
                for (key, label) in GATES {
                    if let Some(gate) = gates.get(key).filter(|_| !passed(key)) {
                        let reason = gate["reason"].as_str().unwrap_or("Threshold missed");
                        let flag = contamination_flag(gate);
                        write!(rows, "<li>{label} · {flag}{}</li>", html_text(reason))?;
                        if key == "look_ahead" {
                            rows.push_str("<li>Failed delayed replay checks<ul>");
                            for (shifted_key, shifted_label) in GATES {
                                let Some(shifted) = gate["shifted_gates"].get(shifted_key) else {
                                    continue;
                                };
                                if shifted["status"] != "PASS" {
                                    let reason =
                                        shifted["reason"].as_str().unwrap_or("Threshold missed");
                                    let flag = contamination_flag(shifted);
                                    write!(
                                        rows,
                                        "<li>{shifted_label} · {flag}{}</li>",
                                        html_text(reason)
                                    )?;
                                }
                            }
                            rows.push_str("</ul></li>");
                        }
                    }
                }
                rows.push_str("</ul>");
                if let Some(ladder) = gates.get("beats-ladder") {
                    render_ladder(&mut rows, ladder)?;
                }
            }
            write!(
                rows,
                "<p><strong>Frozen inputs</strong></p><pre>{}</pre></details>",
                html_text(&serde_json::to_string_pretty(inputs)?)
            )?;
        }
        write!(
            html,
            "<section><h2>{}</h2><p>Bar lengths use log₁₀(count + 1). The final stage requires all declared gates.</p><ol class=\"funnel\">",
            html_text(run)
        )?;
        for (stage, count) in STAGES.into_iter().zip(counts) {
            let width = log_width(count, counts.first().copied().unwrap_or_default());
            write!(
                html,
                "<li><span>{stage}</span> <strong>{count}</strong><div aria-hidden=\"true\"><i style=\"width:{width:.2}%\"></i></div></li>"
            )?;
        }
        write!(
            html,
            "</ol><h3>Journal and rejection reasons</h3>{rows}</section>"
        )?;
    }
    Ok(html)
}

fn contamination_flag(gate: &serde_json::Value) -> &'static str {
    if gate["status"] == "CONTAMINATED" {
        "CONTAMINATED · "
    } else {
        ""
    }
}

#[allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::cast_precision_loss
)]
fn log_width(count: usize, total: usize) -> f64 {
    100.0 * (count as f64).ln_1p() / (total as f64).ln_1p()
}

fn render_ladder(rows: &mut String, gate: &serde_json::Value) -> std::fmt::Result {
    let value = &gate["value"];
    let text = |value: &serde_json::Value| html_text(value.as_str().unwrap_or("—"));
    write!(rows, "<h4>Baseline ladder · {}</h4>", text(&gate["status"]))?;
    let Some(rules) = value["rules"].as_array() else {
        return Ok(());
    };
    write!(
        rows,
        "<p>Excess over {}: {} · Required: &gt; {}</p><table><thead><tr><th>Rule</th><th>Net total</th><th>Net by window (1–6)</th></tr></thead><tbody>",
        text(&value["best_rule"]),
        text(&value["excess_net"]),
        text(
            gate["threshold"]
                .get("excess_net_gt")
                .unwrap_or(&serde_json::Value::Null)
        )
    )?;
    let mut row = |name, net: &serde_json::Value, windows: &serde_json::Value| {
        let windows = windows
            .as_array()
            .into_iter()
            .flatten()
            .map(text)
            .collect::<Vec<_>>()
            .join(" · ");
        write!(
            rows,
            "<tr><th scope=\"row\">{name}</th><td>{}</td><td>{windows}</td></tr>",
            text(net)
        )
    };
    row(
        "Candidate".to_owned(),
        &value["candidate_net"],
        &value["candidate_net_by_window"],
    )?;
    for rule in rules {
        row(text(&rule["rule"]), &rule["net"], &rule["net_by_window"])?;
    }
    rows.push_str("</tbody></table>");
    Ok(())
}
