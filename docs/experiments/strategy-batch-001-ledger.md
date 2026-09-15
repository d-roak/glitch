# Strategy trial ledger

Exploratory reused history. No live eligibility. Each market starts with a separate simulated 100 USDC.

Returns and drawdowns are percentages. Win rates use net round-trip P&L after fees, slippage and modeled funding.
The Wilson lower bound is descriptive and assumes independent trades; serial dependence and multiple testing invalidate a confidence claim.
Profit factor is undefined without losses. A high win rate cannot override a negative expectancy.

## trend_8_32

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -3.13 | -14.71 | -7.28 | -16.40 | 198 | 33.33 | 27.14 | 0.91 | 2/5 | 0/5 | no |
| ETH | -8.27 | -19.42 | -16.19 | -23.21 | 201 | 27.86 | 22.12 | 0.82 | 3/5 | 1/5 | no |
| SOL | -4.24 | -14.55 | -14.48 | -18.90 | 178 | 33.15 | 26.65 | 0.91 | 2/5 | 1/5 | no |
| xyz:GOLD | -14.41 | -34.14 | -15.76 | -34.25 | 199 | 25.63 | 20.06 | 0.50 | 0/5 | 0/5 | no |
| xyz:SILVER | -19.37 | -38.19 | -22.70 | -39.71 | 204 | 26.47 | 20.89 | 0.61 | 0/5 | 0/5 | no |
| xyz:CL | 11.41 | -13.96 | -9.72 | -23.92 | 168 | 35.12 | 28.31 | 1.24 | 4/5 | 1/5 | no |
| xyz:COPPER | -16.17 | -37.36 | -17.33 | -37.87 | 216 | 22.69 | 17.61 | 0.50 | 0/5 | 0/5 | no |
| xyz:XYZ100 | -7.63 | -25.12 | -7.73 | -25.16 | 168 | 29.76 | 23.36 | 0.65 | 1/5 | 0/5 | no |
| xyz:NVDA | -18.16 | -36.02 | -19.46 | -36.21 | 183 | 25.68 | 19.90 | 0.53 | 0/5 | 0/5 | no |
| xyz:TSLA | -11.92 | -30.70 | -13.62 | -30.91 | 180 | 28.33 | 22.26 | 0.72 | 1/5 | 1/5 | no |

### Trade risks and remarks

- BTC: average win 0.48 USDC; average loss -0.26 USDC; expectancy -0.02 USDC/trade; worst trade -1.45 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.54%/-5.92% (39 trades), -1.19%/-3.50% (36 trades), 1.21%/-1.80% (46 trades), -1.00%/-3.65% (42 trades), 1.64%/-0.84% (39 trades).
- ETH: average win 0.67 USDC; average loss -0.32 USDC; expectancy -0.04 USDC/trade; worst trade -1.75 USDC; longest losing streak 14. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -9.14%/-11.40% (39 trades), -4.02%/-6.71% (44 trades), 1.87%/-0.71% (40 trades), 0.89%/-1.81% (42 trades), 2.81%/0.14% (40 trades).
- SOL: average win 0.71 USDC; average loss -0.39 USDC; expectancy -0.02 USDC/trade; worst trade -2.01 USDC; longest losing streak 9. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -10.10%/-12.07% (35 trades), -1.01%/-3.66% (42 trades), 7.39%/5.24% (32 trades), -0.43%/-2.73% (38 trades), 1.13%/-1.02% (35 trades).
- xyz:GOLD: average win 0.28 USDC; average loss -0.19 USDC; expectancy -0.07 USDC/trade; worst trade -0.73 USDC; longest losing streak 10. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.67%/-8.62% (40 trades), -3.78%/-9.42% (46 trades), -3.13%/-7.73% (37 trades), -2.24%/-7.42% (41 trades), -2.80%/-7.42% (37 trades).
- xyz:SILVER: average win 0.55 USDC; average loss -0.33 USDC; expectancy -0.09 USDC/trade; worst trade -1.64 USDC; longest losing streak 14. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.26%/-7.01% (38 trades), -2.15%/-7.50% (43 trades), -9.25%/-14.05% (41 trades), -0.29%/-4.83% (35 trades), -7.41%/-13.22% (50 trades).
- xyz:CL: average win 1.00 USDC; average loss -0.44 USDC; expectancy 0.07 USDC/trade; worst trade -1.77 USDC; longest losing streak 10. Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%.
  Chronological blocks, base/stress: 6.29%/0.18% (37 trades), 1.25%/-4.09% (33 trades), -2.17%/-6.76% (34 trades), 1.64%/-3.13% (35 trades), 3.12%/-2.31% (33 trades).
- xyz:COPPER: average win 0.33 USDC; average loss -0.19 USDC; expectancy -0.07 USDC/trade; worst trade -1.09 USDC; longest losing streak 13. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.25%/-7.90% (36 trades), -2.80%/-8.73% (47 trades), -1.55%/-6.41% (37 trades), -3.70%/-10.27% (53 trades), -6.30%/-11.94% (46 trades).
- xyz:XYZ100: average win 0.28 USDC; average loss -0.18 USDC; expectancy -0.05 USDC/trade; worst trade -0.75 USDC; longest losing streak 10. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.98%/-8.05% (35 trades), -0.25%/-4.45% (34 trades), -2.20%/-6.62% (37 trades), 0.15%/-3.37% (29 trades), -1.92%/-6.45% (37 trades).
- xyz:NVDA: average win 0.44 USDC; average loss -0.29 USDC; expectancy -0.10 USDC/trade; worst trade -1.28 USDC; longest losing streak 12. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -5.73%/-10.07% (35 trades), -2.37%/-7.23% (38 trades), -4.73%/-10.05% (42 trades), -6.03%/-10.80% (39 trades), -0.56%/-4.70% (32 trades).
- xyz:TSLA: average win 0.61 USDC; average loss -0.33 USDC; expectancy -0.07 USDC/trade; worst trade -1.38 USDC; longest losing streak 12. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -5.44%/-9.22% (31 trades), -2.43%/-7.35% (39 trades), -5.50%/-10.41% (40 trades), 4.87%/0.46% (32 trades), -3.38%/-8.47% (41 trades).

## trend_16_64

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | 8.19 | 2.47 | -4.12 | -5.41 | 80 | 41.25 | 31.11 | 1.46 | 4/5 | 3/5 | no |
| ETH | -11.12 | -16.81 | -14.41 | -19.48 | 98 | 30.61 | 22.36 | 0.68 | 1/5 | 1/5 | no |
| SOL | -4.59 | -10.67 | -14.03 | -15.87 | 96 | 36.46 | 27.52 | 0.86 | 2/5 | 1/5 | no |
| xyz:GOLD | -3.99 | -16.50 | -8.42 | -18.71 | 104 | 31.73 | 23.57 | 0.76 | 2/5 | 0/5 | no |
| xyz:SILVER | -15.17 | -26.27 | -19.53 | -29.19 | 104 | 25.96 | 18.50 | 0.60 | 0/5 | 0/5 | no |
| xyz:CL | -0.14 | -13.36 | -22.99 | -28.02 | 75 | 37.33 | 27.26 | 1.00 | 3/5 | 1/5 | no |
| xyz:COPPER | -5.96 | -16.21 | -7.45 | -17.40 | 81 | 29.63 | 20.79 | 0.64 | 1/5 | 0/5 | no |
| xyz:XYZ100 | -1.41 | -13.14 | -3.97 | -13.18 | 99 | 30.30 | 22.13 | 0.89 | 3/5 | 0/5 | no |
| xyz:NVDA | -4.65 | -14.87 | -7.66 | -16.33 | 81 | 39.51 | 29.57 | 0.79 | 3/5 | 0/5 | no |
| xyz:TSLA | -17.34 | -28.11 | -17.72 | -28.39 | 103 | 21.36 | 14.55 | 0.51 | 0/5 | 0/5 | no |

### Trade risks and remarks

- BTC: average win 0.78 USDC; average loss -0.37 USDC; expectancy 0.10 USDC/trade; worst trade -1.12 USDC; longest losing streak 7. Fewer than 4/5 positive stress blocks; Base or stressed bar-close drawdown exceeds 5%.
  Chronological blocks, base/stress: 3.25%/2.22% (15 trades), 0.78%/-0.17% (14 trades), 4.67%/3.68% (14 trades), -2.18%/-3.40% (19 trades), 1.82%/0.31% (22 trades).
