#!/usr/bin/env python3
"""
Polymarket data dashboard — price history and market overview.

Reads candle data written by the GLI-19 accumulate cron and generates a
self-contained HTML report with embedded price history charts and a
market summary table.

Usage:
    python visualization/polymarket_dashboard.py [OPTIONS]

Options:
    --data-dir DIR    Data directory
                      (default: $GLITCH_DATA_DIR/polymarket or
                       ~/.local/share/glitch/polymarket)
    --top N           Number of top markets to display (default: 10)
    --output FILE     Output HTML file (default: polymarket_dashboard.html)
    --no-api          Skip live Polymarket API calls; use condition IDs as names
    --help            Show this help

Dependencies (available in research/.venv):
    pip install pandas matplotlib requests
"""

import base64
import io
import json
import os
import sys
from datetime import datetime, timezone, timedelta
from pathlib import Path

try:
    import pandas as pd
except ImportError:
    sys.exit("pandas is required: pip install pandas")

try:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    import matplotlib.dates as mdates
    from matplotlib.gridspec import GridSpec
except ImportError:
    sys.exit("matplotlib is required: pip install matplotlib")

try:
    import requests
    HAS_REQUESTS = True
except ImportError:
    HAS_REQUESTS = False

CLOB_BASE = "https://clob.polymarket.com"


# ── Helpers ────────────────────────────────────────────────────────────────

def data_dir_default() -> Path:
    env = os.environ.get("GLITCH_DATA_DIR")
    if env:
        return Path(env) / "polymarket"
    xdg = os.environ.get("XDG_DATA_HOME")
    if xdg:
        return Path(xdg) / "glitch" / "polymarket"
    return Path.home() / ".local" / "share" / "glitch" / "polymarket"


def load_candles(path: Path) -> pd.DataFrame:
    rows = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            try:
                obj = json.loads(line)
                rows.append({"t": int(obj["t"]), "p": float(obj["p"])})
            except (json.JSONDecodeError, KeyError, ValueError):
                continue
    if not rows:
        return pd.DataFrame(columns=["t", "p", "dt"])
    df = pd.DataFrame(rows)
    df["dt"] = pd.to_datetime(df["t"], unit="s", utc=True)
    df.sort_values("dt", inplace=True)
    df.reset_index(drop=True, inplace=True)
    return df


def fetch_market_meta(condition_ids: list) -> dict:
    """Fetch market question and volume from Polymarket CLOB API."""
    meta = {}
    if not HAS_REQUESTS:
        return meta
    for cid in condition_ids:
        try:
            resp = requests.get(f"{CLOB_BASE}/markets/{cid}", timeout=10)
            if resp.status_code == 200:
                data = resp.json()
                meta[cid] = {
                    "question": data.get("question", cid),
                    "volume": data.get("volume"),
                }
        except Exception:
            pass
    return meta


def parse_args() -> dict:
    args = sys.argv[1:]
    opts = {
        "data_dir": None,
        "top": 10,
        "output": "polymarket_dashboard.html",
        "no_api": False,
    }
    i = 0
    while i < len(args):
        a = args[i]
        if a in ("--help", "-h"):
            print(__doc__)
            sys.exit(0)
        elif a == "--data-dir" and i + 1 < len(args):
            opts["data_dir"] = args[i + 1]
            i += 2
        elif a == "--top" and i + 1 < len(args):
            opts["top"] = int(args[i + 1])
            i += 2
        elif a == "--output" and i + 1 < len(args):
            opts["output"] = args[i + 1]
            i += 2
        elif a == "--no-api":
            opts["no_api"] = True
            i += 1
        else:
            print(f"unknown argument: {a}", file=sys.stderr)
            sys.exit(1)
    return opts


def fmt_price(p) -> str:
    if p is None:
        return "—"
    return f"{p:.3f}"


def fmt_change(change, pct) -> str:
    if change is None:
        return "—"
    sign = "+" if change >= 0 else ""
    return f"{sign}{change:.3f} ({sign}{pct:.1f}%)"


def fmt_volume(v) -> str:
    if v is None:
        return "—"
    try:
        v = float(v)
        if v >= 1_000_000:
            return f"${v / 1_000_000:.1f}M"
        elif v >= 1_000:
            return f"${v / 1_000:.0f}K"
        return f"${v:.0f}"
    except (TypeError, ValueError):
        return str(v)


def truncate(s: str, n: int) -> str:
    return s if len(s) <= n else s[: n - 1] + "…"


# ── Chart rendering ────────────────────────────────────────────────────────

