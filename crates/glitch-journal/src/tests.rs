use super::*;

#[test]
fn transition_table() {
    use State::{Accepted, Pending, Reconciled, Rejected, Unknown};
    use VenueStatus::{Canceled, Filled, Open};
    let states = [
        Pending,
        Accepted,
        Rejected,
        Unknown,
        Reconciled(Open),
        Reconciled(Filled),
        Reconciled(Canceled),
        Reconciled(VenueStatus::Rejected),
    ];
    // Each row lists the permitted next states for the corresponding state above.
    let allowed: [&[State]; 8] = [
        &[
            Accepted,
            Rejected,
            Unknown,
            Reconciled(Open),
            Reconciled(Filled),
            Reconciled(Canceled),
            Reconciled(VenueStatus::Rejected),
        ],
        &[
            Unknown,
            Reconciled(Open),
            Reconciled(Filled),
            Reconciled(Canceled),
            Reconciled(VenueStatus::Rejected),
        ],
        &[],
        &[
            Reconciled(Open),
            Reconciled(Filled),
            Reconciled(Canceled),
            Reconciled(VenueStatus::Rejected),
        ],
        &[
            Unknown,
            Reconciled(Open),
            Reconciled(Filled),
            Reconciled(Canceled),
            Reconciled(VenueStatus::Rejected),
        ],
        &[],
        &[],
        &[],
    ];
    for (from, allowed_next) in states.into_iter().zip(allowed) {
        for to in states {
            assert_eq!(
                from.permits(to),
                allowed_next.contains(&to),
                "{from:?} -> {to:?}"
            );
        }
    }
}