- ETH: average win 0.80 USDC; average loss -0.52 USDC; expectancy -0.11 USDC/trade; worst trade -2.00 USDC; longest losing streak 18. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.55%/-4.75% (19 trades), -5.67%/-6.96% (20 trades), 6.71%/5.54% (16 trades), -4.91%/-6.35% (23 trades), -3.35%/-4.86% (24 trades).
- SOL: average win 0.82 USDC; average loss -0.55 USDC; expectancy -0.05 USDC/trade; worst trade -1.56 USDC; longest losing streak 14. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -9.31%/-10.68% (23 trades), 0.04%/-1.22% (20 trades), 8.24%/7.24% (14 trades), -0.91%/-2.22% (20 trades), -1.83%/-3.18% (23 trades).
- xyz:GOLD: average win 0.39 USDC; average loss -0.24 USDC; expectancy -0.04 USDC/trade; worst trade -0.74 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 1.10%/-1.46% (19 trades), -3.26%/-6.94% (29 trades), -0.74%/-3.50% (21 trades), -2.11%/-5.36% (25 trades), 0.54%/-1.33% (14 trades).
- xyz:SILVER: average win 0.85 USDC; average loss -0.50 USDC; expectancy -0.15 USDC/trade; worst trade -1.64 USDC; longest losing streak 14. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.24%/-6.63% (19 trades), -0.69%/-3.02% (17 trades), -3.30%/-6.25% (23 trades), -2.79%/-5.52% (21 trades), -5.98%/-9.40% (28 trades).
- xyz:CL: average win 1.20 USDC; average loss -0.72 USDC; expectancy -0.00 USDC/trade; worst trade -3.78 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -5.32%/-8.07% (14 trades), -2.96%/-6.03% (16 trades), 1.44%/-1.20% (17 trades), 0.50%/-1.89% (16 trades), 7.19%/3.51% (16 trades).
- xyz:COPPER: average win 0.45 USDC; average loss -0.29 USDC; expectancy -0.07 USDC/trade; worst trade -0.98 USDC; longest losing streak 10. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.42%/-3.67% (16 trades), 1.88%/-0.40% (16 trades), -3.35%/-6.32% (22 trades), -0.95%/-3.02% (15 trades), -2.22%/-4.39% (16 trades).
- xyz:XYZ100: average win 0.38 USDC; average loss -0.19 USDC; expectancy -0.01 USDC/trade; worst trade -0.76 USDC; longest losing streak 14. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.02%/-2.01% (16 trades), 1.36%/-0.82% (16 trades), -2.38%/-5.33% (25 trades), 1.23%/-1.17% (19 trades), -1.84%/-5.23% (27 trades).
- xyz:NVDA: average win 0.53 USDC; average loss -0.44 USDC; expectancy -0.06 USDC/trade; worst trade -1.36 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.97%/-6.57% (20 trades), -2.90%/-5.46% (19 trades), 0.35%/-2.27% (18 trades), 1.13%/-0.82% (14 trades), 0.20%/-1.71% (14 trades).
- xyz:TSLA: average win 0.82 USDC; average loss -0.44 USDC; expectancy -0.17 USDC/trade; worst trade -1.52 USDC; longest losing streak 14. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -6.44%/-8.63% (18 trades), -0.71%/-3.68% (22 trades), -0.18%/-2.68% (18 trades), -1.44%/-4.90% (26 trades), -9.67%/-12.40% (23 trades).

## trend_24_96

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -3.44 | -7.32 | -9.00 | -11.04 | 57 | 31.58 | 21.00 | 0.82 | 3/5 | 1/5 | no |
| ETH | -6.75 | -11.11 | -10.48 | -14.50 | 68 | 20.59 | 12.68 | 0.76 | 2/5 | 2/5 | no |
| SOL | -3.39 | -7.44 | -11.27 | -13.84 | 65 | 23.08 | 14.51 | 0.88 | 2/5 | 2/5 | no |
| xyz:GOLD | -4.62 | -13.32 | -7.82 | -15.09 | 69 | 31.88 | 22.09 | 0.69 | 0/5 | 0/5 | no |
| xyz:SILVER | -14.13 | -22.10 | -16.65 | -23.67 | 71 | 28.17 | 19.04 | 0.55 | 1/5 | 0/5 | no |
| xyz:CL | 2.90 | -7.96 | -21.78 | -25.11 | 51 | 47.06 | 34.05 | 1.10 | 4/5 | 2/5 | no |
| xyz:COPPER | -15.50 | -23.53 | -16.19 | -24.02 | 69 | 17.39 | 10.24 | 0.23 | 0/5 | 0/5 | no |
| xyz:XYZ100 | -1.92 | -8.78 | -4.78 | -9.06 | 55 | 29.09 | 18.77 | 0.83 | 2/5 | 1/5 | no |
| xyz:NVDA | -6.27 | -14.06 | -9.23 | -15.69 | 60 | 31.67 | 21.31 | 0.69 | 1/5 | 1/5 | no |
| xyz:TSLA | -6.64 | -14.84 | -10.61 | -15.39 | 65 | 29.23 | 19.58 | 0.74 | 2/5 | 2/5 | no |

### Trade risks and remarks

- BTC: average win 0.87 USDC; average loss -0.49 USDC; expectancy -0.06 USDC/trade; worst trade -1.26 USDC; longest losing streak 11. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.48%/-0.17% (9 trades), -1.06%/-1.98% (14 trades), 0.46%/-0.41% (13 trades), -6.08%/-7.11% (16 trades), 2.65%/2.00% (9 trades).
- ETH: average win 1.52 USDC; average loss -0.52 USDC; expectancy -0.10 USDC/trade; worst trade -1.74 USDC; longest losing streak 12. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.82%/0.19% (9 trades), -2.21%/-3.04% (12 trades), 0.98%/0.04% (13 trades), -5.63%/-6.88% (20 trades), -0.87%/-2.06% (18 trades).
- SOL: average win 1.63 USDC; average loss -0.56 USDC; expectancy -0.05 USDC/trade; worst trade -1.78 USDC; longest losing streak 10. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -5.50%/-6.46% (15 trades), 2.13%/1.23% (12 trades), -2.82%/-3.82% (16 trades), -0.39%/-1.30% (13 trades), 3.90%/3.10% (12 trades).
- xyz:GOLD: average win 0.47 USDC; average loss -0.32 USDC; expectancy -0.07 USDC/trade; worst trade -0.96 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.29%/-2.23% (14 trades), -1.07%/-2.98% (14 trades), -1.47%/-3.87% (18 trades), -1.60%/-3.61% (15 trades), -0.53%/-2.15% (12 trades).
- xyz:SILVER: average win 0.88 USDC; average loss -0.62 USDC; expectancy -0.20 USDC/trade; worst trade -1.59 USDC; longest losing streak 11. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.70%/-5.53% (14 trades), 0.74%/-0.70% (10 trades), -4.59%/-6.89% (18 trades), -2.72%/-4.93% (17 trades), -4.98%/-7.05% (16 trades).
- xyz:CL: average win 1.28 USDC; average loss -1.03 USDC; expectancy 0.06 USDC/trade; worst trade -3.61 USDC; longest losing streak 5. Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -9.13%/-11.70% (14 trades), 2.21%/-0.35% (10 trades), 1.51%/-0.20% (10 trades), 2.43%/0.37% (13 trades), 7.24%/4.58% (8 trades).
- xyz:COPPER: average win 0.38 USDC; average loss -0.35 USDC; expectancy -0.22 USDC/trade; worst trade -1.14 USDC; longest losing streak 14. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.73%/-5.42% (12 trades), -0.20%/-2.22% (14 trades), -4.44%/-6.89% (18 trades), -3.66%/-5.66% (15 trades), -4.47%/-6.36% (14 trades).
- xyz:XYZ100: average win 0.58 USDC; average loss -0.29 USDC; expectancy -0.03 USDC/trade; worst trade -0.75 USDC; longest losing streak 7. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.41%/-2.01% (12 trades), 1.19%/0.10% (8 trades), 0.31%/-1.42% (13 trades), -2.27%/-4.06% (14 trades), -0.92%/-2.47% (12 trades).
- xyz:NVDA: average win 0.73 USDC; average loss -0.49 USDC; expectancy -0.10 USDC/trade; worst trade -1.40 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.13%/-3.63% (11 trades), 1.95%/0.18% (12 trades), -0.31%/-2.54% (15 trades), -2.26%/-4.15% (14 trades), -3.60%/-5.19% (12 trades).
- xyz:TSLA: average win 0.99 USDC; average loss -0.55 USDC; expectancy -0.10 USDC/trade; worst trade -1.55 USDC; longest losing streak 15. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.33%/-6.12% (14 trades), 3.10%/1.04% (14 trades), -0.63%/-2.34% (12 trades), 4.88%/3.34% (10 trades), -9.36%/-11.68% (19 trades).

## reversion_24_1pct

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -5.76 | -13.50 | -8.35 | -14.58 | 133 | 57.14 | 48.65 | 0.76 | 1/5 | 0/5 | no |
| ETH | -8.92 | -18.25 | -11.41 | -19.14 | 167 | 61.08 | 53.51 | 0.77 | 0/5 | 0/5 | no |
| SOL | -9.36 | -19.77 | -10.43 | -20.05 | 185 | 63.24 | 56.09 | 0.79 | 0/5 | 0/5 | no |
| xyz:GOLD | -5.28 | -15.61 | -6.42 | -15.91 | 88 | 56.82 | 46.40 | 0.62 | 1/5 | 0/5 | no |
| xyz:SILVER | -2.72 | -22.34 | -6.24 | -23.51 | 171 | 64.33 | 56.91 | 0.92 | 2/5 | 0/5 | no |
| xyz:CL | -20.88 | -40.16 | -22.67 | -40.91 | 189 | 58.20 | 51.07 | 0.61 | 0/5 | 0/5 | no |
| xyz:COPPER | -3.47 | -15.45 | -4.48 | -15.75 | 97 | 57.73 | 47.79 | 0.71 | 1/5 | 0/5 | no |
| xyz:XYZ100 | -3.21 | -10.59 | -4.43 | -10.99 | 64 | 46.88 | 35.18 | 0.63 | 1/5 | 0/5 | no |
| xyz:NVDA | -8.55 | -22.71 | -10.15 | -23.34 | 126 | 55.56 | 46.84 | 0.66 | 0/5 | 0/5 | no |
| xyz:TSLA | -16.10 | -29.31 | -17.36 | -29.66 | 130 | 51.54 | 43.03 | 0.53 | 0/5 | 0/5 | no |

### Trade risks and remarks