def render_charts_png(selected: list, meta: dict, cols: int = 2) -> str:
    """Render all price history charts into one PNG, returned as base64."""
    n = len(selected)
    rows = (n + cols - 1) // cols

    fig_width = cols * 7
    fig_height = rows * 3.2 + 0.6

    fig, axes = plt.subplots(rows, cols, figsize=(fig_width, fig_height))
    fig.patch.set_facecolor("#fafafa")

    # Flatten axes into a list, padding if needed
    if rows == 1 and cols == 1:
        axes_flat = [axes]
    elif rows == 1:
        axes_flat = list(axes)
    else:
        axes_flat = [ax for row in axes for ax in row]

    colors = [
        "#2196F3", "#4CAF50", "#FF9800", "#E91E63", "#9C27B0",
        "#00BCD4", "#FF5722", "#607D8B", "#795548", "#009688",
    ]

    for idx, market in enumerate(selected):
        ax = axes_flat[idx]
        df = market["df"]
        cid = market["condition_id"]
        color = colors[idx % len(colors)]

        question = meta.get(cid, {}).get("question", cid)
        title = truncate(question, 60)

        ax.plot(df["dt"].dt.to_pydatetime(), df["p"], color=color, linewidth=1.5)
        ax.axhline(0.5, color="#999", linewidth=0.8, linestyle="--", alpha=0.7)
        ax.set_ylim(0, 1)
        ax.set_title(title, fontsize=8, pad=4)
        ax.set_facecolor("white")
        ax.tick_params(axis="both", labelsize=7)
        ax.xaxis.set_major_formatter(mdates.DateFormatter("%b %d"))
        ax.xaxis.set_major_locator(mdates.AutoDateLocator(maxticks=5))
        plt.setp(ax.xaxis.get_majorticklabels(), rotation=30, ha="right")
        ax.grid(True, alpha=0.3, linewidth=0.5)
        for spine in ax.spines.values():
            spine.set_color("#ddd")

    # Hide unused axes
    for idx in range(len(selected), len(axes_flat)):
        axes_flat[idx].set_visible(False)

    fig.suptitle(
        "Price History (daily candles — dashed = 50%)",
        fontsize=12,
        y=1.01,
        fontweight="bold",
    )
    fig.tight_layout()

    buf = io.BytesIO()
    fig.savefig(buf, format="png", dpi=120, bbox_inches="tight", facecolor="#fafafa")
    plt.close(fig)
    buf.seek(0)
    return base64.b64encode(buf.read()).decode("ascii")


# ── HTML generation ────────────────────────────────────────────────────────

def build_table_html(overview: list) -> str:
    rows_html = []
    for i, r in enumerate(overview):
        bg = "#f7f9fc" if i % 2 == 0 else "#ffffff"
        change = r["change_24h"]
        if change is not None and change > 0.01:
            change_style = "color:#2e7d32;font-weight:600"
        elif change is not None and change < -0.01:
            change_style = "color:#c62828;font-weight:600"
        else:
            change_style = ""

        rows_html.append(f"""
  <tr style="background:{bg}">
    <td style="max-width:380px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap"
        title="{r['question']}">{truncate(r['question'], 80)}</td>
    <td style="text-align:right;font-family:monospace">{fmt_price(r['current_price'])}</td>
    <td style="text-align:right;font-family:monospace;{change_style}">{fmt_change(r['change_24h'], r['change_pct'])}</td>
    <td style="text-align:right;font-family:monospace">{fmt_volume(r['volume'])}</td>
    <td style="text-align:right">{r['candle_count']}</td>
    <td style="text-align:right">{r['latest_dt'].strftime('%Y-%m-%d')}</td>
  </tr>""")

    return f"""<table>
<thead>
  <tr>
    <th>Market</th>
    <th style="text-align:right">Current Price</th>
    <th style="text-align:right">24h Change</th>
    <th style="text-align:right">Volume</th>
    <th style="text-align:right">Candles</th>
    <th style="text-align:right">Last Updated</th>
  </tr>
</thead>
<tbody>{"".join(rows_html)}
</tbody>
</table>"""


