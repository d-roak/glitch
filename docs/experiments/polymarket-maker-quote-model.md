# Binary maker quote model

This paper-only component computes desired UP bid and ask prices for a
validated BTC, ETH or SOL up/down contract. Live eligibility is false.
For example, with fair UP probability 0.50, one net UP share and one
minute remaining, the fixture's reservation is 0.49. Its intended width
is about 0.0299. A 0.01 tick widens that to 0.04 (0.47 bid, 0.51 ask).
A 0.001 tick gives a width of 0.030 (0.475 bid, 0.505 ask).

The model adapts the reservation price and approximate width from
[Avellaneda and Stoikov (2008)](https://doi.org/10.1080/14697680701381228).
It clamps the reservation in probability-price space to
`[tick, 1 - tick]` before placing half the width on either side. Net
inventory is UP shares minus DOWN shares. Time is remaining contract
milliseconds divided by 60,000, so variance is in squared probability-price
units per minute and intensity decay is per unit of probability price. The
calculation uses the existing 60-digit decimal context.

The caller supplies a point-in-time model probability, variance and
intensity decay. The book is used for passivity checks. Prices round down
for bids and up for asks, and a crossing price moves one tick outside the
opposite best. A side with no price inside the binary bounds is omitted.
The caller supplies the current market tick and matching book each time.
Realized width describes the two feasible prices on that snapshot.

The fixtures establish price behavior only. Calibration against archived
outcomes, per-bucket tape fits, mirror routing, lot sizing, inventory and
portfolio controls, and stateful replay remain open. No study declaration
has been frozen, no registry run has been recorded, and no market or
performance evidence has been produced. The replay should reuse the
existing binary book's strict trade-through rule and keep reward programs
outside PnL.