- BTC: average win 0.24 USDC; average loss -0.43 USDC; expectancy -0.04 USDC/trade; worst trade -4.17 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.29%/-4.27% (33 trades), 1.23%/-0.67% (30 trades), -1.25%/-2.68% (25 trades), -0.72%/-2.23% (23 trades), -3.30%/-4.71% (23 trades).
- ETH: average win 0.29 USDC; average loss -0.60 USDC; expectancy -0.05 USDC/trade; worst trade -6.26 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.77%/-5.32% (41 trades), -0.27%/-2.42% (34 trades), -1.76%/-3.75% (32 trades), -0.05%/-2.25% (34 trades), -5.06%/-6.74% (27 trades).
- SOL: average win 0.30 USDC; average loss -0.66 USDC; expectancy -0.05 USDC/trade; worst trade -5.01 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.93%/-4.56% (42 trades), -1.11%/-3.24% (34 trades), -0.76%/-3.30% (39 trades), -0.40%/-2.72% (36 trades), -6.08%/-8.23% (35 trades).
- xyz:GOLD: average win 0.18 USDC; average loss -0.37 USDC; expectancy -0.06 USDC/trade; worst trade -1.22 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.49%/-3.81% (26 trades), 0.02%/-2.04% (16 trades), -3.23%/-5.36% (17 trades), -0.75%/-2.58% (14 trades), -1.05%/-2.97% (15 trades).
- xyz:SILVER: average win 0.29 USDC; average loss -0.56 USDC; expectancy -0.02 USDC/trade; worst trade -3.04 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.17%/-5.51% (42 trades), -3.23%/-6.90% (29 trades), 0.37%/-4.72% (39 trades), -0.52%/-4.93% (34 trades), 0.66%/-3.03% (29 trades).
- xyz:CL: average win 0.30 USDC; average loss -0.68 USDC; expectancy -0.11 USDC/trade; worst trade -5.03 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -9.03%/-15.78% (51 trades), -5.66%/-11.30% (38 trades), -0.86%/-6.44% (41 trades), -6.88%/-10.77% (31 trades), -0.88%/-5.01% (30 trades).
- xyz:COPPER: average win 0.15 USDC; average loss -0.30 USDC; expectancy -0.04 USDC/trade; worst trade -1.21 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.63%/-4.38% (21 trades), -0.16%/-2.96% (20 trades), -1.21%/-4.89% (28 trades), 0.12%/-2.16% (17 trades), -0.55%/-2.38% (14 trades).
- xyz:XYZ100: average win 0.18 USDC; average loss -0.25 USDC; expectancy -0.05 USDC/trade; worst trade -0.96 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.01%/-2.43% (19 trades), -0.98%/-2.37% (11 trades), -0.19%/-2.08% (15 trades), -1.76%/-3.49% (14 trades), -0.27%/-0.90% (5 trades).
- xyz:NVDA: average win 0.23 USDC; average loss -0.44 USDC; expectancy -0.07 USDC/trade; worst trade -1.89 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.20%/-4.72% (27 trades), -2.95%/-6.44% (27 trades), -0.93%/-4.43% (27 trades), -0.61%/-4.35% (29 trades), -3.46%/-5.72% (18 trades).
- xyz:TSLA: average win 0.27 USDC; average loss -0.54 USDC; expectancy -0.12 USDC/trade; worst trade -3.74 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.36%/-7.82% (28 trades), -2.81%/-6.22% (27 trades), -1.31%/-4.99% (29 trades), -7.67%/-10.31% (23 trades), -1.61%/-4.80% (25 trades).

## reversion_48_2pct

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | 0.56 | -3.06 | -5.15 | -6.63 | 56 | 71.43 | 58.52 | 1.04 | 2/5 | 2/5 | no |
| ETH | 0.50 | -4.58 | -10.06 | -11.73 | 78 | 67.95 | 56.96 | 1.02 | 2/5 | 1/5 | no |
| SOL | -5.32 | -10.30 | -14.79 | -17.54 | 80 | 61.25 | 50.29 | 0.80 | 2/5 | 0/5 | no |
| xyz:GOLD | 0.18 | -4.27 | -2.91 | -5.44 | 34 | 61.76 | 45.04 | 1.03 | 3/5 | 0/5 | no |
| xyz:SILVER | -0.24 | -9.87 | -8.24 | -12.85 | 76 | 64.47 | 53.26 | 0.99 | 3/5 | 2/5 | no |
| xyz:CL | -15.58 | -26.35 | -18.74 | -28.36 | 84 | 54.76 | 44.14 | 0.59 | 0/5 | 0/5 | no |
| xyz:COPPER | -2.16 | -6.75 | -3.84 | -7.26 | 33 | 42.42 | 27.24 | 0.62 | 2/5 | 0/5 | no |
| xyz:XYZ100 | -1.83 | -4.12 | -3.50 | -4.62 | 18 | 50.00 | 29.03 | 0.46 | 1/5 | 1/5 | no |
| xyz:NVDA | -3.23 | -10.22 | -6.34 | -12.11 | 54 | 50.00 | 37.11 | 0.76 | 3/5 | 0/5 | no |
| xyz:TSLA | -3.08 | -11.44 | -6.76 | -13.40 | 68 | 55.88 | 44.08 | 0.83 | 2/5 | 1/5 | no |

### Trade risks and remarks

- BTC: average win 0.35 USDC; average loss -0.84 USDC; expectancy 0.01 USDC/trade; worst trade -4.30 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.45%/-1.33% (14 trades), 3.41%/2.64% (12 trades), -2.00%/-2.78% (12 trades), 2.42%/1.58% (12 trades), -2.55%/-3.02% (7 trades).
- ETH: average win 0.44 USDC; average loss -0.92 USDC; expectancy 0.01 USDC/trade; worst trade -5.60 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.71%/-2.76% (16 trades), 3.37%/2.10% (19 trades), -2.24%/-3.24% (16 trades), 0.71%/-0.38% (16 trades), -0.25%/-1.25% (15 trades).
- SOL: average win 0.45 USDC; average loss -0.88 USDC; expectancy -0.07 USDC/trade; worst trade -5.24 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 1.20%/-0.18% (21 trades), -0.98%/-1.89% (13 trades), -6.43%/-7.56% (16 trades), 1.03%/-0.04% (16 trades), -0.84%/-1.97% (17 trades).
- xyz:GOLD: average win 0.30 USDC; average loss -0.47 USDC; expectancy 0.01 USDC/trade; worst trade -2.03 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.82%/-0.52% (10 trades), 0.17%/-0.48% (5 trades), -1.06%/-2.11% (8 trades), 0.24%/-0.57% (6 trades), -0.01%/-0.82% (6 trades).
- xyz:SILVER: average win 0.45 USDC; average loss -0.83 USDC; expectancy -0.00 USDC/trade; worst trade -3.13 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 3.46%/0.49% (22 trades), -4.01%/-5.70% (13 trades), -1.73%/-3.74% (16 trades), 0.57%/-1.43% (15 trades), 1.83%/0.20% (12 trades).
- xyz:CL: average win 0.48 USDC; average loss -0.99 USDC; expectancy -0.19 USDC/trade; worst trade -5.90 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -10.23%/-13.73% (22 trades), -1.18%/-4.14% (16 trades), -3.04%/-5.26% (15 trades), -1.66%/-4.16% (18 trades), -0.79%/-2.65% (14 trades).
- xyz:COPPER: average win 0.25 USDC; average loss -0.30 USDC; expectancy -0.07 USDC/trade; worst trade -0.89 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.73%/-1.84% (8 trades), -1.04%/-2.15% (7 trades), -1.50%/-2.63% (8 trades), 0.57%/-0.55% (8 trades), 0.43%/-0.10% (4 trades).
- xyz:XYZ100: average win 0.18 USDC; average loss -0.38 USDC; expectancy -0.10 USDC/trade; worst trade -0.74 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.75%/-1.25% (4 trades), -0.90%/-1.28% (3 trades), -1.07%/-1.61% (4 trades), 1.00%/0.00% (8 trades), 0.00%/0.00% (0 trades).
- xyz:NVDA: average win 0.39 USDC; average loss -0.51 USDC; expectancy -0.06 USDC/trade; worst trade -1.45 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.26%/-1.30% (11 trades), -2.80%/-4.21% (10 trades), 0.77%/-0.85% (12 trades), 0.26%/-1.50% (13 trades), -1.92%/-3.10% (9 trades).
- xyz:TSLA: average win 0.40 USDC; average loss -0.61 USDC; expectancy -0.05 USDC/trade; worst trade -3.52 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.29%/-2.29% (15 trades), -2.11%/-3.81% (13 trades), 1.56%/-0.46% (15 trades), -4.84%/-6.56% (14 trades), 2.15%/0.40% (13 trades).

## breakout_24_12

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -4.60 | -12.05 | -8.36 | -12.70 | 126 | 32.54 | 24.98 | 0.82 | 2/5 | 1/5 | no |
| ETH | -3.91 | -10.88 | -8.63 | -12.27 | 115 | 33.04 | 25.12 | 0.88 | 1/5 | 1/5 | no |
| SOL | -1.42 | -8.49 | -8.58 | -11.82 | 118 | 35.59 | 27.53 | 0.96 | 2/5 | 2/5 | no |
| xyz:GOLD | -5.33 | -19.25 | -7.63 | -20.14 | 120 | 32.50 | 24.78 | 0.72 | 0/5 | 0/5 | no |
| xyz:SILVER | -17.24 | -30.07 | -19.26 | -31.60 | 129 | 27.91 | 20.89 | 0.55 | 2/5 | 0/5 | no |
| xyz:CL | -0.95 | -16.17 | -12.78 | -23.34 | 105 | 38.10 | 29.38 | 0.97 | 3/5 | 0/5 | no |
| xyz:COPPER | -6.78 | -20.52 | -8.64 | -21.42 | 117 | 29.91 | 22.36 | 0.65 | 1/5 | 0/5 | no |
| xyz:XYZ100 | -3.94 | -16.94 | -4.22 | -17.00 | 116 | 35.34 | 27.24 | 0.74 | 1/5 | 0/5 | no |
| xyz:NVDA | -2.65 | -17.09 | -4.97 | -17.68 | 119 | 36.97 | 28.84 | 0.88 | 2/5 | 0/5 | no |
| xyz:TSLA | -7.87 | -22.73 | -9.93 | -23.41 | 132 | 30.30 | 23.11 | 0.76 | 1/5 | 1/5 | no |

