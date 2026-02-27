---
type: MOC
tags:
  - MOC
  - infrastructure
---

# Infrastructure — Map of Content

## Data Pipeline
- WebSocket connections (CEX APIs)
- DEX event listeners / subgraph queries
- Prediction market data feeds
- TimescaleDB for time-series storage
- Redis for real-time state

## Execution Systems
- Order management
- Atomic on-chain execution (smart contracts)
- Gas optimization
- Nonce management
- Kill switches

## Monitoring & Alerting
- Real-time P&L dashboards
- Strategy health metrics
- Anomaly detection
- Automated kill switches

## Libraries & Tools
- `ccxt` — unified crypto exchange API
- `web3.py` / `ethers.js` — on-chain interaction
- `numpy`, `pandas`, `scipy`, `statsmodels` — analysis
- `vectorbt` / Backtrader — backtesting
- The Graph — DEX subgraphs
- Nansen, Arkham — wallet labeling

## Architecture Patterns
- Event-driven vs polling
- Python for research, Rust/C++ for execution
- Data flow: ingestion → normalization → storage → features → signal → execution
