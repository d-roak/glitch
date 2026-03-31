#!/usr/bin/env python3
"""
risk/pnl_tracker.py — Live PnL tracking and daily exposure report.

Reads fill records from a JSONL fills log and produces:
  - Per-market realized and unrealized PnL
  - Daily exposure summary (total notional, win/loss count)
  - Drawdown warning when equity drawdown from peak exceeds 5%
  - Markdown report saved to reports/YYYY-MM-DD-exposure.md
  - JSON data saved to reports/YYYY-MM-DD-exposure.json

Fill record format (one JSON object per line):
  {
    "id": "t1",
    "order_id": "o1",
    "symbol": "TRUMP-YES",
    "side": "buy",          // "buy" | "sell"
    "quantity": "100",
    "price": "0.42",
    "fee": "0.01",          // optional, defaults to 0
    "timestamp": "2026-01-15T12:00:00Z"
  }

Usage:
    python risk/pnl_tracker.py [--fills PATH] [--reports-dir PATH] [--date YYYY-MM-DD]
"""

from __future__ import annotations

import argparse
import json
import logging
import sys
from dataclasses import dataclass, field
from datetime import date, datetime, timezone
from decimal import Decimal
from pathlib import Path

logging.basicConfig(
    level=logging.INFO,
    format="%(asctime)s %(levelname)s %(message)s",
    datefmt="%Y-%m-%dT%H:%M:%SZ",
)
log = logging.getLogger(__name__)

DRAWDOWN_WARN_PCT = Decimal("0.05")  # 5%
FILLS_DEFAULT = Path("data/fills.jsonl")
REPORTS_DEFAULT = Path("reports")


# ---------------------------------------------------------------------------
# Data types
# ---------------------------------------------------------------------------


@dataclass
class Fill:
    id: str
    order_id: str
    symbol: str
    side: str        # "buy" | "sell"
    quantity: Decimal
    price: Decimal
    fee: Decimal
    timestamp: datetime

    @classmethod
    def from_dict(cls, d: dict) -> "Fill":
        return cls(
            id=d["id"],
            order_id=d["order_id"],
            symbol=d["symbol"],
            side=d["side"].lower(),
            quantity=Decimal(str(d["quantity"])),
            price=Decimal(str(d["price"])),
            fee=Decimal(str(d.get("fee", "0"))),
            timestamp=_parse_ts(d["timestamp"]),
        )


def _parse_ts(ts: str) -> datetime:
    """Parse RFC-3339 / ISO-8601 timestamp to UTC datetime."""
    if ts.endswith("Z"):
        ts = ts[:-1] + "+00:00"
    dt = datetime.fromisoformat(ts)
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt.astimezone(timezone.utc)


@dataclass
class Position:
    symbol: str
    net_qty: Decimal = field(default_factory=lambda: Decimal("0"))
    avg_cost: Decimal = field(default_factory=lambda: Decimal("0"))
    realized_pnl: Decimal = field(default_factory=lambda: Decimal("0"))
    wins: int = 0
    losses: int = 0

    def apply_fill(self, qty: Decimal, price: Decimal, fee: Decimal, side: str) -> Decimal:
        """Apply a fill and return the realized PnL delta (fees included)."""
        pnl_delta = Decimal("0")
        if side == "buy":
            new_qty = self.net_qty + qty
            if new_qty == Decimal("0"):
                self.avg_cost = Decimal("0")
            else:
                # Weighted-average cost basis (mirrors Rust monitors.rs)
                self.avg_cost = (self.avg_cost * self.net_qty + price * qty) / new_qty
            self.net_qty = new_qty
        else:  # sell
            closed = min(qty, max(self.net_qty, Decimal("0")))
            if closed > Decimal("0"):
                pnl_delta = (price - self.avg_cost) * closed
                self.realized_pnl += pnl_delta
                if pnl_delta >= Decimal("0"):
                    self.wins += 1
                else:
                    self.losses += 1
            self.net_qty -= qty
            if self.net_qty == Decimal("0"):
                self.avg_cost = Decimal("0")
        self.realized_pnl -= fee
        pnl_delta -= fee
        return pnl_delta

    def notional(self, mark_price: Decimal | None = None) -> Decimal:
        """Current position notional value."""
        price = mark_price if mark_price is not None else self.avg_cost
        return abs(self.net_qty) * price

    def unrealized_pnl(self, mark_price: Decimal | None = None) -> Decimal:
        """Unrealized PnL = net_qty × (mark − avg_cost). Zero if no mark."""
        if mark_price is None or self.net_qty == Decimal("0"):
            return Decimal("0")
        return self.net_qty * (mark_price - self.avg_cost)


