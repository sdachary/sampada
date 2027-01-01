//! Utility functions ported from worker/src/api/util.ts

use chrono::Datelike;
use serde::{Deserialize, Serialize};
use sha2::{Sha256, Digest};
use std::collections::HashMap;

/// wasm32 has no OS clock: `std::time::Instant::now()` and
/// `std::time::SystemTime::now()` panic there. Use JavaScript `Date.now()`.
pub fn now_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }
}

/// A `SystemTime` suitable for cron handlers on both wasm32 and native.
pub fn system_now() -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_millis(now_ms())
}

/// Currency codes supported by the application.
pub const CURRENCY_CODES: &[&str] = &[
    "INR", "USD", "EUR", "GBP", "JPY", "CNY", "AUD", "CAD", "CHF", "SGD",
    "HKD", "KRW", "SEK", "NOK", "DKK", "NZD", "MXN", "BRL", "ZAR", "TRY",
    "RUB", "PLN", "THB", "IDR", "MYR", "PHP", "CZK", "ILS", "AED", "SAR",
    "NGN", "KES",
];

/// Round to 2 decimal places.
pub fn round2(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

/// Round to 1 decimal place.
pub fn round1(n: f64) -> f64 {
    (n * 10.0).round() / 10.0
}

/// Coerce to number (null/undefined -> 0).
pub fn num(v: Option<f64>) -> f64 {
    v.unwrap_or(0.0)
}

/// Coerce to boolean (Rails-like: 1/true -> true).
pub fn bool_flag(v: Option<i64>) -> bool {
    v == Some(1)
}

/// Currency symbol for a code.
pub fn symbol_for(code: Option<&str>) -> &'static str {
    match code {
        Some("INR") => "₹",
        Some("USD") => "$",
        Some("EUR") => "€",
        Some("GBP") => "£",
        Some("JPY") => "¥",
        Some("CNY") => "¥",
        Some("AUD") => "A$",
        Some("CAD") => "C$",
        Some("CHF") => "Fr",
        Some("SGD") => "S$",
        Some("HKD") => "HK$",
        Some("KRW") => "₩",
        Some("SEK") => "kr",
        Some("NOK") => "kr",
        Some("DKK") => "kr",
        Some("NZD") => "NZ$",
        Some("MXN") => "MX$",
        Some("BRL") => "R$",
        Some("ZAR") => "R",
        Some("TRY") => "₺",
        Some("RUB") => "₽",
        Some("PLN") => "zł",
        Some("THB") => "฿",
        Some("IDR") => "Rp",
        Some("MYR") => "RM",
        Some("PHP") => "₱",
        Some("CZK") => "Kč",
        Some("ILS") => "₪",
        Some("AED") => "د.إ",
        Some("SAR") => "﷼",
        Some("NGN") => "₦",
        Some("KES") => "KSh",
        _ => "₹",
    }
}

/// Today's date in ISO format (YYYY-MM-DD).
pub fn today_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

/// Current time in ISO 8601 format (RFC3339).
pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Parse a CSV line into fields (handles quoted fields with commas).
pub fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                fields.push(current);
                current = String::new();
            }
            _ => current.push(c),
        }
    }
    fields.push(current);
    fields
}

/// Success response helper (matches Rails `render_success` envelope).
pub fn success<T: serde::Serialize>(data: T) -> serde_json::Value {
    serde_json::json!({ "data": data })
}

/// Add months to an ISO date string, clamping day to month end.
pub fn add_months_clamped(iso: &str, months: i64) -> String {
    let date = chrono::NaiveDate::parse_from_str(iso, "%Y-%m-%d")
        .unwrap_or_else(|_| chrono::Utc::now().date_naive());
    let mut year = date.year();
    let mut month = date.month() as i64 + months;
    while month > 12 {
        month -= 12;
        year += 1;
    }
    while month < 1 {
        month += 12;
        year -= 1;
    }
    let day = date.day().min(
        chrono::NaiveDate::from_ymd_opt(year, (month % 12 + 1) as u32, 1)
            .or_else(|| chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1))
            .map(|d| d - chrono::Duration::days(1))
            .map(|d| d.day())
            .unwrap_or(28)
    );
    chrono::NaiveDate::from_ymd_opt(year, month as u32, day)
        .unwrap_or_else(|| chrono::Utc::now().date_naive())
        .format("%Y-%m-%d")
        .to_string()
}

/// Check if a feature flag is enabled for a user.
/// Defaults to true unless explicitly set to 'off' in settings.
pub async fn feature_flag_enabled(
    db: &crate::db::DbPool,
    key: &str,
    user_id: &str,
) -> bool {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT value FROM settings WHERE user_id = ? AND key = ?"
    )
    .bind(user_id)
    .bind(format!("{}_enabled", key))
    .fetch_optional(db)
    .await
    .unwrap_or(None);
    row.map(|r| r.0).as_deref() != Some("off")
}

/// Debt for payoff planning.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayoffDebt {
    pub id: String,
    pub balance: f64,
    pub interest_rate: f64,
    pub min_payment: f64,
}