### Trade risks and remarks

- BTC: average win 0.51 USDC; average loss -0.30 USDC; expectancy -0.04 USDC/trade; worst trade -1.14 USDC; longest losing streak 9. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.70%/-5.43% (28 trades), -3.66%/-5.41% (28 trades), 3.36%/2.04% (20 trades), -0.26%/-1.68% (22 trades), 0.16%/-1.70% (29 trades).
- ETH: average win 0.74 USDC; average loss -0.42 USDC; expectancy -0.03 USDC/trade; worst trade -1.76 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.67%/-4.12% (23 trades), -3.36%/-4.92% (25 trades), 3.64%/2.26% (20 trades), -0.51%/-1.94% (22 trades), -0.27%/-1.91% (26 trades).
- SOL: average win 0.74 USDC; average loss -0.43 USDC; expectancy -0.01 USDC/trade; worst trade -2.25 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.43%/-4.96% (26 trades), -1.51%/-2.98% (24 trades), 2.11%/0.62% (23 trades), -1.19%/-2.72% (25 trades), 2.84%/1.53% (21 trades).
- xyz:GOLD: average win 0.35 USDC; average loss -0.23 USDC; expectancy -0.04 USDC/trade; worst trade -0.75 USDC; longest losing streak 10. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.60%/-3.14% (19 trades), -2.26%/-5.66% (27 trades), -0.03%/-3.39% (26 trades), -0.65%/-3.66% (23 trades), -2.17%/-5.59% (27 trades).
- xyz:SILVER: average win 0.59 USDC; average loss -0.41 USDC; expectancy -0.13 USDC/trade; worst trade -1.57 USDC; longest losing streak 11. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -9.77%/-12.89% (27 trades), 1.28%/-1.50% (21 trades), -6.11%/-9.77% (30 trades), 0.86%/-2.41% (25 trades), -4.67%/-8.22% (29 trades).
- xyz:CL: average win 0.86 USDC; average loss -0.54 USDC; expectancy -0.01 USDC/trade; worst trade -1.87 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.94%/-5.32% (20 trades), 0.76%/-2.82% (21 trades), -0.54%/-3.51% (21 trades), 0.36%/-3.07% (25 trades), 0.91%/-2.40% (20 trades).
- xyz:COPPER: average win 0.36 USDC; average loss -0.24 USDC; expectancy -0.06 USDC/trade; worst trade -0.65 USDC; longest losing streak 14. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.14%/-2.47% (19 trades), -2.29%/-5.74% (27 trades), -0.44%/-3.81% (25 trades), -0.93%/-3.74% (21 trades), -3.77%/-7.20% (27 trades).
- xyz:XYZ100: average win 0.27 USDC; average loss -0.20 USDC; expectancy -0.03 USDC/trade; worst trade -0.87 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.31%/-4.21% (23 trades), -0.07%/-3.06% (23 trades), -1.72%/-4.91% (25 trades), 0.66%/-2.29% (24 trades), -1.31%/-4.06% (22 trades).
- xyz:NVDA: average win 0.43 USDC; average loss -0.29 USDC; expectancy -0.02 USDC/trade; worst trade -1.09 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.14%/-5.51% (26 trades), -0.16%/-3.59% (26 trades), -1.39%/-4.36% (22 trades), 0.13%/-2.90% (23 trades), 0.71%/-2.44% (24 trades).
- xyz:TSLA: average win 0.63 USDC; average loss -0.36 USDC; expectancy -0.06 USDC/trade; worst trade -1.27 USDC; longest losing streak 7. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.79%/-6.07% (26 trades), -2.18%/-5.77% (28 trades), -3.29%/-6.59% (26 trades), 4.29%/1.16% (23 trades), -3.85%/-7.70% (31 trades).

## breakout_72_24

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -0.22 | -3.52 | -6.97 | -8.50 | 49 | 26.53 | 16.21 | 0.98 | 2/5 | 2/5 | no |
| ETH | -3.76 | -6.80 | -9.84 | -11.17 | 47 | 27.66 | 16.94 | 0.80 | 2/5 | 2/5 | no |
| SOL | -6.79 | -10.03 | -13.77 | -16.42 | 57 | 22.81 | 13.84 | 0.73 | 2/5 | 2/5 | no |
| xyz:GOLD | 0.76 | -5.83 | -3.84 | -8.49 | 49 | 40.82 | 28.22 | 1.08 | 3/5 | 1/5 | no |
| xyz:SILVER | -4.64 | -11.34 | -6.64 | -12.68 | 53 | 33.96 | 22.69 | 0.75 | 2/5 | 2/5 | no |
| xyz:CL | 0.77 | -8.26 | -17.92 | -22.04 | 48 | 56.25 | 42.27 | 1.04 | 3/5 | 2/5 | no |
| xyz:COPPER | -8.05 | -15.00 | -9.27 | -15.83 | 56 | 30.36 | 19.90 | 0.43 | 0/5 | 0/5 | no |
| xyz:XYZ100 | -4.69 | -11.77 | -5.01 | -11.77 | 61 | 26.23 | 16.84 | 0.55 | 1/5 | 0/5 | no |
| xyz:NVDA | -4.47 | -11.59 | -7.15 | -13.63 | 56 | 32.14 | 21.40 | 0.75 | 1/5 | 0/5 | no |
| xyz:TSLA | -4.85 | -12.09 | -5.69 | -12.36 | 58 | 39.66 | 28.09 | 0.76 | 2/5 | 1/5 | no |

### Trade risks and remarks

- BTC: average win 0.97 USDC; average loss -0.36 USDC; expectancy -0.00 USDC/trade; worst trade -0.99 USDC; longest losing streak 10. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.98%/-2.64% (10 trades), -2.99%/-3.87% (14 trades), 3.65%/3.02% (9 trades), -2.07%/-2.71% (10 trades), 3.27%/2.64% (9 trades).
- ETH: average win 1.13 USDC; average loss -0.54 USDC; expectancy -0.08 USDC/trade; worst trade -1.56 USDC; longest losing streak 16. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.31%/-3.88% (9 trades), -5.10%/-6.04% (15 trades), 4.73%/4.21% (7 trades), -1.89%/-2.52% (10 trades), 2.29%/1.64% (9 trades).
- SOL: average win 1.42 USDC; average loss -0.57 USDC; expectancy -0.12 USDC/trade; worst trade -1.35 USDC; longest losing streak 12. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -6.70%/-7.43% (13 trades), -1.99%/-2.71% (12 trades), 1.23%/0.49% (11 trades), -4.46%/-5.24% (13 trades), 6.08%/5.40% (10 trades).
- xyz:GOLD: average win 0.49 USDC; average loss -0.31 USDC; expectancy 0.02 USDC/trade; worst trade -0.68 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 1.61%/0.60% (7 trades), -1.14%/-2.76% (12 trades), 0.14%/-1.46% (12 trades), 0.08%/-1.13% (9 trades), -0.44%/-2.03% (12 trades).
- xyz:SILVER: average win 0.77 USDC; average loss -0.53 USDC; expectancy -0.09 USDC/trade; worst trade -1.51 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.17%/-5.64% (11 trades), 3.30%/1.97% (10 trades), -0.59%/-2.20% (12 trades), 2.34%/1.23% (8 trades), -6.02%/-7.75% (14 trades).
- xyz:CL: average win 0.70 USDC; average loss -0.86 USDC; expectancy 0.02 USDC/trade; worst trade -1.92 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.49%/-3.58% (10 trades), -5.05%/-7.18% (11 trades), 1.14%/-0.52% (11 trades), 1.96%/0.51% (10 trades), 5.18%/3.09% (7 trades).
- xyz:COPPER: average win 0.36 USDC; average loss -0.36 USDC; expectancy -0.14 USDC/trade; worst trade -1.19 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.40%/-1.54% (8 trades), -0.15%/-1.68% (11 trades), -1.64%/-3.16% (11 trades), -2.14%/-3.87% (13 trades), -4.12%/-6.09% (15 trades).
- xyz:XYZ100: average win 0.36 USDC; average loss -0.23 USDC; expectancy -0.08 USDC/trade; worst trade -0.62 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.72%/-3.25% (12 trades), 0.91%/-0.52% (11 trades), -2.04%/-3.66% (13 trades), -0.55%/-2.32% (14 trades), -1.48%/-3.13% (13 trades).
- xyz:NVDA: average win 0.75 USDC; average loss -0.47 USDC; expectancy -0.08 USDC/trade; worst trade -1.27 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.67%/-4.34% (13 trades), 0.68%/-0.70% (10 trades), -1.35%/-2.90% (11 trades), -1.15%/-2.77% (12 trades), -0.29%/-1.90% (12 trades).
- xyz:TSLA: average win 0.68 USDC; average loss -0.59 USDC; expectancy -0.08 USDC/trade; worst trade -1.16 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.26%/-5.04% (14 trades), 1.09%/-0.53% (12 trades), -1.69%/-3.34% (12 trades), 2.76%/1.43% (9 trades), -3.62%/-5.28% (13 trades).

