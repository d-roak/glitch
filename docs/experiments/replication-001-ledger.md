# Published strategy replication ledger

Exploratory reused history; all intended trials remain in the denominator. No live eligibility.
Every trial uses a separate simulated 100 USDC account, not a combined deployable portfolio.
Fees, slippage and candle-open proxy funding are included. Exact oracle funding is unavailable.
A historical lead still requires untouched prospective data and execution validation.

| Market | Candidate | Base % | Stress % | Delay % | Trades | Status |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| BTC | connors_r2_hourly | -3.896 | -10.582 | -5.596 | 117 | rejected |
| BTC | alvarez_rsi5_hourly | 1.166 | 0.042 | 1.165 | 18 | rejected |
| BTC | bollinger_squeeze_hourly | -1.846 | -3.959 | -2.272 | 35 | rejected |
| ETH | connors_r2_hourly | -2.635 | -9.189 | -4.729 | 112 | rejected |
| ETH | alvarez_rsi5_hourly | 0.203 | -1.298 | 0.343 | 24 | rejected |
| ETH | bollinger_squeeze_hourly | -0.377 | -2.665 | -0.548 | 37 | rejected |
| SOL | connors_r2_hourly | -1.410 | -8.082 | -2.845 | 112 | rejected |
| SOL | alvarez_rsi5_hourly | 1.800 | 0.347 | 1.800 | 23 | rejected |
| SOL | bollinger_squeeze_hourly | -1.325 | -3.529 | -3.092 | 37 | rejected |
| xyz:GOLD | connors_r2_hourly | -5.633 | -15.753 | -5.906 | 88 | rejected |
| xyz:GOLD | alvarez_rsi5_hourly | -1.167 | -3.850 | -1.041 | 21 | rejected |
| xyz:GOLD | bollinger_squeeze_hourly | -0.921 | -4.578 | -1.467 | 29 | rejected |
| xyz:SILVER | connors_r2_hourly | -8.684 | -19.298 | -7.343 | 96 | rejected |
| xyz:SILVER | alvarez_rsi5_hourly | -2.885 | -5.893 | -3.140 | 24 | rejected |
| xyz:SILVER | bollinger_squeeze_hourly | -2.994 | -6.679 | -2.639 | 30 | rejected |
| xyz:CL | connors_r2_hourly | -0.871 | -16.938 | -2.999 | 128 | rejected |
| xyz:CL | alvarez_rsi5_hourly | 0.496 | -3.205 | -0.581 | 24 | rejected |
| xyz:CL | bollinger_squeeze_hourly | -7.746 | -11.943 | -5.765 | 34 | rejected |
| xyz:COPPER | connors_r2_hourly | -6.630 | -20.047 | -7.067 | 119 | rejected |
| xyz:COPPER | alvarez_rsi5_hourly | -1.811 | -5.304 | -1.003 | 27 | rejected |
| xyz:COPPER | bollinger_squeeze_hourly | -3.290 | -7.988 | -3.840 | 38 | rejected |
| xyz:SP500 | connors_r2_hourly | n/a | n/a | n/a | n/a | unavailable |
| xyz:SP500 | alvarez_rsi5_hourly | n/a | n/a | n/a | n/a | unavailable |
| xyz:SP500 | bollinger_squeeze_hourly | n/a | n/a | n/a | n/a | unavailable |
| xyz:XYZ100 | connors_r2_hourly | -5.185 | -17.947 | -4.207 | 119 | rejected |
| xyz:XYZ100 | alvarez_rsi5_hourly | 0.923 | -4.612 | 0.344 | 45 | rejected |
| xyz:XYZ100 | bollinger_squeeze_hourly | -2.329 | -6.858 | -3.271 | 39 | rejected |
| xyz:NVDA | connors_r2_hourly | -5.078 | -19.112 | -4.239 | 123 | rejected |
| xyz:NVDA | alvarez_rsi5_hourly | -1.942 | -5.860 | -0.970 | 31 | rejected |
| xyz:NVDA | bollinger_squeeze_hourly | -3.056 | -7.262 | -4.239 | 34 | rejected |
| xyz:TSLA | connors_r2_hourly | -4.836 | -17.024 | -7.418 | 106 | rejected |
| xyz:TSLA | alvarez_rsi5_hourly | -1.909 | -5.912 | -1.345 | 32 | rejected |
| xyz:TSLA | bollinger_squeeze_hourly | -2.851 | -6.325 | -3.348 | 28 | rejected |
| BTC | btc_session_reversal | -10.246 | -21.609 | -6.797 | 212 | rejected |
| ETH | eth_session_reversal | 0.139 | -12.469 | -4.384 | 210 | rejected |
| BTC | reversal_15m | -18.515 | -46.464 | -19.174 | 689 | rejected |
| ETH | reversal_15m | -21.794 | -48.987 | -16.958 | 689 | rejected |
| SOL | reversal_15m | -20.378 | -47.534 | -16.447 | 690 | rejected |
| xyz:GOLD | reversal_15m | n/a | n/a | n/a | n/a | untestable |
| xyz:SILVER | reversal_15m | n/a | n/a | n/a | n/a | untestable |
| xyz:SP500 | reversal_15m | -24.857 | -39.291 | -24.925 | 657 | rejected |
| xyz:XYZ100 | reversal_15m | n/a | n/a | n/a | n/a | untestable |