@dataclass
class PnLTracker:
    positions: dict[str, Position] = field(default_factory=dict)
    daily_pnl: Decimal = field(default_factory=lambda: Decimal("0"))
    _day: date | None = field(default=None, repr=False)
    _peak_equity: Decimal = field(default_factory=lambda: Decimal("0"), repr=False)

    def record_fill(self, fill: Fill) -> None:
        fill_date = fill.timestamp.date()
        if self._day is None:
            self._day = fill_date
        elif fill_date > self._day:
            self.daily_pnl = Decimal("0")
            self._day = fill_date

        pos = self.positions.setdefault(fill.symbol, Position(symbol=fill.symbol))
        delta = pos.apply_fill(fill.quantity, fill.price, fill.fee, fill.side)
        self.daily_pnl += delta

        self._check_drawdown()

    def _check_drawdown(self) -> None:
        total_realized = self.total_realized_pnl()
        if total_realized > self._peak_equity:
            self._peak_equity = total_realized
        elif self._peak_equity > Decimal("0"):
            drawdown = (self._peak_equity - total_realized) / self._peak_equity
            if drawdown >= DRAWDOWN_WARN_PCT:
                log.warning(
                    "DRAWDOWN ALERT: realized equity has fallen %.1f%% from peak "
                    "(peak=$%.4f, current=$%.4f)",
                    float(drawdown * 100),
                    float(self._peak_equity),
                    float(total_realized),
                )

    def total_realized_pnl(self) -> Decimal:
        return sum(p.realized_pnl for p in self.positions.values())

    def total_unrealized_pnl(self, mark_prices: dict[str, Decimal] | None = None) -> Decimal:
        mp = mark_prices or {}
        return sum(p.unrealized_pnl(mp.get(sym)) for sym, p in self.positions.items())

    def total_notional(self, mark_prices: dict[str, Decimal] | None = None) -> Decimal:
        mp = mark_prices or {}
        return sum(p.notional(mp.get(sym)) for sym, p in self.positions.items())


# ---------------------------------------------------------------------------
# I/O helpers
# ---------------------------------------------------------------------------


def load_fills(path: Path, target_date: date | None = None) -> list[Fill]:
    """Load fills from a JSONL file, optionally filtered to a single date."""
    fills: list[Fill] = []
    if not path.exists():
        log.warning("Fills file not found: %s — starting with empty history", path)
        return fills
    with path.open() as f:
        for lineno, line in enumerate(f, 1):
            line = line.strip()
            if not line:
                continue
            try:
                d = json.loads(line)
                fill = Fill.from_dict(d)
                if target_date is None or fill.timestamp.date() == target_date:
                    fills.append(fill)
            except Exception as exc:
                log.warning("Skipping malformed fill at line %d: %s", lineno, exc)
    return fills