## breakout_168_48

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | 4.04 | 2.36 | -3.72 | -4.24 | 24 | 41.67 | 24.47 | 1.62 | 3/5 | 3/5 | no |
| ETH | 6.56 | 5.12 | -4.32 | -4.73 | 18 | 33.33 | 16.28 | 1.82 | 3/5 | 3/5 | no |
| SOL | 6.77 | 5.06 | -5.14 | -5.40 | 19 | 42.11 | 23.14 | 1.71 | 3/5 | 3/5 | no |
| xyz:GOLD | 0.79 | -2.81 | -4.48 | -7.05 | 25 | 44.00 | 26.67 | 1.15 | 2/5 | 2/5 | no |
| xyz:SILVER | -5.01 | -8.80 | -6.54 | -9.93 | 28 | 46.43 | 29.53 | 0.65 | 3/5 | 2/5 | no |
| xyz:CL | -5.66 | -11.10 | -15.21 | -18.16 | 27 | 40.74 | 24.51 | 0.67 | 2/5 | 1/5 | no |
| xyz:COPPER | -5.24 | -8.74 | -6.17 | -9.34 | 26 | 19.23 | 8.51 | 0.36 | 0/5 | 0/5 | no |
| xyz:XYZ100 | 0.48 | -3.11 | -3.70 | -6.35 | 27 | 37.04 | 21.53 | 1.10 | 2/5 | 2/5 | no |
| xyz:NVDA | -8.24 | -12.37 | -9.78 | -13.59 | 32 | 34.38 | 20.41 | 0.44 | 0/5 | 0/5 | no |
| xyz:TSLA | -3.57 | -7.32 | -5.73 | -8.46 | 28 | 28.57 | 15.25 | 0.70 | 2/5 | 1/5 | no |

### Trade risks and remarks

- BTC: average win 1.06 USDC; average loss -0.46 USDC; expectancy 0.17 USDC/trade; worst trade -1.00 USDC; longest losing streak 7. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Fewer than 30 full-period closed positions.
  Chronological blocks, base/stress: 0.53%/0.29% (3 trades), -1.61%/-2.11% (7 trades), 4.03%/3.69% (4 trades), -2.25%/-2.65% (6 trades), 3.49%/3.10% (6 trades).
- ETH: average win 2.43 USDC; average loss -0.67 USDC; expectancy 0.36 USDC/trade; worst trade -1.89 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Fewer than 30 full-period closed positions.
  Chronological blocks, base/stress: 1.04%/0.82% (3 trades), -0.17%/-0.57% (5 trades), 4.14%/3.79% (4 trades), -0.88%/-1.13% (4 trades), 2.62%/2.37% (4 trades).
- SOL: average win 2.04 USDC; average loss -0.86 USDC; expectancy 0.36 USDC/trade; worst trade -1.92 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions.
  Chronological blocks, base/stress: -2.26%/-2.54% (4 trades), 2.25%/1.96% (4 trades), 2.28%/1.97% (4 trades), -0.50%/-0.77% (4 trades), 5.16%/4.96% (4 trades).
- xyz:GOLD: average win 0.55 USDC; average loss -0.38 USDC; expectancy 0.03 USDC/trade; worst trade -0.66 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 1.09%/0.46% (4 trades), -0.99%/-1.95% (7 trades), -0.46%/-1.32% (6 trades), -0.54%/-1.24% (5 trades), 1.43%/0.70% (5 trades).
- xyz:SILVER: average win 0.73 USDC; average loss -0.97 USDC; expectancy -0.18 USDC/trade; worst trade -2.42 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.06%/-4.75% (5 trades), 2.38%/1.47% (6 trades), 0.95%/0.01% (6 trades), 0.20%/-0.56% (5 trades), -4.96%/-6.12% (9 trades).
- xyz:CL: average win 1.06 USDC; average loss -1.08 USDC; expectancy -0.21 USDC/trade; worst trade -3.51 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -5.64%/-6.75% (5 trades), -1.57%/-2.66% (6 trades), 0.43%/-0.63% (6 trades), -1.07%/-2.10% (7 trades), 2.95%/1.11% (5 trades).
- xyz:COPPER: average win 0.60 USDC; average loss -0.39 USDC; expectancy -0.20 USDC/trade; worst trade -0.97 USDC; longest losing streak 9. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.58%/-1.15% (4 trades), -0.71%/-1.73% (7 trades), -0.80%/-1.73% (6 trades), -0.46%/-0.98% (4 trades), -2.96%/-3.87% (7 trades).
- xyz:XYZ100: average win 0.53 USDC; average loss -0.28 USDC; expectancy 0.02 USDC/trade; worst trade -0.55 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 1.01%/0.59% (3 trades), 2.01%/1.32% (5 trades), -0.85%/-1.65% (6 trades), -0.96%/-1.98% (8 trades), -1.05%/-2.08% (8 trades).
- xyz:NVDA: average win 0.58 USDC; average loss -0.70 USDC; expectancy -0.26 USDC/trade; worst trade -1.29 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.03%/-2.82% (6 trades), -0.93%/-1.94% (7 trades), -3.91%/-5.08% (8 trades), -0.94%/-1.90% (7 trades), -0.94%/-1.90% (7 trades).
- xyz:TSLA: average win 1.04 USDC; average loss -0.59 USDC; expectancy -0.13 USDC/trade; worst trade -1.31 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.71%/-3.50% (6 trades), 1.05%/-0.08% (8 trades), -2.46%/-3.46% (7 trades), 1.42%/0.72% (5 trades), -0.67%/-1.33% (5 trades).

## trend_filter_24_96

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -1.29 | -5.18 | -5.94 | -8.99 | 59 | 32.20 | 21.69 | 0.92 | 2/5 | 2/5 | no |
| ETH | -6.30 | -10.31 | -9.88 | -12.82 | 63 | 25.40 | 16.28 | 0.75 | 3/5 | 1/5 | no |
| SOL | -6.80 | -10.69 | -15.15 | -16.93 | 61 | 31.15 | 20.94 | 0.74 | 3/5 | 1/5 | no |
| xyz:GOLD | -4.88 | -12.13 | -7.91 | -13.80 | 58 | 27.59 | 17.75 | 0.58 | 0/5 | 0/5 | no |
| xyz:SILVER | -7.62 | -15.10 | -9.50 | -16.09 | 61 | 27.87 | 18.19 | 0.68 | 1/5 | 0/5 | no |
| xyz:CL | 0.11 | -10.81 | -22.79 | -26.71 | 58 | 44.83 | 32.75 | 1.00 | 3/5 | 3/5 | no |
| xyz:COPPER | -6.34 | -13.10 | -7.14 | -13.41 | 53 | 32.08 | 21.09 | 0.40 | 1/5 | 0/5 | no |
| xyz:XYZ100 | -2.41 | -8.87 | -3.20 | -8.95 | 53 | 35.85 | 24.30 | 0.70 | 1/5 | 0/5 | no |
| xyz:NVDA | 0.88 | -6.18 | -5.46 | -8.38 | 51 | 39.22 | 27.03 | 1.07 | 3/5 | 1/5 | no |
| xyz:TSLA | -9.34 | -16.79 | -10.23 | -17.28 | 62 | 32.26 | 21.95 | 0.60 | 2/5 | 1/5 | no |

### Trade risks and remarks

- BTC: average win 0.82 USDC; average loss -0.42 USDC; expectancy -0.02 USDC/trade; worst trade -1.11 USDC; longest losing streak 7. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.02%/-0.78% (11 trades), -1.78%/-2.56% (12 trades), 1.92%/1.10% (12 trades), -4.21%/-5.25% (17 trades), 2.84%/1.92% (11 trades).
- ETH: average win 1.19 USDC; average loss -0.54 USDC; expectancy -0.10 USDC/trade; worst trade -2.17 USDC; longest losing streak 9. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.41%/-0.34% (11 trades), -4.56%/-5.54% (15 trades), 0.84%/-0.04% (13 trades), -4.08%/-5.10% (16 trades), 0.98%/0.17% (12 trades).
- SOL: average win 1.02 USDC; average loss -0.62 USDC; expectancy -0.11 USDC/trade; worst trade -1.96 USDC; longest losing streak 9. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -9.59%/-10.62% (16 trades), 0.26%/-0.59% (12 trades), -1.95%/-2.79% (13 trades), 0.40%/-0.47% (13 trades), 5.17%/4.49% (10 trades).
- xyz:GOLD: average win 0.41 USDC; average loss -0.27 USDC; expectancy -0.08 USDC/trade; worst trade -0.88 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.42%/-2.06% (12 trades), -0.96%/-2.19% (9 trades), -1.81%/-3.53% (13 trades), -1.18%/-2.90% (13 trades), -0.92%/-2.72% (14 trades).
- xyz:SILVER: average win 0.96 USDC; average loss -0.55 USDC; expectancy -0.12 USDC/trade; worst trade -1.53 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.89%/-3.72% (14 trades), -0.46%/-2.03% (11 trades), 0.21%/-1.52% (12 trades), -0.66%/-2.54% (14 trades), -5.32%/-6.97% (13 trades).
- xyz:CL: average win 1.04 USDC; average loss -0.84 USDC; expectancy 0.00 USDC/trade; worst trade -3.54 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -9.46%/-12.01% (15 trades), -0.28%/-2.83% (11 trades), 2.24%/0.44% (11 trades), 2.66%/0.67% (13 trades), 6.39%/3.48% (11 trades).
- xyz:COPPER: average win 0.25 USDC; average loss -0.29 USDC; expectancy -0.12 USDC/trade; worst trade -0.86 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.19%/-2.83% (12 trades), 0.60%/-0.44% (7 trades), -1.42%/-3.27% (13 trades), -1.73%/-3.19% (11 trades), -2.76%/-4.61% (14 trades).
- xyz:XYZ100: average win 0.29 USDC; average loss -0.23 USDC; expectancy -0.05 USDC/trade; worst trade -0.65 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.64%/-3.31% (13 trades), 0.87%/-0.55% (11 trades), -0.42%/-1.86% (11 trades), -0.76%/-2.17% (11 trades), -0.83%/-2.08% (10 trades).
- xyz:NVDA: average win 0.63 USDC; average loss -0.38 USDC; expectancy 0.02 USDC/trade; worst trade -1.06 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.93%/-3.52% (12 trades), 3.57%/2.08% (10 trades), -1.36%/-3.13% (12 trades), 0.20%/-1.45% (12 trades), 0.54%/-0.69% (9 trades).
- xyz:TSLA: average win 0.71 USDC; average loss -0.56 USDC; expectancy -0.15 USDC/trade; worst trade -1.82 USDC; longest losing streak 9. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.76%/-5.46% (13 trades), 3.00%/1.24% (12 trades), -1.66%/-3.44% (13 trades), 1.48%/-0.02% (10 trades), -8.20%/-9.99% (15 trades).

