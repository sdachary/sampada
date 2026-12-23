//! RecurringDetection routes — index, detect, update_suggestion.
//! Ported from worker/src/api/recurring_detection.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{now_iso, feature_flag_enabled, CURRENCY_CODES};
use crate::config::Config;
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::{HashMap, HashSet};
use chrono::{Datelike, NaiveDate};

const RESULT_VERSION: &str = "v1";
const MIN_OCCURRENCES: usize = 3;
const MAX_TRANSACTIONS: usize = 50_000;
const LOOKBACK_MONTHS: i64 = 12;
const MIN_CONFIDENCE: f64 = 0.6;
const MAX_CV: f64 = 0.2;
const OUTLIER_TOLERANCE: f64 = 0.25;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Suggestion {
    pub merchant_norm: String,
    pub name: String,
    pub amount_avg: f64,
    pub amount_sd: f64,
    pub frequency: String,
    pub next_due_date: String,
    pub example_tx_ids: Vec<String>,
    pub confidence: f64,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

#[derive(sqlx::FromRow)]
struct DetectionRow {
    id: String,
    user_id: String,
    suggestions: Option<String>,
    result_version: String,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow)]
struct DetTx {
    id: String,
    merchant: Option<String>,
    description: Option<String>,
    amount: Option<f64>,
    transaction_date: String,
    recurring_expense_id: Option<String>,
}

#[derive(Deserialize)]
struct DetectBody {
    force: Option<bool>,
}

#[derive(Deserialize)]
struct UpdateSuggestionBody {
    recurring_detection: Option<serde_json::Value>,
    status: Option<String>,
    name: Option<String>,
    amount: Option<f64>,
    frequency: Option<String>,
    next_due_date: Option<String>,
    category: Option<String>,
}

const FREQUENCY_BANDS: &[(&str, (i64, i64, i64))] = &[
    ("daily", (0, 2, 1)),
    ("weekly", (5, 9, 7)),
    ("monthly", (28, 32, 30)),
    ("quarterly", (88, 95, 91)),
    ("yearly", (355, 375, 365)),
];

fn normalize_merchant(raw: Option<&str>) -> String {
    let text = raw.unwrap_or("").to_lowercase().trim().to_string();
    let text = if text.starts_with("upi/") {
        let parts: Vec<&str> = text.split('/').collect();
        if parts.len() >= 3 { parts[2].to_string() } else { text }
    } else { text };
    let text = regex::Regex::new(r"x{2,}\d+").unwrap().replace_all(&text, "x").to_string();
    let text = regex::Regex::new(r"\d+").unwrap().replace_all(&text, " ").to_string();
    let text = regex::Regex::new(r"[^a-z\s]").unwrap().replace_all(&text, " ").to_string();
    text.split_whitespace().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

fn median(values: &[f64]) -> f64 {
    if values.is_empty() { return 0.0; }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    }
}

fn std_dev(values: &[f64]) -> f64 {
    if values.is_empty() { return 0.0; }
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / values.len() as f64;
    variance.sqrt()
}

fn frequency_fit(gap: f64, band: (i64, i64, i64)) -> f64 {
    let (min, max, nominal) = band;
    let half = (nominal - min).max(max - nominal) as f64;
    if half == 0.0 { return 1.0; }
    (1.0 - (gap - nominal as f64).abs() / half * 0.5).max(0.5).min(1.0)
}

fn add_days(iso: &str, days: i64) -> String {
    NaiveDate::parse_from_str(iso, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.checked_add_signed(chrono::Duration::days(days)))
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| iso.to_string())
}

fn days_between(a: &str, b: &str) -> i64 {
    let a_date = NaiveDate::parse_from_str(a, "%Y-%m-%d").unwrap_or_else(|_| chrono::Utc::now().date_naive());
    let b_date = NaiveDate::parse_from_str(b, "%Y-%m-%d").unwrap_or_else(|_| chrono::Utc::now().date_naive());
    (b_date - a_date).num_days()
}

