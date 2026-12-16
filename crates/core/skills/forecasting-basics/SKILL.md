---
name: forecasting-basics
description: Builds simple, honest forecasts from time series: cleaning, seasonality, baseline methods, trend models, prediction intervals and backtesting, with assumptions written down. Use for revenue, traffic, demand or capacity planning.
---

# Forecasting basics

## Steps
1. Plot the series; fix gaps, outliers and calendar effects (holidays, month length).
2. Baselines first: last value, moving average, seasonal naive (same period last cycle).
3. Then a model suited to the data: exponential smoothing (ETS), or a regression with trend and seasonality; Prophet-like tools if available.
4. Backtest on past periods; compare error (MAPE/MAE) to the baselines.
5. Report a range (80/95% intervals), not one number, and list assumptions.

## Checks
- The model beats the baseline in backtests, or you say so and use the baseline.
