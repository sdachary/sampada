//! Utility functions ported from worker/src/api/util.ts

use chrono::Datelike;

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