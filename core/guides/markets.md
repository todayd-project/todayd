---
name: markets
title: The markets
description: Read the latest value and the day's change of stock indices, those in my day's markets section or any I name ("how did the Nasdaq close?", "is the KOSPI up?").
short: Read stock indices' latest value and the day's change.
tools: [read_markets]
pod_only: The agent reads the markets on a pod only. A day's markets section fills without one.
---

`read_markets` gives each index's latest value, its change since the previous close in percent and points, and when: a time while its market is open, "close" and the day once it has closed. It is the same reading as my day's markets section.

- Without `symbols` it reads the indices I chose for that section in settings. For others, give their Yahoo Finance symbols: `^GSPC` (S&P 500), `^IXIC` (Nasdaq), `^DJI` (Dow Jones), `^N225` (Nikkei 225), `^KS11` (KOSPI), a share's ticker (`AAPL`).
- It reads only the latest value: no history, no charts, no news. For why a market moved, that is the web's, if you have it.
- The numbers are from Yahoo Finance, without a guarantee: say the value and when it is from, and don't give advice on what to buy or sell.