## Remarks

- BTC / connors_r2_hourly: base/stress blocks -0.281%/-1.342%, -1.661%/-3.752%, -1.741%/-2.235%, -0.198%/-2.041%, -0.066%/-1.704%.
- BTC / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- BTC / alvarez_rsi5_hourly: base/stress blocks -0.695%/-0.823%, -0.220%/-0.596%, 0.770%/0.644%, 1.002%/0.752%, 0.309%/0.068%.
- BTC / alvarez_rsi5_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Fewer than 30 full-period closed positions.
- BTC / bollinger_squeeze_hourly: base/stress blocks 1.259%/0.938%, -1.033%/-1.403%, -1.172%/-1.722%, -0.279%/-0.711%, -0.617%/-1.107%.
- BTC / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- ETH / connors_r2_hourly: base/stress blocks -0.413%/-1.589%, -1.700%/-2.978%, -0.451%/-1.067%, 0.957%/-0.665%, -1.030%/-3.226%.
- ETH / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- ETH / alvarez_rsi5_hourly: base/stress blocks -0.756%/-0.943%, -0.653%/-0.980%, 0.312%/0.187%, -0.045%/-0.419%, 1.369%/0.859%.
- ETH / alvarez_rsi5_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined.
- ETH / bollinger_squeeze_hourly: base/stress blocks 1.941%/1.488%, -1.734%/-2.287%, -0.086%/-0.524%, -0.302%/-0.862%, 0.039%/-0.271%.
- ETH / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- SOL / connors_r2_hourly: base/stress blocks 0.373%/-0.574%, -1.314%/-2.794%, -0.367%/-1.321%, -0.740%/-2.005%, 0.926%/-1.346%.
- SOL / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- SOL / alvarez_rsi5_hourly: base/stress blocks -0.086%/-0.293%, -0.581%/-1.084%, 2.151%/1.943%, 0.052%/-0.263%, 0.503%/0.195%.
- SOL / alvarez_rsi5_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Fewer than 30 full-period closed positions.
- SOL / bollinger_squeeze_hourly: base/stress blocks 1.036%/0.534%, -0.464%/-0.954%, -0.294%/-0.603%, -0.552%/-1.044%, -1.024%/-1.545%.
- SOL / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:GOLD / connors_r2_hourly: base/stress blocks -0.431%/-1.964%, -1.349%/-4.384%, -1.226%/-2.604%, -1.753%/-3.618%, -1.134%/-4.382%.
- xyz:GOLD / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:GOLD / alvarez_rsi5_hourly: base/stress blocks -0.232%/-1.024%, -0.289%/-0.964%, -0.663%/-1.298%, -0.329%/-0.712%, 0.322%/-0.066%.
- xyz:GOLD / alvarez_rsi5_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:GOLD / bollinger_squeeze_hourly: base/stress blocks -0.228%/-0.997%, -0.495%/-1.264%, -0.085%/-0.730%, 0.257%/-0.534%, -0.396%/-1.161%.
- xyz:GOLD / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:SILVER / connors_r2_hourly: base/stress blocks -0.384%/-2.432%, -4.399%/-7.307%, -1.810%/-3.045%, -1.372%/-3.773%, -1.430%/-4.788%.
- xyz:SILVER / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:SILVER / alvarez_rsi5_hourly: base/stress blocks -1.262%/-1.784%, -2.566%/-3.813%, 1.043%/0.649%, -0.893%/-1.406%, 0.521%/0.001%.
- xyz:SILVER / alvarez_rsi5_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:SILVER / bollinger_squeeze_hourly: base/stress blocks -0.955%/-1.716%, -1.227%/-2.236%, -0.339%/-0.986%, -0.095%/-0.864%, -0.427%/-1.070%.
- xyz:SILVER / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:CL / connors_r2_hourly: base/stress blocks -2.596%/-6.129%, 0.365%/-3.066%, -0.517%/-1.607%, -0.271%/-4.052%, 2.204%/-3.311%.
- xyz:CL / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:CL / alvarez_rsi5_hourly: base/stress blocks 0.161%/-0.622%, 1.212%/0.495%, -0.327%/-0.590%, -1.162%/-2.028%, 0.626%/-0.490%.
- xyz:CL / alvarez_rsi5_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:CL / bollinger_squeeze_hourly: base/stress blocks -3.389%/-4.312%, -1.872%/-2.918%, -1.173%/-1.567%, -1.071%/-2.104%, -0.637%/-1.923%.
- xyz:CL / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:COPPER / connors_r2_hourly: base/stress blocks -0.434%/-3.248%, -1.630%/-4.687%, -2.246%/-4.649%, -0.958%/-4.736%, -1.621%/-4.758%.
- xyz:COPPER / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:COPPER / alvarez_rsi5_hourly: base/stress blocks 0.432%/-0.107%, -0.343%/-1.180%, -0.913%/-1.847%, -0.106%/-0.879%, -0.885%/-1.395%.
- xyz:COPPER / alvarez_rsi5_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:COPPER / bollinger_squeeze_hourly: base/stress blocks -0.012%/-0.926%, -0.246%/-1.022%, -1.010%/-1.778%, -0.787%/-1.957%, -1.339%/-2.627%.
- xyz:COPPER / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:SP500 / connors_r2_hourly: Declared dataset unavailable; no network fallback.
- xyz:SP500 / alvarez_rsi5_hourly: Declared dataset unavailable; no network fallback.
- xyz:SP500 / bollinger_squeeze_hourly: Declared dataset unavailable; no network fallback.
- xyz:XYZ100 / connors_r2_hourly: base/stress blocks -0.724%/-2.689%, -1.203%/-5.504%, -0.991%/-4.054%, -1.575%/-4.155%, -0.744%/-3.213%.
- xyz:XYZ100 / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:XYZ100 / alvarez_rsi5_hourly: base/stress blocks 0.482%/-0.560%, 0.222%/-1.279%, 0.668%/-0.839%, 0.001%/-0.859%, -0.456%/-1.198%.
- xyz:XYZ100 / alvarez_rsi5_hourly: Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases.
- xyz:XYZ100 / bollinger_squeeze_hourly: base/stress blocks -1.328%/-2.455%, -0.353%/-1.317%, -0.165%/-1.047%, -0.176%/-1.030%, -0.320%/-1.310%.
- xyz:XYZ100 / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:NVDA / connors_r2_hourly: base/stress blocks -0.144%/-2.966%, -1.138%/-6.431%, -0.327%/-1.862%, -2.084%/-5.178%, -1.486%/-4.241%.
- xyz:NVDA / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:NVDA / alvarez_rsi5_hourly: base/stress blocks 0.633%/-0.155%, -0.177%/-1.643%, 0.228%/-0.164%, -0.776%/-1.416%, -1.953%/-2.839%.
- xyz:NVDA / alvarez_rsi5_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:NVDA / bollinger_squeeze_hourly: base/stress blocks -1.317%/-2.463%, -0.398%/-1.046%, -0.861%/-1.511%, -0.782%/-1.686%, 0.268%/-0.770%.
- xyz:NVDA / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:TSLA / connors_r2_hourly: base/stress blocks -1.644%/-3.029%, 1.099%/-2.141%, -1.060%/-3.969%, -0.528%/-3.202%, -2.817%/-6.049%.
- xyz:TSLA / connors_r2_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:TSLA / alvarez_rsi5_hourly: base/stress blocks -1.422%/-1.818%, 0.416%/-0.884%, 0.535%/-0.124%, -0.978%/-1.360%, -0.469%/-1.872%.
- xyz:TSLA / alvarez_rsi5_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:TSLA / bollinger_squeeze_hourly: base/stress blocks -0.055%/-0.834%, -0.791%/-1.553%, -1.381%/-2.144%, -0.396%/-1.035%, -0.267%/-0.911%.
- xyz:TSLA / bollinger_squeeze_hourly: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Fewer than 30 full-period closed positions; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- BTC / btc_session_reversal: base/stress blocks 2.013%/-0.426%, -1.338%/-4.173%, -8.956%/-11.110%, 1.238%/-1.919%, -3.385%/-6.073%.
- BTC / btc_session_reversal: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- ETH / eth_session_reversal: base/stress blocks 6.005%/3.192%, 2.026%/-0.384%, -5.805%/-7.810%, -1.762%/-4.917%, 0.287%/-2.952%.
- ETH / eth_session_reversal: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- BTC / reversal_15m: base/stress blocks -3.741%/-11.791%, -3.696%/-11.002%, -4.132%/-12.278%, -4.677%/-12.316%, -3.737%/-11.482%.
- BTC / reversal_15m: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- ETH / reversal_15m: base/stress blocks -3.410%/-11.635%, -4.872%/-12.688%, -4.924%/-12.583%, -5.858%/-13.503%, -4.829%/-12.386%.
- ETH / reversal_15m: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- SOL / reversal_15m: base/stress blocks -2.443%/-10.982%, -5.165%/-12.413%, -4.622%/-12.487%, -5.673%/-12.766%, -4.331%/-12.095%.
- SOL / reversal_15m: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:GOLD / reversal_15m: Unobserved liquidity in source five-minute candles.
- xyz:SILVER / reversal_15m: Unobserved liquidity in source five-minute candles.
- xyz:SP500 / reversal_15m: base/stress blocks -6.886%/-17.615%, -6.727%/-17.658%, -6.852%/-17.813%, -6.548%/-17.584%, -6.424%/-16.856%.
- xyz:SP500 / reversal_15m: Fewer than 4/5 positive base blocks; Fewer than 4/5 positive stress blocks; Full-period return not positive in both cost cases; Base or stressed bar-close drawdown exceeds 5%; Net profit factor below 1.2 or undefined; One-bar-delayed full-period net return is not positive.
- xyz:XYZ100 / reversal_15m: Unobserved liquidity in source five-minute candles.