/// Options for avalanche plan calculation.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AvalancheOptions {
    pub extra_payment: f64,
    pub lump_sum_amount: f64,
    pub annual_extra: f64,
    pub custom_extra_payments: std::collections::HashMap<i64, f64>,
    pub strategy: String,
}

/// Result of avalanche plan calculation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AvalancheResult {
    pub months: i64,
    pub total_interest: f64,
    pub schedule: Vec<serde_json::Value>,
}

/// Avalanche (highest-interest-first) or snowball (smallest-balance-first) payoff plan.
/// Mirrors the Ruby/TypeScript implementation exactly.
pub fn avalanche_plan(
    debts: Vec<PayoffDebt>,
    opts: AvalancheOptions,
) -> AvalancheResult {
    let mut ordered = debts;
    if opts.strategy == "snowball" {
        ordered.sort_by(|a, b| a.balance.partial_cmp(&b.balance).unwrap());
    } else {
        ordered.sort_by(|a, b| b.interest_rate.partial_cmp(&a.interest_rate).unwrap());
    }

    let extra = opts.extra_payment;
    let lump_sum = opts.lump_sum_amount;
    let annual_extra = opts.annual_extra;
    let custom = opts.custom_extra_payments;

    let mut months = 0;
    let mut total_interest = 0.0;
    let mut schedule = Vec::new();
    const MAX_MONTHS: i64 = 1200;

    while ordered.iter().any(|d| d.balance > 0.0) && months < MAX_MONTHS {
        months += 1;
        let mut payment = extra;
        let mut month_interest = 0.0;
        let mut month_principal = 0.0;

        // Find first positive index before mutable iteration
        let first_positive_idx = ordered.iter().position(|d| d.balance > 0.0).unwrap_or(0);

        for (index, debt) in ordered.iter_mut().enumerate() {
            if debt.balance <= 0.0 { continue; }
            let interest = debt.balance * (debt.interest_rate / 100.0 / 12.0);
            debt.balance += interest;
            total_interest += interest;
            month_interest += interest;
            let monthly_min = debt.min_payment.min(debt.balance);
            debt.balance -= monthly_min;
            month_principal += monthly_min;
            if index == first_positive_idx {
                payment += monthly_min;
            }
        }

        let mut extra_amount = payment;
        if months == 1 {
            extra_amount += lump_sum;
        }
        if months % 12 == 0 {
            extra_amount += annual_extra;
        }
        if let Some(&amt) = custom.get(&months) {
            extra_amount += amt;
        }

        if let Some(priority_debt) = ordered.iter_mut().find(|d| d.balance > 0.0) {
            if extra_amount > 0.0 {
                let amount = extra_amount.min(priority_debt.balance);
                priority_debt.balance -= amount;
                month_principal += amount;
            }
        }

        schedule.push(serde_json::json!({
            "month": months,
            "payment": round2(month_principal + month_interest),
            "interest": round2(month_interest),
            "principal": round2(month_principal),
            "balance": round2(ordered.iter().map(|d| d.balance).sum()),
        }));
    }

    AvalancheResult {
        months,
        total_interest: round2(total_interest),
        schedule,
    }
}

/// Option<f64> passthrough (for nullable float fields).
pub fn nf(v: Option<f64>) -> Option<f64> {
    v
}

/// Alias for num (coerce to number, null/undefined -> 0).
pub fn n(v: Option<f64>) -> f64 {
    num(v)
}

/// Compute idempotency key hash: SHA256 hex of "user:method:path:key".
/// Includes user id so the same method:path key is unique per user.
pub fn idempotency_key_hash(user_id: &str, method: &str, path: &str, key: &str) -> String {
    let input = format!("{}:{}:{}:{}", user_id, method, path, key);
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

/// Round to 4 decimal places.
pub fn round4(n: f64) -> f64 {
    (n * 10000.0).round() / 10000.0
}

/// Parse JSON metadata from string (Rails JSON column, D1 stores TEXT).
pub fn parse_metadata(raw: Option<&str>) -> Option<serde_json::Value> {
    raw.and_then(|s| serde_json::from_str(s).ok())
}
/// A JSON number for an update column; bad input is a 400, never a panic.
pub fn require_num(v: &serde_json::Value, key: &str) -> crate::error::AppResult<String> {
    v.as_f64()
        .map(|n| n.to_string())
        .ok_or_else(|| crate::error::AppError::BadRequest(format!("{key} must be a number")))
}

/// A JSON string for an update column.
pub fn require_str(v: &serde_json::Value, key: &str) -> crate::error::AppResult<String> {
    v.as_str()
        .map(str::to_string)
        .ok_or_else(|| crate::error::AppError::BadRequest(format!("{key} must be a string")))
}

#[cfg(test)]
mod update_value_tests {
    use super::*;

    #[test]
    fn wrong_types_are_errors_not_panics() {
        assert!(require_num(&serde_json::json!("12"), "amount").is_err());
        assert!(require_str(&serde_json::json!(12), "name").is_err());
        assert_eq!(require_num(&serde_json::json!(12.5), "amount").unwrap(), "12.5");
    }
}