def build_report(
    tracker: PnLTracker,
    report_date: date,
    mark_prices: dict[str, Decimal] | None = None,
) -> str:
    """Produce a human-readable Markdown exposure report."""
    mp = mark_prices or {}
    total_notional = tracker.total_notional(mp)
    total_realized = tracker.total_realized_pnl()
    total_unrealized = tracker.total_unrealized_pnl(mp)
    open_count = sum(1 for p in tracker.positions.values() if p.net_qty != 0)
    total_wins = sum(p.wins for p in tracker.positions.values())
    total_losses = sum(p.losses for p in tracker.positions.values())

    lines = [
        f"# Daily Exposure Report — {report_date}",
        "",
        "## Summary",
        "",
        "| Metric | Value |",
        "|--------|-------|",
        f"| Total Notional | ${total_notional:.4f} |",
        f"| Realized PnL | ${total_realized:.4f} |",
        f"| Unrealized PnL | ${total_unrealized:.4f} |",
        f"| Open Positions | {open_count} |",
        f"| Winning Trades | {total_wins} |",
        f"| Losing Trades | {total_losses} |",
        "",
        "## Per-Market Breakdown",
        "",
        "| Market | Net Qty | Avg Cost | Mark | Realized PnL | Unrealized PnL | Notional |",
        "|--------|---------|----------|------|-------------|----------------|----------|",
    ]

    for sym, pos in sorted(tracker.positions.items()):
        mark = mp.get(sym)
        mark_str = f"${mark:.4f}" if mark is not None else "N/A"
        lines.append(
            f"| {sym} | {pos.net_qty:.4f} | ${pos.avg_cost:.4f} | {mark_str}"
            f" | ${pos.realized_pnl:.4f} | ${pos.unrealized_pnl(mark):.4f}"
            f" | ${pos.notional(mark):.4f} |"
        )

    lines += [
        "",
        "---",
        f"*Generated at {datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')}*",
    ]
    return "\n".join(lines)


def save_report(report: str, reports_dir: Path, report_date: date) -> Path:
    reports_dir.mkdir(parents=True, exist_ok=True)
    path = reports_dir / f"{report_date}-exposure.md"
    path.write_text(report)
    log.info("Report saved to %s", path)
    return path


def save_json(
    tracker: PnLTracker,
    reports_dir: Path,
    report_date: date,
    mark_prices: dict[str, Decimal] | None = None,
) -> Path:
    mp = mark_prices or {}
    data = {
        "date": str(report_date),
        "total_notional": str(tracker.total_notional(mp)),
        "realized_pnl": str(tracker.total_realized_pnl()),
        "unrealized_pnl": str(tracker.total_unrealized_pnl(mp)),
        "markets": {
            sym: {
                "net_qty": str(pos.net_qty),
                "avg_cost": str(pos.avg_cost),
                "realized_pnl": str(pos.realized_pnl),
                "unrealized_pnl": str(pos.unrealized_pnl(mp.get(sym))),
                "notional": str(pos.notional(mp.get(sym))),
                "wins": pos.wins,
                "losses": pos.losses,
            }
            for sym, pos in sorted(tracker.positions.items())
        },
    }
    reports_dir.mkdir(parents=True, exist_ok=True)
    path = reports_dir / f"{report_date}-exposure.json"
    path.write_text(json.dumps(data, indent=2))
    log.info("JSON data saved to %s", path)
    return path


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="PnL tracker and daily exposure report")
    parser.add_argument(
        "--fills", type=Path, default=FILLS_DEFAULT,
        help="Path to fills JSONL file (default: data/fills.jsonl)",
    )
    parser.add_argument(
        "--reports-dir", type=Path, default=REPORTS_DEFAULT,
        help="Directory for output reports (default: reports/)",
    )
    parser.add_argument(
        "--date", type=date.fromisoformat, default=date.today(),
        help="Report date YYYY-MM-DD (default: today)",
    )
    args = parser.parse_args(argv)

    fills = load_fills(args.fills, target_date=args.date)
    log.info("Loaded %d fills for %s", len(fills), args.date)

    tracker = PnLTracker()
    for fill in fills:
        tracker.record_fill(fill)

    report = build_report(tracker, args.date)
    print(report)
    save_report(report, args.reports_dir, args.date)
    save_json(tracker, args.reports_dir, args.date)
    return 0


if __name__ == "__main__":
    sys.exit(main())
