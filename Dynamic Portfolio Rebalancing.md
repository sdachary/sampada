# Dynamic Portfolio Rebalancing Specification

## 1. Objective & Portfolio Philosophy
This specification defines a flexible, rule-driven **Dual-Engine Portfolio Rebalancing Engine** designed to balance two core financial goals:
1. **Income Engine (`Dividend`):** Generate reliable dividend cash flow that progressively covers **fixed monthly living expenses**.
2. **Wealth Engine (`Growth`):** Compound capital over the long term through growth-oriented equities/ETFs.

Unlike static cash-splitting, this engine dynamically evaluates **current portfolio drift**, **asset-level performance (buy-the-dip signals)**, and **income coverage targets** to recommend exact `BUY` / `HOLD` quantities using available new capital.

---

## 2. Configurable Strategy Parameters
Expose these settings in a strategy config object (or UI settings panel) so rebalancing rules can be tuned without code changes:

| Parameter | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `investmentAmount` | `number` | `25000` | New capital available to deploy in this rebalance cycle. |
| `monthlyFixedExpenses` | `number` | `50000` | Target monthly expenses to cover with dividends. |
| `targetDividendWeight` | `number (0-1)` | `0.60` | Target share of total portfolio value (or new cash) in `Dividend` assets. |
| `targetGrowthWeight` | `number (0-1)` | `0.40` | Target share of total portfolio value (or new cash) in `Growth` assets (`1 - targetDividendWeight`). |
| `rebalanceMode` | `enum` | `CASH_FLOW_ONLY` | `CASH_FLOW_ONLY` (Buy/Hold only, no selling) or `FULL_REBALANCE` (Buy/Sell/Hold). |
| `allocationMethod` | `enum` | `TARGET_DRIFT` | `TARGET_DRIFT` (fund underweight buckets/assets first) or `FIXED_SPLIT` (strictly split new cash by target %). |
| `dipThresholdPct` | `number` | `-0.10` | Performance % threshold (e.g., `-10%`) that triggers "Buy the Dip" priority. |
| `dipBonusPoolPct` | `number (0-1)` | `0.25` | Share of `investmentAmount` (or leftover cash) reserved for dip-buying opportunities. |
| `driftTolerancePct` | `number` | `0.05` | Minimum drift (e.g., `5%`) required before triggering a rebalance action. |
| `allowFractionalShares` | `boolean` | `false` | If `false`, round down (`Math.floor`) to whole shares and track leftover cash. |
| `minOrderValue` | `number` | `500` | Minimum order size (in currency) to avoid tiny, fee-inefficient trades. |

---

## 3. Data Model

