---
type: roadmap
tier: 2
duration: 6-8 weeks
status: not-started
tags:
  - tier-2
  - roadmap
prerequisites:
  - "[[Tier 1 — Fundamentals]]"
---

# Tier 2 — Basic Probabilistic Arbitrage

**Goal:** Understand arbitrage theory, learn to identify and model price discrepancies, build your first data pipelines and simulators. No real money yet.

**Duration: 6-8 weeks**

## Sections

### 2.1 Stochastic Calculus (4-5 weeks)

This is the hardest single section of the entire roadmap, but you've built the prerequisites.

#### From Random Walks to Continuous Processes (1 week)
How a [[Random Walk]] with smaller steps converges to [[Brownian Motion]]. What `dW` means — an infinitesimal random increment. What `dS = σdW` means — price moves randomly with volatility σ. [[Geometric Brownian Motion]] `dS/S = μdt + σdW` — the standard stock price model.

#### [[Itô Calculus]] (1 week)
Normal calculus chain rule fails because [[Brownian Motion]] is "rough." [[Itô's Lemma]] provides the correct chain rule for functions of stochastic processes. Given `f(S,t)` where S follows an SDE, compute `df`. Practice this mechanically — it's a tool you'll use constantly.

#### [[Stochastic Differential Equations]] (1 week)
How to read and interpret an SDE. What it means for a process to "solve" an SDE. The paper's `dS = σdW` is the simplest. The appendix uses `dS/S = σdW`. Understand drift vs diffusion terms.

#### Expectations and the PDE Connection (1-2 weeks)
[[Feynman-Kac Theorem]]: expected values of functions of stochastic processes satisfy PDEs. This is why the paper's optimization problem (maximize expected utility) becomes a PDE (the [[HJB Equation]]). You don't need to prove it — understand the connection.

- **Resource:** [[Stochastic Calculus for Finance II — Steven Shreve]], chapters 1-4. Standard textbook, written for finance people. Supplement with MIT OCW 18.S096 lectures 17-21.

### 2.2 Optimization & Control Theory (2-3 weeks)

#### [[Utility Theory]] and [[Risk Aversion]] (3-4 days)
- Why maximize utility instead of raw profit (a dollar lost hurts more than a dollar gained helps)
- [[Exponential Utility]] `U(x) = -exp(-γx)` — the paper's choice. γ = risk aversion parameter. High γ = hate risk. Low γ ≈ risk-neutral.
- [[Reservation Price]] (indifference prices) — the price at which you're equally happy buying or not. This is Definition 1 in [[Avellaneda-Stoikov]] and the key concept.

#### [[Dynamic Programming]] (3-4 days)
- Bellman's principle: an optimal policy from any point onward remains optimal.
- Value functions: `v(state, time) = best expected outcome from here forward`
- Discrete time → [[Bellman Equation]] (recursion). Continuous time → [[HJB Equation]] (PDE).

#### [[HJB Equation]]s (1 week)
- Read the HJB equation in the paper (after equation 13) term by term: time decay, price diffusion, optimal bid/ask contributions.
- The ansatz trick (equation 14): guess the solution form, substitute back, get a simpler equation.
- First-order conditions: set derivatives to zero for optimal δa and δb → equations 18-19.

- **Resource:** [[Algorithmic and High-Frequency Trading — Cartea et al.]], chapters on optimal control. Or Pham, "Continuous-time Stochastic Control and Optimization with Financial Applications," chapters 1-3.

### 2.3 Reading the [[Avellaneda-Stoikov]] Paper (2 weeks)

With all prerequisites in place, work through it with pen and paper.

**Week 1: Sections 1-2**
- Derive value function (equation 3) yourself
- Derive [[Reservation Price]]s (equations 6, 7, 8) — algebra once you understand definitions
- Understand limit order model (section 2.4): how δa, δb control execution probability
- Work through trading intensity (section 2.5): [[Poisson Process]] rates + [[Power Law Distribution]] order sizes + price impact → equation 12

**Week 2: Section 3**
- Follow the HJB derivation
- Understand and reproduce the ansatz substitution
- Work through asymptotic expansion in q (equations 22-28) line by line
- Arrive at equations 29 and 30 — the practical punchline:
  - Reservation price: `r = s - qγσ²(T-t)`
  - Optimal spread: `δa + δb = γσ²(T-t) + (2/γ)ln(1 + γ/k)`
- Study simulation results: why [[Inventory Risk]] management reduces variance at cost of slightly lower returns

### 2.4 Arbitrage Theory & Taxonomy (1 week)

#### Types of Crypto Arbitrage
Understand what each demands and where the competition lives:

- **[[Spatial Arbitrage]]** — same asset, different venue (Binance vs Coinbase, Uniswap vs SushiSwap). Latency-sensitive, highly competitive.
- **[[Triangular Arbitrage]]** — A→B→C→A within one exchange. Math-heavy, competitive.
- **[[Cross-Chain Arbitrage]]** — same asset across L1s/L2s. Bridge risk and finality delays are the challenge.
- **[[CEX-DEX Arbitrage]]** — price discrepancy between on-chain and off-chain. MEV territory.
- **[[Funding Rate Arbitrage]]** — perps vs spot, or perps across venues. More carry trade than pure arb.
- **[[Statistical Arbitrage]]** — not a riskless spread but a probabilistic edge from cross-venue signal extraction. This is where prediction markets come in.

#### The No-Arbitrage Principle and Why Arbs Exist Anyway
In theory, arbitrage opportunities are instantly eliminated. In practice, they persist because of: transaction costs, latency, capital requirements, information asymmetry, risk, and structural market segmentation. Your job is to find where these frictions create persistent (not fleeting) mispricings.

### 2.5 Data Pipeline & Observation (1-2 weeks)

**Build before you trade. Observe before you build.**

#### What to Build
- WebSocket connections to 2-3 CEX APIs (Binance, Bybit — well-documented)
- DEX event listeners or subgraph queries (Uniswap, Curve)
- Prediction market data feed (Polymarket API)
- Store everything timestamped in PostgreSQL or TimescaleDB
- Build a simple dashboard to visualize cross-venue spreads in real time

#### What to Observe
- How fast CEX-CEX spreads close
- How DEX prices lag CEX prices (and by how much)
- How prediction market probability movements correlate with spot price changes
- Realistic latency from your infrastructure to each venue
- Gas costs, withdrawal fees, bridge times — the friction layer that kills paper profits

This is where your web dev and Docker skills directly apply.

- **Resource:** `ccxt` library (unified crypto exchange API), The Graph (DEX subgraphs), Polymarket API docs.

## Prerequisites
- [[Tier 1 — Fundamentals]]

## Unlocks
- [[Tier 3 — Hands-On Niche Markets]]
