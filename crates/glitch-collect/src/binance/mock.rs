//! Offline Binance wire responses. Validation and persistence use the standard collector.

use super::*;

impl Unit {
    /// Collect synthetic records through the archive/checksum and REST parsers.
    /// The caller owns the isolated output directory.
    pub fn collect_mock(
        &self,
        directory: &Path,
        allow_rest_tail: bool,
        now_ms: u64,
    ) -> Result<Outcome, Failure> {
        if !self.is_complete(now_ms) {
            return Err(Failure::Declaration);
        }
        let unpublished = self.kind == UnitKind::Day
            && self.end_ms > now_ms.saturating_sub(DAY_MS)
            && self.feed.usd_m != Some(UsdM::FundingRate)
            && (self.feed.usd_m.is_none() || allow_rest_tail);
        let mut archive = None;
        collect_with(self, directory, allow_rest_tail, true, &mut |url, _| {
            let (status, bytes) = if url.ends_with(".zip") && unpublished {
                (404, Vec::new())
            } else if url.ends_with(".zip") {
                let bytes = self.mock_zip()?;
                archive = Some(sha256_hex(&bytes));
                (200, bytes)
            } else if url.ends_with(".CHECKSUM") {
                let digest = archive.as_deref().ok_or(Error::InvalidPacing)?;
                (200, format!("{digest}  {}.zip\n", self.name()).into_bytes())
            } else {
                (200, self.mock_rest(url)?)
            };
            Ok(RawResponse {
                status,
                bytes,
                received_ms: now_ms,
                round_trip_ms: if url.ends_with(".zip") { 43 } else { 27 },
            })
        })
    }

    fn mock_zip(&self) -> Result<Vec<u8>, Error> {
        let scale = if self.feed.usd_m.is_none() && self.start_ms >= MICROSECOND_CUTOVER_MS {
            1000
        } else {
            1
        };
        let mut csv = Vec::new();
        if self.feed.usd_m == Some(UsdM::FundingRate) {
            csv = self.mock_funding_csv()?;
        } else {
            for start in (self.start_ms..self.end_ms).step_by(self.feed.step_ms as usize) {
                let end = (start + self.feed.step_ms) * scale - 1;
                let [open, high, low, close] =
                    crate::mock_candles::prices(start, self.feed.step_ms);
                writeln!(
                    csv,
                    "{},{open},{high},{low},{close},12,{end},1200,5,6,600,0",
                    start * scale
                )?;
            }
        }
        let mut child = Command::new("python3")
            .args(["-I", "-c", include_str!("../../mock/zip_csv.py")])
            .arg(format!("{}.csv", self.name()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let write = child
            .stdin
            .take()
            .ok_or(Error::InvalidPacing)?
            .write_all(&csv);
        let result = child.wait_with_output()?;
        write?;
        if !result.status.success() {
            return Err(std::io::Error::other("could not generate mock Binance ZIP").into());
        }
        Ok(result.stdout)
    }

    fn mock_rest(&self, url: &str) -> Result<Vec<u8>, Error> {
        let bound = |key| -> Result<u64, Error> {
            url.split_once('?')
                .into_iter()
                .flat_map(|(_, query)| query.split('&'))
                .filter_map(|field| field.split_once('='))
                .find(|(name, _)| *name == key)
                .and_then(|(_, value)| value.parse().ok())
                .ok_or(Error::InvalidPacing)
        };
        self.mock_klines(bound("startTime")?, bound("endTime")?)
    }

    fn mock_funding_csv(&self) -> Result<Vec<u8>, std::io::Error> {
        let mut csv = Vec::new();
        writeln!(csv, "calc_time,funding_interval_hours,last_funding_rate")?;
        for start in (self.start_ms..self.end_ms).step_by((8 * HOUR_MS) as usize) {
            writeln!(csv, "{start},8,0.0001")?;
        }
        Ok(csv)
    }

    /// Parse simulated wire data through the production parser.
    pub fn mock_sample(&self) -> Result<Value, Failure> {
        if self.feed.usd_m == Some(UsdM::FundingRate) {
            let csv = self.mock_funding_csv().map_err(Error::from)?;
            let mut rows = parse_funding(csv.as_slice(), self, &sha256_hex(&csv))?;
            rows.truncate(3);
            return Ok(serde_json::to_value(rows)?);
        }
        let bytes = self.mock_klines(self.start_ms, self.start_ms)?;
        Ok(serde_json::to_value(rest_rows(
            self,
            &bytes,
            1,
            0,
            &sha256_hex(&bytes),
        )?)?)
    }

    fn mock_klines(&self, start: u64, end: u64) -> Result<Vec<u8>, Error> {
        let rows: Vec<_> = (start..=end)
            .step_by(self.feed.step_ms as usize)
            .map(|start| {
                let [open, high, low, close] =
                    crate::mock_candles::prices(start, self.feed.step_ms);
                json!([
                    start,
                    open.to_string(),
                    high.to_string(),
                    low.to_string(),
                    close.to_string(),
                    "12",
                    start + self.feed.step_ms - 1,
                    "1200",
                    5,
                    "6",
                    "600",
                    "0"
                ])
            })
            .collect();
        Ok(serde_json::to_vec(&rows)?)
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn spot_and_usd_m_use_archive_and_rest_wire_formats() {
        let path = tempfile::tempdir().unwrap();
        for feed in [
            Feed::new("BTCUSDT", "1m").unwrap(),
            Feed::usd_m(UsdM::Klines, "BTCUSDT", "1m").unwrap(),
            Feed::usd_m(UsdM::MarkPriceKlines, "BTCUSDT", "1h").unwrap(),
        ] {
            let archive = Unit::new(feed.clone(), "2025-01-01").unwrap();
            let rest = Unit::new(feed, "2025-01-02").unwrap();
            assert!(matches!(
                archive
                    .collect_mock(path.path(), true, rest.end_ms)
                    .unwrap(),
                Outcome::Archived(_)
            ));
            assert!(matches!(
                rest.collect_mock(path.path(), true, rest.end_ms).unwrap(),
                Outcome::Rest(_)
            ));
            assert!(!archive.candle_windows(path.path()).unwrap()[0].from_rest);
            assert!(rest.candle_windows(path.path()).unwrap()[0].from_rest);
        }
        let funding = Unit::new(
            Feed::usd_m(UsdM::FundingRate, "BTCUSDT", "").unwrap(),
            "2025-01-02",
        )
        .unwrap();
        assert!(matches!(
            funding
                .collect_mock(path.path(), true, funding.end_ms)
                .unwrap(),
            Outcome::Archived(3)
        ));
        assert_eq!(funding.load_funding(path.path()).unwrap().len(), 3);
    }
}