def build_html(
    overview: list,
    chart_b64: str,
    data_dir: Path,
    generated_at: str,
) -> str:
    table_html = build_table_html(overview)
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>Polymarket Dashboard</title>
<style>
  *, *::before, *::after {{ box-sizing: border-box; }}
  body {{
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
    background: #f0f2f5;
    margin: 0;
    padding: 20px;
    color: #1a1a2e;
  }}
  h1 {{ font-size: 1.7rem; margin: 0 0 4px; }}
  .meta {{
    color: #666;
    font-size: 0.82rem;
    margin-bottom: 24px;
  }}
  .meta code {{
    background: #e8eaf6;
    padding: 1px 5px;
    border-radius: 3px;
    font-size: 0.80rem;
  }}
  .card {{
    background: white;
    border-radius: 10px;
    padding: 20px 24px;
    box-shadow: 0 1px 6px rgba(0,0,0,0.08);
    margin-bottom: 24px;
  }}
  .card h2 {{
    font-size: 1.05rem;
    margin: 0 0 14px;
    color: #1565C0;
    border-bottom: 2px solid #E3F2FD;
    padding-bottom: 8px;
  }}
  table {{
    width: 100%;
    border-collapse: collapse;
    font-size: 0.88rem;
  }}
  thead tr {{
    background: #1565C0;
    color: white;
  }}
  th, td {{
    padding: 9px 12px;
    text-align: left;
  }}
  tbody tr:hover {{ background: #e3f2fd !important; }}
  .chart-img {{
    width: 100%;
    height: auto;
    display: block;
    border-radius: 4px;
  }}
</style>
</head>
<body>
<h1>Polymarket Dashboard</h1>
<div class="meta">
  Generated {generated_at}&nbsp;&nbsp;|&nbsp;&nbsp;
  Data from <code>{data_dir}</code>&nbsp;&nbsp;|&nbsp;&nbsp;
  {len(overview)} markets shown
</div>

<div class="card">
  <h2>Market Overview</h2>
  {table_html}
</div>

<div class="card">
  <h2>Price History</h2>
  <img class="chart-img" src="data:image/png;base64,{chart_b64}"
       alt="Price history charts">
</div>
</body>
</html>"""


# ── Main ───────────────────────────────────────────────────────────────────

def main():
    opts = parse_args()
    data_dir = Path(opts["data_dir"]) if opts["data_dir"] else data_dir_default()

    if not data_dir.exists():
        sys.exit(
            f"data directory not found: {data_dir}\n"
            "Run the accumulate cron first, or pass --data-dir."
        )

    candle_files = sorted(data_dir.glob("*_candles.jsonl"))
    if not candle_files:
        sys.exit(f"no *_candles.jsonl files found in {data_dir}")

    print(f"Found {len(candle_files)} candle files in {data_dir}")

    # Load all markets and rank by candle count
    markets = []
    for path in candle_files:
        # path.name = "0xabc_candles.jsonl" → condition_id = "0xabc"
        cid = path.name[: -len("_candles.jsonl")]
        df = load_candles(path)
        if len(df) == 0:
            continue
        markets.append({
            "condition_id": cid,
            "path": path,
            "candle_count": len(df),
            "df": df,
            "latest_price": df["p"].iloc[-1],
            "latest_dt": df["dt"].iloc[-1],
        })

    if not markets:
        sys.exit("no usable candle data found")

    markets.sort(key=lambda m: m["candle_count"], reverse=True)
    selected = markets[: opts["top"]]
    print(f"Selected top {len(selected)} markets by candle count")

    # Optional: fetch market names + volume from API
    meta = {}
    if not opts["no_api"]:
        print("Fetching market metadata from Polymarket API…")
        cids = [m["condition_id"] for m in selected]
        meta = fetch_market_meta(cids)
        print(f"  Got metadata for {len(meta)}/{len(cids)} markets")

    # Build overview rows
    now_utc = datetime.now(timezone.utc)
    overview = []
    for m in selected:
        cid = m["condition_id"]
        df = m["df"]
        question = meta.get(cid, {}).get("question", cid)

        current_price = m["latest_price"]

        cutoff = now_utc - timedelta(hours=24)
        past = df[df["dt"] <= cutoff]
        if not past.empty:
            price_24h_ago = past["p"].iloc[-1]
            change_24h = current_price - price_24h_ago
            change_pct = (change_24h / price_24h_ago * 100) if price_24h_ago else 0.0
        else:
            change_24h = None
            change_pct = None

        overview.append({
            "condition_id": cid,
            "question": question,
            "current_price": current_price,
            "change_24h": change_24h,
            "change_pct": change_pct,
            "volume": meta.get(cid, {}).get("volume"),
            "candle_count": m["candle_count"],
            "latest_dt": m["latest_dt"],
        })

    # Render charts
    print("Rendering charts…")
    cols = 2 if len(selected) > 1 else 1
    chart_b64 = render_charts_png(selected, meta, cols=cols)

    # Build and write HTML
    generated_at = now_utc.strftime("%Y-%m-%d %H:%M UTC")
    html = build_html(overview, chart_b64, data_dir, generated_at)

    out_path = Path(opts["output"])
    out_path.write_text(html, encoding="utf-8")
    size_kb = out_path.stat().st_size // 1024
    print(f"\nDashboard written to: {out_path.resolve()} ({size_kb} KB)")
    print(f"Open in browser:       xdg-open {out_path}  (or just double-click the file)")


if __name__ == "__main__":
    main()