### A. Input: Holding Item
Each holding in the portfolio should provide:
```json
{
  "symbol": "COALINDIA",
  "qty": 50,
  "avgCost": 408.01,
  "ltp": 391.25,
  "assetType": "Dividend",        // "Dividend" | "Growth"
  "targetAssetWeight": 0.15,      // Optional: target % within its bucket (if null, equal-weight)
  "dividendYieldPct": 0.062       // Optional: annual dividend yield (e.g., 6.2%) for expense coverage
}
B. Output: Rebalance Recommendation Item
{
  "symbol": "COALINDIA",
  "currentValue": 19562.50,
  "currentWeight": 0.12,
  "targetValue": 24000.00,
  "shortfall": 4437.50,           // Positive = underweight, Negative = overweight
  "performancePct": -0.0411,      // (ltp - avgCost) / avgCost
  "isDipOpportunity": false,
  "allocatedCapital": 3000.00,
  "suggestedQty": 7,
  "actualCost": 2738.75,
  "action": "BUY"                 // "BUY" | "HOLD" | "SELL" (if FULL_REBALANCE)
}
4. Core Calculation PipelineStep 1: Portfolio Valuation & Expense Coverage Metrics

For every holding $i$:
currentValue[i] = qty[i] * ltp[i]
investedValue[i] = qty[i] * avgCost[i]
performancePct[i] = avgCost[i] > 0 ? (ltp[i] - avgCost[i]) / avgCost[i] : 0
annualDividend[i] = currentValue[i] * (dividendYieldPct[i] || 0)
Portfolio-level totals:
totalPortfolioValue = SUM(currentValue)
projectedTotalValue = totalPortfolioValue + investmentAmount
totalDividendValue = SUM(currentValue where assetType == "Dividend")
totalGrowthValue = SUM(currentValue where assetType == "Growth")
estimatedMonthlyDividend = SUM(annualDividend) / 12
expenseCoverageRatio = monthlyFixedExpenses > 0 ? estimatedMonthlyDividend / monthlyFixedExpenses : 0
Step 2: Bucket-Level Capital Allocation (Dividend vs. Growth)

If allocationMethod == "TARGET_DRIFT":
Compute target bucket values based on projectedTotalValue:
targetDividendTotal = projectedTotalValue * targetDividendWeight
targetGrowthTotal = projectedTotalValue * targetGrowthWeight
Compute bucket shortfalls (clamped at 0 for CASH_FLOW_ONLY):
dividendBucketNeed = MAX(0, targetDividendTotal - totalDividendValue)
growthBucketNeed = MAX(0, targetGrowthTotal - totalGrowthValue)
totalNeed = dividendBucketNeed + growthBucketNeed
Distribute investmentAmount proportionally to need:
If totalNeed > 0:
dividendBudget = investmentAmount * (dividendBucketNeed / totalNeed)
growthBudget = investmentAmount * (growthBucketNeed / totalNeed)
Else (fallback to fixed split):
dividendBudget = investmentAmount * targetDividendWeight
growthBudget = investmentAmount * targetGrowthWeight
(Note: If allocationMethod == "FIXED_SPLIT", skip drift and use investmentAmount * targetDividendWeight and investmentAmount * targetGrowthWeight directly.)
Step 3: Asset-Level Allocation & Buy-the-Dip Scoring

Within each bucket (Dividend and Growth), calculate each asset's Allocation Score:
Target Weight Shortfall (shortfall[i]):
If targetAssetWeight[i] is set, assetTarget = bucketTargetTotal * targetAssetWeight[i].
Otherwise, equal-weight across assets in that bucket: assetTarget = bucketTargetTotal / countInBucket.
shortfall[i] = MAX(0, assetTarget - currentValue[i])
Buy-the-Dip Multiplier (dipScore[i]):
If performancePct[i] <= dipThresholdPct (e.g., -10% or worse):
isDipOpportunity = true
Boost weight based on dip depth: dipMultiplier = 1 + ABS(performancePct[i])
Else:
isDipOpportunity = false
dipMultiplier = 1.0
Combined Weight & Capital Allocation:
rawScore[i] = shortfall[i] * dipMultiplier
(Fallback: If all shortfall[i] == 0 in a bucket, distribute bucketBudget by dipMultiplier or equally.)
allocatedCapital[i] = (rawScore[i] / SUM(rawScore in bucket)) * bucketBudget
Step 4: Share Quantity, Leftover Cash & Dip Sweep
Initial Suggested Quantity:
If allocatedCapital[i] < minOrderValue or ltp[i] <= 0, set suggestedQty[i] = 0.
Else if allowFractionalShares: suggestedQty[i] = allocatedCapital[i] / ltp[i].
Else: suggestedQty[i] = Math.floor(allocatedCapital[i] / ltp[i]).
Leftover Cash Sweep (Optional Dip-Buy Pass):
initialSpend = SUM(suggestedQty[i] * ltp[i])
leftoverCash = investmentAmount - initialSpend
Sort eligible dip assets (isDipOpportunity == true and ltp[i] <= leftoverCash) by lowest performancePct[i] (deepest dip first) or highest shortfall[i], and greedily allocate whole shares until leftoverCash cannot buy any more eligible shares.
Final Action:
actualCost[i] = suggestedQty[i] * ltp[i]
action[i] = suggestedQty[i] > 0 ? "BUY" : "HOLD"
(If rebalanceMode == "FULL_REBALANCE" and shortfall[i] < -driftToleranceValue, compute SELL qty.)
5. Edge Cases & Guardrails
Missing / Stale Price (ltp <= 0 or NaN): Exclude from BUY calculations and flag as PRICE_UNAVAILABLE.
Zero Cost Basis (avgCost <= 0): Treat performancePct as 0% to avoid division-by-zero.
Over-Concentration Cap: Optionally enforce a maxSingleAssetWeight (e.g., 15% of portfolio) so dip-buying never over-concentrates in a falling stock.
Cash Constraint: Guarantee SUM(actualCost) <= investmentAmount at all times.
6. Recommended UI / Feature Enhancements
Expense Coverage Progress Bar: Show Estimated Monthly Dividends / Monthly Fixed Expenses (e.g., ₹12,500 / ₹50,000 — 25% Covered) so every rebalance ties back to financial independence.
Interactive Strategy Sliders: Allow real-time adjustment of targetDividendWeight, dipThresholdPct, and investmentAmount with instant preview before confirming trades.
Order Export / Execution: Provide a "Copy Order Basket" or "Export Broker CSV" button containing only BUY rows (Symbol, Qty, Estimated Cost).

If you'd like, I can also tailor this specification to a specific tech stack (e.g., TypeScript/React, Python/FastAPI, or a REST API schema) or add a concrete unit-test checklist for the calculation engine.