async fn compute_suggestions(
    db: &crate::db::DbPool,
    user_id: &str,
) -> Result<Vec<Suggestion>, String> {
    let cutoff = chrono::Utc::now()
        .checked_sub_signed(chrono::Duration::days(LOOKBACK_MONTHS * 30))
        .unwrap_or_else(|| chrono::Utc::now())
        .date_naive();
    let cutoff_iso = cutoff.format("%Y-%m-%d").to_string();

    let rows: Vec<DetTx> = query_as::<_, DetTx>(
        "SELECT id, merchant, description, amount, transaction_date, recurring_expense_id
         FROM transactions WHERE user_id = ? AND transaction_type = 'expense' AND transaction_date >= ?"
    )
    .bind(user_id)
    .bind(&cutoff_iso)
    .fetch_all(db)
    .await
    .map_err(|e| e.to_string())?;

    if rows.len() > MAX_TRANSACTIONS {
        return Err("sync_limit".to_string());
    }

    let mut groups: HashMap<String, Vec<DetTx>> = HashMap::new();
    for t in rows {
        let key = normalize_merchant(t.merchant.as_deref().or(t.description.as_deref()));
        if key.is_empty() { continue; }
        groups.entry(key).or_default().push(t);
    }

    let mut suggestions = Vec::new();

    for (merchant_norm, group) in groups {
        if group.len() < MIN_OCCURRENCES { continue; }
        if group.iter().any(|t| t.recurring_expense_id.is_some()) { continue; }

        let mut gaps = Vec::new();
        for i in 1..group.len() {
            gaps.push(days_between(&group[i-1].transaction_date, &group[i].transaction_date) as f64);
        }
        let median_gap = median(&gaps);

        let band = FREQUENCY_BANDS.iter().find(|(_, (min, max, _))| median_gap >= *min as f64 && median_gap <= *max as f64);
        let Some((frequency, band)) = band else { continue; };

        let amounts: Vec<f64> = group.iter().map(|t| t.amount.unwrap_or(0.0)).collect();
        let median_amount = median(&amounts);
        let kept: Vec<f64> = amounts.into_iter()
            .filter(|a| (a - median_amount).abs() <= OUTLIER_TOLERANCE * median_amount)
            .collect();
        if kept.len() < MIN_OCCURRENCES { continue; }

        let mean = kept.iter().sum::<f64>() / kept.len() as f64;
        let sd = std_dev(&kept);
        let cv = if mean == 0.0 { 1.0 } else { sd / mean };
        if cv > MAX_CV { continue; }

        let fit = frequency_fit(median_gap, *band);
        let amount_score = (1.0 - cv).max(0.0);
        let regularity = if median_gap == 0.0 { 0.0 } else { (1.0 - std_dev(&gaps.iter().map(|&x| x as f64).collect::<Vec<_>>().as_slice()) / median_gap).max(0.0) };
        let confidence = ((0.4 * fit + 0.3 * amount_score + 0.3 * regularity) * 1000.0).round() / 1000.0;
        if confidence < MIN_CONFIDENCE { continue; }

        let last = &group[group.len() - 1];
        let next_due_date = add_days(&last.transaction_date, median_gap.round() as i64);

        let mut counts: HashMap<String, usize> = HashMap::new();
        for t in &group {
            let m = t.merchant.as_ref().map(|s| s.trim()).unwrap_or("");
            if !m.is_empty() {
                *counts.entry(m.to_string()).or_default() += 1;
            }
        }
        let raw_name = if !counts.is_empty() {
            counts.into_iter().max_by_key(|(_, v)| *v).map(|(k, _)| k).unwrap_or(merchant_norm.clone())
        } else {
            merchant_norm.clone()
        };
        let name = raw_name.split_whitespace()
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");

        suggestions.push(Suggestion {
            merchant_norm,
            name,
            amount_avg: (mean * 100.0).round() / 100.0,
            amount_sd: (sd * 100.0).round() / 100.0,
            frequency: frequency.to_string(),
            next_due_date,
            example_tx_ids: group.iter().map(|t| t.id.clone()).collect(),
            confidence,
            status: "pending".to_string(),
            category: None,
        });
    }

    suggestions.sort_by(|a, b| b.confidence.partial_cmp(&a.confidence).unwrap());
    Ok(suggestions)
}

fn parse_suggestions(raw: Option<&str>) -> Vec<Suggestion> {
    raw.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
}

pub async fn recurring_detection_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let detection: Option<DetectionRow> = query_as::<_, DetectionRow>(
        "SELECT * FROM recurring_detections WHERE user_id = ? AND result_version = ? LIMIT 1"
    )
    .bind(user_id)
    .bind(RESULT_VERSION)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(detection) = detection else {
        return Ok(Response::from_json(&serde_json::json!({
            "suggestions": [],
            "detection": null
        }))?);
    };

    let suggestions = parse_suggestions(detection.suggestions.as_deref());
    Ok(Response::from_json(&serde_json::json!({
        "suggestions": suggestions,
        "detection": {
            "id": detection.id,
            "result_version": detection.result_version,
            "updated_at": detection.updated_at,
        }
    }))?)
}

