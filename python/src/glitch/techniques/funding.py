"""Fixed 24-hour funding signal with unhedged price exposure."""

from __future__ import annotations

from array import array
from collections import deque
from decimal import Decimal

from ._inputs import Batch, FundingEvent

HOUR_MS = 3_600_000


class FundingCarry:
    def signal(self, batch: Batch, params: None, /) -> array[int]:
        batch.validate_closes()
        funding = batch.funding
        if any(not event.rate.is_finite() for event in funding):
            raise ValueError("funding rates must be finite")
        if any(
            right.time_ms // HOUR_MS != left.time_ms // HOUR_MS + 1
            for left, right in zip(funding, funding[1:], strict=False)
        ):
            raise ValueError("funding must contain one chronologically ordered event per consecutive hour")
        signals = array("b")
        observed: deque[FundingEvent] = deque(maxlen=24)
        cursor = 0
        for candle in batch.candles:
            # Funding at the next open must be excluded from this close's direction.
            while cursor < len(funding) and funding[cursor].time_ms < candle.end_ms:
                observed.append(funding[cursor])
                cursor += 1
            if len(observed) < 24 or observed[-1].time_ms // HOUR_MS != (candle.end_ms - 1) // HOUR_MS:
                signals.append(0)
                continue
            average = sum((event.rate for event in observed), Decimal(0)) / 24
            signals.append(-1 if average > Decimal("0.00001") else 1 if average < Decimal("-0.00001") else 0)
        return signals
