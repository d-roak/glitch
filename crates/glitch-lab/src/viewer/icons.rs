//! Inline Lucide icons (ISC). See docs/ui.md.

pub(super) fn nav(name: &str) -> &'static str {
    match name {
        "Feeds" => {
            r#"<ellipse cx="12" cy="5" rx="9" ry="3" /><path d="M3 5v14a9 3 0 0 0 18 0V5" /><path d="M3 12a9 3 0 0 0 18 0" />"#
        }
        "Studies" => {
            r#"<path d="M12 5v16" /><path d="M20.001 19A2 2 0 0 0 22 17V5a2 2 0 0 0-1.999-2L16 3.002A5 5 0 0 0 12 5a5 5 0 0 0-4-2H4a2 2 0 0 0-2 2v12a2 2 0 0 0 1.999 2H8a5 5 0 0 1 4 2 5 5 0 0 1 4-2z" />"#
        }
        "Runs" => r#"<path d="m9 18 6-6-6-6" />"#,
        "Ledger" => {
            r#"<path d="M2 6h4" /><path d="M2 10h4" /><path d="M2 14h4" /><path d="M2 18h4" /><rect width="16" height="20" x="4" y="2" rx="2" /><path d="M9.5 8h5" /><path d="M9.5 12H16" /><path d="M9.5 16H14" />"#
        }
        "Jobs" => {
            r#"<path d="M12 12h.01" /><path d="M16 6V4a2 2 0 0 0-2-2h-4a2 2 0 0 0-2 2v2" /><path d="M22 13a18.15 18.15 0 0 1-20 0" /><rect width="20" height="14" x="2" y="6" rx="2" />"#
        }
        "Compare" => r#"<path d="M5 21v-6" /><path d="M12 21V9" /><path d="M19 21V3" />"#,
        "Funnel" => r#"<path d="M2 5h20" /><path d="M6 12h12" /><path d="M9 19h6" />"#,
        _ => "",
    }
}