pub async fn recurring_detection_detect(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;
    let db = &ctx.data.db;

    // Check feature flag
    if !feature_flag_enabled(db, "recurring_detection", user_id).await {
        return Err(AppError::ValidationFailed(vec!["Recurring detection is not enabled".into()]));
    }

    let body: DetectBody = req.json().await?;
    let force = body.force.unwrap_or(false);

    let detection: Option<DetectionRow> = query_as::<_, DetectionRow>(
        "SELECT * FROM recurring_detections WHERE user_id = ? AND result_version = ? LIMIT 1"
    )
    .bind(user_id)
    .bind(RESULT_VERSION)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let existing = detection.as_ref().map(|d| parse_suggestions(d.suggestions.as_deref())).unwrap_or_default();
    let pending = existing.iter().any(|s| s.status == "pending");
    if detection.is_some() && pending && !force {
        return Err(AppError::ValidationFailed(
            vec!["Suggestions are still pending review".into()]
        ));
    }

    let suggestions = compute_suggestions(db, user_id).await.map_err(|e| {
        if e == "sync_limit" {
            AppError::ValidationFailed(vec!["Too many transactions to scan synchronously".into()])
        } else {
            AppError::Internal(e)
        }
    })?;

    let now = now_iso();
    if let Some(detection) = detection {
        query(
            "UPDATE recurring_detections SET suggestions = ?, updated_at = ? WHERE id = ?"
        )
        .bind(serde_json::to_string(&suggestions).map_err(AppError::Serialization)?)
        .bind(&now)
        .bind(&detection.id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    } else {
        let id = random_uuid();
        query(
            "INSERT INTO recurring_detections (id, user_id, suggestions, result_version, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)"
        )
        .bind(&id)
        .bind(user_id)
        .bind(serde_json::to_string(&suggestions).map_err(AppError::Serialization)?)
        .bind(RESULT_VERSION)
        .bind(&now)
        .bind(&now)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    }

    Ok(Response::from_json(&serde_json::json!({ "suggestions": suggestions }))?)
}

pub async fn recurring_detection_update_suggestion(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let idx_str = req.path().split('/').nth(5).unwrap_or("").to_string();
    let idx = idx_str.parse::<usize>().map_err(|_| AppError::ValidationFailed(vec!["Invalid index".into()]))?;

    let detection: Option<DetectionRow> = query_as::<_, DetectionRow>(
        "SELECT * FROM recurring_detections WHERE user_id = ? AND result_version = ? LIMIT 1"
    )
    .bind(user_id)
    .bind(RESULT_VERSION)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(detection) = detection else {
        return Err(AppError::NotFound("No detection found".into()));
    };

    let mut suggestions = parse_suggestions(detection.suggestions.as_deref());
    if idx >= suggestions.len() {
        return Err(AppError::NotFound("Suggestion not found".into()));
    }

    let suggestion = &suggestions[idx];
    if suggestion.status != "pending" {
        return Err(AppError::ValidationFailed(vec!["Suggestion already reviewed".into()]));
    }

    let body: serde_json::Value = req.json().await?;
    let source = body.get("recurring_detection").unwrap_or(&body);
    let requested = source.get("status").and_then(|v| v.as_str()).unwrap_or("");

    if !["accepted", "rejected", "edited"].contains(&requested) {
        return Err(AppError::ValidationFailed(vec!["Unsupported status".into()]));
    }

    let mut updated = suggestion.clone();

    if requested == "edited" {
        if let Some(v) = source.get("name").and_then(|v| v.as_str()) { updated.name = v.to_string(); }
        if let Some(v) = source.get("amount").and_then(|v| v.as_f64()) { updated.amount_avg = v; }
        if let Some(v) = source.get("frequency").and_then(|v| v.as_str()) { updated.frequency = v.to_string(); }
        if let Some(v) = source.get("next_due_date").and_then(|v| v.as_str()) { updated.next_due_date = v.to_string(); }
        if let Some(v) = source.get("category").and_then(|v| v.as_str()) { updated.category = Some(v.to_string()); }
    }
    updated.status = if requested == "rejected" { "rejected".to_string() } else { "accepted".to_string() };

    let mut recurring_expense_response = None;

    if updated.status == "accepted" {
        let expense_id = random_uuid();
        let now = now_iso();

        let result = query(
            "INSERT INTO recurring_expenses (id, user_id, name, amount, frequency, next_due_date, category, auto_debit, active, currency_code, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
        )
        .bind(&expense_id)
        .bind(user_id)
        .bind(&updated.name)
        .bind(updated.amount_avg)
        .bind(&updated.frequency)
        .bind(&updated.next_due_date)
        .bind(updated.category.as_deref().filter(|s| !s.is_empty()))
        .bind(0)
        .bind(1)
        .bind("INR")
        .bind(&now)
        .bind(&now)
        .execute(db)
        .await;

        if result.is_err() {
            return Err(AppError::ValidationFailed(vec!["Could not create the recurring expense from this suggestion".into()]));
        }

        let ids = &updated.example_tx_ids;
        if !ids.is_empty() {
            let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
            let sql = format!(
                "UPDATE transactions SET recurring_expense_id = ?, recurring = 1, recurring_frequency = ?, updated_at = ?
                 WHERE id IN ({})",
                placeholders
            );
            let mut q = query(&sql)
                .bind(&expense_id)
                .bind(&updated.frequency)
                .bind(&now);
            for id in ids {
                q = q.bind(id);
            }
            q.execute(db).await.map_err(AppError::Database)?;
        }

        recurring_expense_response = Some(serde_json::json!({
            "id": expense_id,
            "name": updated.name,
            "amount": updated.amount_avg,
            "frequency": updated.frequency,
            "next_due_date": updated.next_due_date,
        }));
    }

    suggestions[idx] = updated;

    query(
        "UPDATE recurring_detections SET suggestions = ?, updated_at = ? WHERE id = ?"
    )
    .bind(serde_json::to_string(&suggestions).map_err(AppError::Serialization)?)
    .bind(&now_iso())
    .bind(&detection.id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let mut response = serde_json::json!({
        "suggestion": suggestions[idx],
    });
    if let Some(re) = recurring_expense_response {
        response["recurring_expense"] = re;
    }

    Ok(Response::from_json(&response)?)
}