# Archived series quality

Version 1 of the archive gate is for offline and paper research. Producers can use the
[fixture](../crates/glitch-data/tests/fixtures/archived-series.json) as a schema example.

```sh
cargo run --locked -p glitch-lab -- validate-series archive.json
cargo run --locked -p glitch-lab -- serve registry.sqlite3 --series-archive archive.json
```

The first command prints a JSON report. Exit 0 means validated, 2 means quarantined,
and 1 means the command could not read or report on the file. The report identifies the
exact input bytes by SHA-256, with a reason, instrument and zero-based observation index
when available. The viewer shows the same report under **Series quality**. Both commands
read the source in place. A quarantine blocks all observation access through
`ValidatedArchive` and leaves the original bytes intact. Preserve the rejected bytes and
report. When upstream evidence changes, regenerate a new archive with its own digest.

## Version 1 rules

- Provide the original listing census independently of the series array, with its source.
  Every census member must have one series record. Keep delisted, rugged and disappeared
  members even when their observations are empty. The gate checks internal completeness.
  Evidence that the original census itself was complete belongs to the archive producer.
- Record observation and publication times as unsigned UTC Unix milliseconds. Observation
  times must strictly increase, and publication times must be nondecreasing and at or after
  the observation and the public listing. Consumers use `ValidatedArchive::as_of` to see
  listings, terminal statuses and observations available at the requested decision time.
- Declare the maximum permissible gap and volume per series. The gap bound applies between
  consecutive observations, and equality is allowed. Declare a volume ceiling in the same
  units as the observations. Prices are positive and volume is between zero and the ceiling.
  Plain decimal strings may have up to 24 digits on either side of the decimal point.
- Check simple returns against the mean and population standard deviation of prior accepted
  returns after 20 warm-up returns. Returns are truncated toward zero to 24 decimal places,
  and a move strictly beyond ten standard deviations is rejected. With zero variance, any
  nonzero deviation from the mean is an outlier. A documented split, dividend, listing or
  funding event can explain a move when it is effective during that interval, available by
  the row's publication time and its price multiplier brings the return inside the band.
  The first qualifying adjustment enters the baseline. Observations retain their source prices.

## Integration scope

This gate covers version 1 archives explicitly passed to it. Native archive adapters, historical
venue session calendars, independent source checks for census and adjustment evidence, and
the #424 loop and morning brief still need integration. A full-file quarantine can exclude
a series because of problems discovered later. A prospective study should freeze input
vintages as they were available and retain rejected files in its evidence.