## momentum_24_1pct

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -5.64 | -22.55 | -9.21 | -23.46 | 317 | 26.81 | 22.24 | 0.82 | 2/5 | 0/5 | no |
| ETH | -9.40 | -28.18 | -12.44 | -29.48 | 369 | 24.66 | 20.54 | 0.79 | 2/5 | 0/5 | no |
| SOL | -8.60 | -28.01 | -12.52 | -28.99 | 386 | 28.50 | 24.22 | 0.83 | 2/5 | 0/5 | no |
| xyz:GOLD | -13.23 | -37.07 | -13.24 | -37.07 | 248 | 19.76 | 15.28 | 0.44 | 0/5 | 0/5 | no |
| xyz:SILVER | -22.18 | -49.81 | -24.38 | -50.84 | 342 | 19.59 | 15.73 | 0.57 | 0/5 | 0/5 | no |
| xyz:CL | -8.13 | -43.99 | -17.63 | -47.69 | 360 | 26.94 | 22.62 | 0.86 | 1/5 | 0/5 | no |
| xyz:COPPER | -12.71 | -35.66 | -12.91 | -35.66 | 232 | 24.14 | 19.08 | 0.45 | 0/5 | 0/5 | no |
| xyz:XYZ100 | -12.62 | -33.38 | -12.66 | -33.38 | 229 | 17.90 | 13.48 | 0.36 | 0/5 | 0/5 | no |
| xyz:NVDA | -20.55 | -47.07 | -21.36 | -47.07 | 311 | 21.22 | 17.04 | 0.46 | 0/5 | 0/5 | no |
| xyz:TSLA | -14.44 | -41.00 | -14.51 | -41.00 | 286 | 22.03 | 17.61 | 0.63 | 1/5 | 0/5 | no |

### Trade risks and remarks

- BTC: average win 0.30 USDC; average loss -0.13 USDC; expectancy -0.02 USDC/trade; worst trade -0.89 USDC; longest losing streak 12. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.72%/-7.40% (62 trades), -3.15%/-6.88% (64 trades), 2.03%/-2.26% (68 trades), -3.28%/-7.51% (71 trades), 2.85%/-0.60% (53 trades).
- ETH: average win 0.40 USDC; average loss -0.16 USDC; expectancy -0.03 USDC/trade; worst trade -1.17 USDC; longest losing streak 11. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.76%/-7.54% (64 trades), -4.27%/-9.01% (81 trades), 0.61%/-4.45% (82 trades), -2.91%/-7.27% (73 trades), 1.24%/-3.14% (70 trades).
- SOL: average win 0.38 USDC; average loss -0.18 USDC; expectancy -0.02 USDC/trade; worst trade -1.25 USDC; longest losing streak 13. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -5.90%/-10.53% (82 trades), -1.01%/-5.36% (72 trades), 2.28%/-2.42% (78 trades), -5.05%/-9.68% (81 trades), 1.22%/-3.35% (76 trades).
- xyz:GOLD: average win 0.21 USDC; average loss -0.12 USDC; expectancy -0.05 USDC/trade; worst trade -0.72 USDC; longest losing streak 14. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.80%/-11.73% (58 trades), -3.06%/-8.78% (47 trades), -0.62%/-6.64% (48 trades), -2.13%/-7.58% (44 trades), -3.31%/-9.50% (51 trades).
- xyz:SILVER: average win 0.43 USDC; average loss -0.19 USDC; expectancy -0.06 USDC/trade; worst trade -0.91 USDC; longest losing streak 16. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -6.38%/-15.32% (78 trades), -1.47%/-9.54% (66 trades), -6.20%/-14.90% (75 trades), -4.49%/-12.12% (64 trades), -6.28%/-13.34% (61 trades).
- xyz:CL: average win 0.53 USDC; average loss -0.23 USDC; expectancy -0.02 USDC/trade; worst trade -1.32 USDC; longest losing streak 15. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.26%/-11.36% (85 trades), -1.52%/-10.83% (70 trades), -5.50%/-14.35% (74 trades), 2.18%/-6.24% (65 trades), -2.74%/-11.75% (69 trades).
- xyz:COPPER: average win 0.18 USDC; average loss -0.13 USDC; expectancy -0.05 USDC/trade; worst trade -0.92 USDC; longest losing streak 12. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.34%/-11.14% (56 trades), -1.82%/-7.08% (42 trades), -0.95%/-7.52% (52 trades), -3.78%/-9.16% (44 trades), -2.59%/-7.49% (39 trades).
- xyz:XYZ100: average win 0.18 USDC; average loss -0.11 USDC; expectancy -0.06 USDC/trade; worst trade -0.66 USDC; longest losing streak 12. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.38%/-10.37% (54 trades), -1.32%/-5.94% (39 trades), -2.82%/-8.92% (55 trades), -2.52%/-8.55% (50 trades), -2.36%/-6.16% (31 trades).
- xyz:NVDA: average win 0.27 USDC; average loss -0.16 USDC; expectancy -0.07 USDC/trade; worst trade -0.88 USDC; longest losing streak 20. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -7.80%/-16.31% (74 trades), -3.10%/-10.85% (64 trades), -4.96%/-13.21% (69 trades), -4.87%/-12.15% (61 trades), -1.60%/-7.08% (44 trades).
- xyz:TSLA: average win 0.40 USDC; average loss -0.18 USDC; expectancy -0.05 USDC/trade; worst trade -1.12 USDC; longest losing streak 13. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.26%/-10.80% (55 trades), -2.62%/-10.17% (62 trades), -5.76%/-13.52% (66 trades), 1.91%/-5.08% (54 trades), -4.27%/-10.30% (50 trades).

## momentum_72_2pct

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -11.77 | -23.28 | -14.14 | -24.26 | 223 | 20.63 | 15.84 | 0.53 | 1/5 | 0/5 | no |
| ETH | -15.60 | -26.89 | -16.89 | -27.78 | 227 | 23.35 | 18.32 | 0.57 | 0/5 | 0/5 | no |
| SOL | -11.95 | -22.78 | -16.27 | -25.03 | 215 | 23.72 | 18.53 | 0.68 | 1/5 | 1/5 | no |
| xyz:GOLD | -7.66 | -21.48 | -10.99 | -23.51 | 124 | 15.32 | 10.03 | 0.48 | 0/5 | 0/5 | no |
| xyz:SILVER | -14.72 | -35.28 | -19.01 | -37.30 | 212 | 20.75 | 15.84 | 0.57 | 1/5 | 0/5 | no |
| xyz:CL | -12.22 | -34.77 | -24.65 | -43.29 | 205 | 22.44 | 17.27 | 0.72 | 0/5 | 0/5 | no |
| xyz:COPPER | -11.39 | -26.93 | -11.88 | -27.08 | 146 | 13.01 | 8.49 | 0.31 | 0/5 | 0/5 | no |
| xyz:XYZ100 | -8.18 | -20.55 | -8.29 | -20.55 | 119 | 15.13 | 9.79 | 0.31 | 1/5 | 0/5 | no |
| xyz:NVDA | -7.44 | -25.07 | -9.15 | -25.82 | 160 | 18.12 | 12.93 | 0.64 | 0/5 | 0/5 | no |
| xyz:TSLA | -11.16 | -28.43 | -11.16 | -28.43 | 164 | 21.95 | 16.30 | 0.56 | 1/5 | 0/5 | no |

### Trade risks and remarks

- BTC: average win 0.29 USDC; average loss -0.14 USDC; expectancy -0.05 USDC/trade; worst trade -0.75 USDC; longest losing streak 18. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.84%/-6.52% (45 trades), -3.14%/-5.57% (41 trades), -1.09%/-3.42% (38 trades), -4.79%/-7.94% (54 trades), 0.67%/-2.20% (47 trades).
- ETH: average win 0.39 USDC; average loss -0.21 USDC; expectancy -0.07 USDC/trade; worst trade -1.29 USDC; longest losing streak 21. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.76%/-7.20% (41 trades), -5.28%/-7.60% (39 trades), -1.41%/-4.20% (45 trades), -4.78%/-7.56% (47 trades), -0.06%/-3.55% (57 trades).
- SOL: average win 0.50 USDC; average loss -0.23 USDC; expectancy -0.06 USDC/trade; worst trade -1.23 USDC; longest losing streak 11. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -6.68%/-9.41% (47 trades), -0.21%/-2.69% (40 trades), -5.41%/-8.56% (53 trades), -3.16%/-5.46% (38 trades), 3.87%/1.22% (40 trades).
- xyz:GOLD: average win 0.37 USDC; average loss -0.14 USDC; expectancy -0.06 USDC/trade; worst trade -0.65 USDC; longest losing streak 17. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.90%/-6.20% (34 trades), -1.93%/-4.94% (24 trades), -0.76%/-3.48% (21 trades), -1.36%/-3.02% (13 trades), -2.08%/-6.29% (34 trades).
- xyz:SILVER: average win 0.45 USDC; average loss -0.20 USDC; expectancy -0.07 USDC/trade; worst trade -0.95 USDC; longest losing streak 11. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -4.58%/-9.71% (43 trades), 0.04%/-4.63% (37 trades), -2.45%/-7.74% (43 trades), -3.70%/-9.86% (51 trades), -5.34%/-10.10% (40 trades).
- xyz:CL: average win 0.67 USDC; average loss -0.27 USDC; expectancy -0.06 USDC/trade; worst trade -1.60 USDC; longest losing streak 19. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -5.99%/-12.06% (45 trades), -4.14%/-10.70% (48 trades), -0.93%/-6.06% (39 trades), -0.31%/-4.66% (33 trades), -0.62%/-6.81% (42 trades).
- xyz:COPPER: average win 0.27 USDC; average loss -0.13 USDC; expectancy -0.08 USDC/trade; worst trade -0.93 USDC; longest losing streak 26. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.79%/-6.45% (29 trades), -0.27%/-3.15% (22 trades), -4.14%/-8.98% (39 trades), -1.58%/-5.12% (28 trades), -3.28%/-7.14% (31 trades).
- xyz:XYZ100: average win 0.21 USDC; average loss -0.12 USDC; expectancy -0.07 USDC/trade; worst trade -0.68 USDC; longest losing streak 17. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.37%/-4.23% (23 trades), 0.79%/-1.05% (15 trades), -2.53%/-6.23% (31 trades), -4.05%/-8.44% (36 trades), -1.42%/-3.38% (16 trades).
- xyz:NVDA: average win 0.46 USDC; average loss -0.16 USDC; expectancy -0.05 USDC/trade; worst trade -0.69 USDC; longest losing streak 13. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.68%/-6.69% (32 trades), -0.64%/-4.14% (27 trades), -2.29%/-6.29% (31 trades), -0.47%/-5.42% (39 trades), -1.44%/-5.62% (33 trades).
- xyz:TSLA: average win 0.40 USDC; average loss -0.20 USDC; expectancy -0.07 USDC/trade; worst trade -1.12 USDC; longest losing streak 12. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -3.86%/-7.93% (33 trades), 0.31%/-3.93% (33 trades), -3.39%/-7.54% (33 trades), -0.75%/-5.25% (35 trades), -3.65%/-7.58% (32 trades).

## zscore_48_2

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -0.08 | -6.47 | -6.84 | -9.65 | 102 | 66.67 | 57.06 | 1.00 | 3/5 | 2/5 | no |
| ETH | -2.31 | -8.24 | -9.97 | -12.67 | 95 | 70.53 | 60.70 | 0.90 | 2/5 | 1/5 | no |
| SOL | -3.78 | -9.67 | -13.69 | -16.69 | 90 | 64.44 | 54.15 | 0.86 | 2/5 | 1/5 | no |
| xyz:GOLD | -5.01 | -17.27 | -6.35 | -17.65 | 105 | 58.10 | 48.54 | 0.65 | 1/5 | 0/5 | no |
| xyz:SILVER | 4.50 | -10.62 | -8.25 | -13.97 | 118 | 73.73 | 65.13 | 1.18 | 2/5 | 2/5 | no |
| xyz:CL | -14.02 | -25.11 | -16.27 | -26.48 | 87 | 57.47 | 46.98 | 0.61 | 0/5 | 0/5 | no |
| xyz:COPPER | -3.29 | -16.29 | -5.83 | -16.82 | 104 | 63.46 | 53.88 | 0.76 | 1/5 | 0/5 | no |
| xyz:XYZ100 | -6.37 | -17.52 | -7.25 | -17.99 | 101 | 56.44 | 46.71 | 0.50 | 0/5 | 0/5 | no |
| xyz:NVDA | -5.48 | -16.74 | -7.82 | -18.36 | 93 | 60.22 | 50.05 | 0.72 | 0/5 | 0/5 | no |
| xyz:TSLA | -3.34 | -16.03 | -6.70 | -17.34 | 106 | 65.09 | 55.64 | 0.86 | 2/5 | 0/5 | no |

### Trade risks and remarks

- BTC: average win 0.26 USDC; average loss -0.53 USDC; expectancy -0.00 USDC/trade; worst trade -4.71 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.82%/-0.33% (18 trades), 2.29%/0.80% (23 trades), -2.78%/-3.93% (18 trades), 2.03%/0.70% (20 trades), -2.41%/-4.02% (25 trades).
- ETH: average win 0.33 USDC; average loss -0.87 USDC; expectancy -0.02 USDC/trade; worst trade -6.14 USDC; longest losing streak 2. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.79%/-2.89% (17 trades), 4.18%/2.84% (20 trades), -3.76%/-4.84% (17 trades), 0.38%/-0.91% (19 trades), -1.82%/-3.48% (26 trades).
- SOL: average win 0.39 USDC; average loss -0.83 USDC; expectancy -0.04 USDC/trade; worst trade -5.47 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 2.36%/1.08% (18 trades), -1.08%/-2.21% (17 trades), -5.28%/-6.34% (18 trades), 0.25%/-1.06% (20 trades), -0.72%/-2.15% (21 trades).
- xyz:GOLD: average win 0.15 USDC; average loss -0.32 USDC; expectancy -0.05 USDC/trade; worst trade -2.43 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.37%/-4.05% (21 trades), -0.52%/-3.23% (21 trades), -1.58%/-4.38% (22 trades), -1.90%/-4.23% (18 trades), 0.14%/-3.09% (25 trades).
- xyz:SILVER: average win 0.33 USDC; average loss -0.79 USDC; expectancy 0.04 USDC/trade; worst trade -2.95 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 5.37%/2.12% (24 trades), -3.58%/-6.45% (22 trades), -0.95%/-3.85% (23 trades), -0.46%/-2.95% (19 trades), 4.45%/0.16% (32 trades).
- xyz:CL: average win 0.44 USDC; average loss -0.97 USDC; expectancy -0.16 USDC/trade; worst trade -5.61 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -7.63%/-10.59% (17 trades), -0.06%/-3.16% (18 trades), -2.63%/-4.74% (14 trades), -1.99%/-4.83% (21 trades), -3.02%/-5.33% (18 trades).
- xyz:COPPER: average win 0.16 USDC; average loss -0.36 USDC; expectancy -0.03 USDC/trade; worst trade -1.15 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.31%/-4.21% (22 trades), -0.42%/-3.49% (22 trades), -2.20%/-4.61% (18 trades), -0.89%/-3.87% (22 trades), 1.57%/-1.59% (23 trades).
- xyz:XYZ100: average win 0.11 USDC; average loss -0.29 USDC; expectancy -0.06 USDC/trade; worst trade -1.06 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.93%/-3.37% (19 trades), -1.51%/-4.12% (21 trades), -0.92%/-3.67% (22 trades), -2.11%/-4.60% (20 trades), -1.08%/-3.70% (21 trades).
- xyz:NVDA: average win 0.25 USDC; average loss -0.53 USDC; expectancy -0.06 USDC/trade; worst trade -1.92 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.56%/-3.15% (19 trades), -1.02%/-3.88% (21 trades), -0.35%/-2.75% (18 trades), -0.45%/-3.12% (20 trades), -3.38%/-5.44% (16 trades).
- xyz:TSLA: average win 0.29 USDC; average loss -0.63 USDC; expectancy -0.03 USDC/trade; worst trade -3.52 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.33%/-3.69% (18 trades), -0.05%/-3.35% (25 trades), 1.47%/-1.02% (19 trades), -5.36%/-8.21% (23 trades), 1.58%/-1.60% (24 trades).

## zscore_168_2

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -3.76 | -5.85 | -7.87 | -8.95 | 28 | 67.86 | 49.34 | 0.68 | 2/5 | 2/5 | no |
| ETH | 1.14 | -1.33 | -11.21 | -12.15 | 33 | 78.79 | 62.25 | 1.07 | 3/5 | 3/5 | no |
| SOL | -3.88 | -5.89 | -13.19 | -14.24 | 26 | 73.08 | 53.92 | 0.78 | 2/5 | 2/5 | no |
| xyz:GOLD | -4.38 | -7.51 | -6.07 | -8.80 | 24 | 58.33 | 38.83 | 0.46 | 1/5 | 0/5 | no |
| xyz:SILVER | -3.86 | -7.62 | -6.97 | -9.63 | 28 | 60.71 | 42.41 | 0.71 | 3/5 | 0/5 | no |
| xyz:CL | -7.03 | -12.02 | -12.51 | -16.06 | 24 | 50.00 | 31.43 | 0.61 | 1/5 | 1/5 | no |
| xyz:COPPER | 2.49 | -2.52 | -3.63 | -5.21 | 31 | 70.97 | 53.41 | 1.44 | 4/5 | 1/5 | no |
| xyz:XYZ100 | -4.56 | -7.17 | -5.41 | -7.51 | 21 | 42.86 | 24.47 | 0.34 | 0/5 | 0/5 | no |
| xyz:NVDA | -1.00 | -5.00 | -6.15 | -6.74 | 27 | 62.96 | 44.23 | 0.90 | 4/5 | 1/5 | no |
| xyz:TSLA | 0.32 | -3.33 | -6.57 | -8.70 | 26 | 61.54 | 42.53 | 1.03 | 3/5 | 3/5 | no |

### Trade risks and remarks

- BTC: average win 0.42 USDC; average loss -1.30 USDC; expectancy -0.13 USDC/trade; worst trade -5.27 USDC; longest losing streak 2. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.34%/-0.56% (3 trades), 0.94%/0.34% (8 trades), -3.31%/-3.63% (5 trades), 2.43%/1.84% (8 trades), -3.46%/-4.03% (7 trades).
- ETH: average win 0.66 USDC; average loss -2.27 USDC; expectancy 0.03 USDC/trade; worst trade -7.12 USDC; longest losing streak 2. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 1.62%/1.26% (5 trades), 2.61%/2.00% (9 trades), -4.70%/-5.00% (4 trades), 2.26%/1.69% (7 trades), -0.67%/-1.47% (11 trades).
- SOL: average win 0.72 USDC; average loss -2.52 USDC; expectancy -0.15 USDC/trade; worst trade -8.15 USDC; longest losing streak 2. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 2.47%/2.06% (5 trades), -0.83%/-1.36% (7 trades), -1.50%/-1.94% (5 trades), 1.14%/0.68% (6 trades), -5.30%/-5.76% (5 trades).
- xyz:GOLD: average win 0.26 USDC; average loss -0.81 USDC; expectancy -0.18 USDC/trade; worst trade -2.30 USDC; longest losing streak 2. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -1.67%/-2.21% (4 trades), -0.87%/-1.68% (6 trades), -1.57%/-2.08% (4 trades), 0.20%/-0.77% (7 trades), -0.67%/-1.64% (7 trades).
- xyz:SILVER: average win 0.55 USDC; average loss -1.20 USDC; expectancy -0.14 USDC/trade; worst trade -3.03 USDC; longest losing streak 3. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.19%/-0.48% (5 trades), -2.40%/-3.13% (5 trades), -2.37%/-3.29% (7 trades), 0.53%/-0.48% (7 trades), 0.15%/-0.98% (8 trades).
- xyz:CL: average win 0.92 USDC; average loss -1.51 USDC; expectancy -0.29 USDC/trade; worst trade -5.16 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 3.45%/2.15% (5 trades), -0.81%/-2.57% (5 trades), -2.87%/-3.89% (6 trades), -1.97%/-2.93% (6 trades), -5.79%/-6.56% (5 trades).
- xyz:COPPER: average win 0.37 USDC; average loss -0.63 USDC; expectancy 0.08 USDC/trade; worst trade -1.61 USDC; longest losing streak 2. Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%.
  Chronological blocks, base/stress: 0.63%/-0.25% (6 trades), -1.99%/-3.20% (7 trades), 0.73%/-0.36% (7 trades), 0.91%/-0.19% (7 trades), 2.17%/1.09% (7 trades).
- xyz:XYZ100: average win 0.26 USDC; average loss -0.57 USDC; expectancy -0.22 USDC/trade; worst trade -1.26 USDC; longest losing streak 4. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.16%/-0.73% (4 trades), -2.34%/-2.78% (3 trades), -1.79%/-2.52% (5 trades), -0.11%/-0.85% (6 trades), -0.29%/-1.08% (6 trades).
- xyz:NVDA: average win 0.50 USDC; average loss -0.95 USDC; expectancy -0.04 USDC/trade; worst trade -2.33 USDC; longest losing streak 3. Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 2.08%/1.33% (5 trades), -4.07%/-4.85% (4 trades), 0.16%/-0.84% (7 trades), 0.63%/-0.52% (8 trades), 0.23%/-0.62% (6 trades).
- xyz:TSLA: average win 0.71 USDC; average loss -1.10 USDC; expectancy 0.01 USDC/trade; worst trade -5.13 USDC; longest losing streak 2. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 2.59%/2.02% (4 trades), -2.28%/-3.35% (7 trades), 1.88%/1.01% (6 trades), -4.29%/-4.81% (4 trades), 2.44%/1.45% (7 trades).

## funding_carry_24

| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % | PF | Base blocks | Stress blocks | Pass |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| BTC | -1.85 | -4.94 | -6.54 | -7.65 | 44 | 47.73 | 33.75 | 0.80 | 2/5 | 1/5 | no |
| ETH | 2.87 | -0.46 | -5.10 | -5.89 | 42 | 61.90 | 46.81 | 1.28 | 3/5 | 3/5 | no |
| SOL | -0.48 | -4.27 | -7.68 | -8.85 | 54 | 61.11 | 47.79 | 0.96 | 4/5 | 1/5 | no |
| xyz:GOLD | -5.61 | -11.84 | -6.28 | -11.99 | 48 | 41.67 | 28.85 | 0.46 | 1/5 | 1/5 | no |
| xyz:SILVER | -4.62 | -11.60 | -8.53 | -14.48 | 52 | 50.00 | 36.89 | 0.76 | 1/5 | 1/5 | no |
| xyz:CL | -6.05 | -23.72 | -15.42 | -27.64 | 116 | 41.38 | 32.83 | 0.84 | 2/5 | 0/5 | no |
| xyz:COPPER | 3.53 | -9.27 | -3.80 | -12.14 | 89 | 48.31 | 38.22 | 1.34 | 3/5 | 0/5 | no |
| xyz:XYZ100 | 0.23 | -5.97 | -1.95 | -6.58 | 48 | 35.42 | 23.43 | 1.06 | 2/5 | 0/5 | no |
| xyz:NVDA | 3.13 | -5.88 | -4.51 | -6.10 | 63 | 49.21 | 37.27 | 1.30 | 3/5 | 1/5 | no |
| xyz:TSLA | -5.86 | -14.17 | -10.48 | -15.99 | 68 | 38.24 | 27.61 | 0.62 | 1/5 | 0/5 | no |

### Trade risks and remarks

- BTC: average win 0.34 USDC; average loss -0.39 USDC; expectancy -0.04 USDC/trade; worst trade -2.56 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 1.29%/0.56% (11 trades), -0.33%/-1.02% (11 trades), 0.56%/-0.12% (10 trades), -1.82%/-2.30% (5 trades), -1.44%/-2.13% (8 trades).
- ETH: average win 0.51 USDC; average loss -0.65 USDC; expectancy 0.07 USDC/trade; worst trade -3.14 USDC; longest losing streak 2. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%.
  Chronological blocks, base/stress: 1.99%/1.27% (11 trades), -0.87%/-1.57% (10 trades), 4.05%/3.54% (6 trades), -3.16%/-3.67% (5 trades), 1.08%/0.12% (12 trades).
- SOL: average win 0.40 USDC; average loss -0.65 USDC; expectancy -0.01 USDC/trade; worst trade -5.35 USDC; longest losing streak 3. Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 2.10%/0.90% (16 trades), 0.34%/-0.07% (6 trades), 0.85%/-0.25% (16 trades), 0.25%/-0.36% (8 trades), -3.85%/-4.52% (9 trades).
- xyz:GOLD: average win 0.24 USDC; average loss -0.37 USDC; expectancy -0.12 USDC/trade; worst trade -1.76 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -2.16%/-3.78% (12 trades), 2.00%/0.83% (8 trades), -0.79%/-2.26% (11 trades), -2.76%/-4.20% (10 trades), -1.99%/-2.94% (7 trades).
- xyz:SILVER: average win 0.56 USDC; average loss -0.74 USDC; expectancy -0.09 USDC/trade; worst trade -3.85 USDC; longest losing streak 5. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.80%/-2.37% (11 trades), -0.05%/-1.97% (13 trades), 3.45%/1.96% (10 trades), -3.10%/-4.55% (10 trades), -3.83%/-5.04% (9 trades).
- xyz:CL: average win 0.69 USDC; average loss -0.57 USDC; expectancy -0.05 USDC/trade; worst trade -3.28 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 3.89%/-1.01% (25 trades), -2.00%/-6.35% (19 trades), -2.21%/-6.50% (30 trades), -7.37%/-10.90% (28 trades), 1.70%/-1.45% (14 trades).
- xyz:COPPER: average win 0.32 USDC; average loss -0.22 USDC; expectancy 0.04 USDC/trade; worst trade -1.41 USDC; longest losing streak 7. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%.
  Chronological blocks, base/stress: 2.63%/-0.45% (21 trades), -1.25%/-4.29% (21 trades), 2.62%/-0.32% (20 trades), -1.98%/-4.51% (18 trades), 1.56%/-0.48% (13 trades).
- xyz:XYZ100: average win 0.25 USDC; average loss -0.13 USDC; expectancy 0.00 USDC/trade; worst trade -0.40 USDC; longest losing streak 8. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: 0.09%/-2.57% (20 trades), -0.04%/-1.32% (10 trades), 0.63%/-0.65% (10 trades), -0.49%/-1.36% (7 trades), -0.01%/-0.14% (1 trades).
- xyz:NVDA: average win 0.44 USDC; average loss -0.33 USDC; expectancy 0.05 USDC/trade; worst trade -2.00 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%.
  Chronological blocks, base/stress: 1.71%/-0.41% (15 trades), -2.07%/-4.04% (14 trades), 4.87%/1.83% (20 trades), 0.13%/-1.09% (8 trades), -1.35%/-2.26% (7 trades).
- xyz:TSLA: average win 0.36 USDC; average loss -0.36 USDC; expectancy -0.09 USDC/trade; worst trade -1.67 USDC; longest losing streak 6. Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined.
  Chronological blocks, base/stress: -0.73%/-2.18% (11 trades), -2.16%/-3.82% (12 trades), -2.18%/-5.27% (24 trades), 0.16%/-1.63% (13 trades), -1.02%/-2.07% (8 trades).

## Unavailable markets

- xyz:SP500: Declared dataset unavailable; no shortened-window substitute.
