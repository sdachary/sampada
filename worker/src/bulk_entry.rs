//! Pure validation and idempotency logic for bulk transaction creation.
//!
//! Kept free of D1 bindings so the rules can be unit-tested on native targets;
//! the handler in `routes::transactions` wires it to D1 batch writes.

use std::collections::{HashMap, HashSet};
use serde::{Deserialize, Serialize};
use crate::util::{parse_csv_line, CURRENCY_CODES};

pub const BULK_CREATE_PATH: &str = "/api/v1/transactions/bulk_create";

#[derive(Debug, Clone, Serialize)]
pub struct BulkError {
    pub row: i64,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BulkDuplicate {
    pub row: i64,
    pub reason: String,
    pub existing_id: Option<String>,
    pub allowed: bool,
}

/// A validated CSV row ready to be inserted into D1.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedRow {
    pub description: String,
    pub amount: f64,
    pub transaction_type: String,
    pub transaction_date: String,
    pub currency_code: String,
    pub budget_category_id: Option<String>,
    pub merchant: Option<String>,
    pub notes: Option<String>,
    pub recurring: bool,
}

#[derive(Debug, Default)]
pub struct BulkValidation {
    pub inserts: Vec<PreparedRow>,
    pub errors: Vec<BulkError>,
    pub duplicates: Vec<BulkDuplicate>,
    pub preview: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdempotencyRecord {
    pub status: String,
    pub response_json: String,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Debug, PartialEq)]
pub enum IdempotencyDecision {
    Proceed,
    Replay(String),
    InProgress,
}

/// A row's identity for duplicate detection: (date, paise, normalised description).
/// Paise avoids float hashing ambiguity for identical money values.
fn dup_key(date: &str, amount: f64, description: &str) -> (String, i64, String) {
    (
        date.to_string(),
        (amount * 100.0).round() as i64,
        description.trim().to_lowercase(),
    )
}

pub fn idempotency_decision(existing: Option<&IdempotencyRecord>) -> IdempotencyDecision {
    match existing {
        None => IdempotencyDecision::Proceed,
        Some(record) if record.status == "done" => {
            IdempotencyDecision::Replay(record.response_json.clone())
        }
        Some(_) => IdempotencyDecision::InProgress,
    }
}

/// Validate a full CSV payload before any write happens.
///
/// `existing` maps `(date, paise, description)` to an existing transaction id
/// for the current user, so likely duplicates can be flagged before saving.
pub fn validate_bulk_csv(
    csv_text: &str,
    cat_map: &HashMap<String, String>,
    existing: &HashMap<(String, i64, String), String>,
    allow_duplicates: &HashSet<i64>,
    dry_run: bool,
) -> BulkValidation {
    let mut out = BulkValidation::default();
    let lines: Vec<&str> = csv_text.split('\n').collect();
    if lines.is_empty() {
        out.errors.push(BulkError { row: 1, error: "csv required".into() });
        return out;
    }

    let headers = parse_csv_line(lines[0]);
    let col = |name: &str| headers.iter().position(|h| h == name);
    let mut seen: HashSet<(String, i64, String)> = HashSet::new();
    let mut data_idx = 0;

    for line in lines.iter().skip(1) {
        if line.trim().is_empty() { continue; }
        let row = data_idx;
        data_idx += 1;
        let cells = parse_csv_line(line);
        let get_cell = |name: &str| col(name).and_then(|c| cells.get(c)).map(|s| s.trim());

        let result: Result<PreparedRow, String> = (|| {
            let date_cell = get_cell("date").ok_or("no date information")?;
            let date = chrono::NaiveDate::parse_from_str(date_cell, "%Y-%m-%d")
                .or_else(|_| date_cell.parse::<chrono::DateTime<chrono::Utc>>().map(|t| t.date_naive()))
                .map_err(|_| "invalid date")?
                .format("%Y-%m-%d")
                .to_string();

            let desc = get_cell("description")
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("Imported {}", row + 1));

            let amount = get_cell("amount")
                .ok_or("can't convert nil into BigDecimal")?
                .parse::<f64>()
                .map_err(|_| "invalid amount")?;
            if !amount.is_finite() || amount == 0.0 {
                return Err("Amount must be other than 0".into());
            }

            // Reject unknown types instead of silently coercing them to `income`.
            let type_cell = get_cell("type").unwrap_or("expense").to_lowercase();
            if type_cell != "income" && type_cell != "expense" {
                return Err(format!("unknown transaction type: {}", type_cell));
            }

            // Report unknown categories instead of silently dropping them.
            let cat_cell = get_cell("category").unwrap_or("");
            let cat_id = if cat_cell.is_empty() {
                None
            } else {
                Some(
                    cat_map
                        .get(&cat_cell.to_lowercase())
                        .cloned()
                        .ok_or_else(|| format!("unknown category: {}", cat_cell))?,
                )
            };

            let currency = get_cell("currency").unwrap_or("INR").to_string();
            if !CURRENCY_CODES.contains(&currency.as_str()) {
                return Err("Currency code is not included in the list".into());
            }

            let key = dup_key(&date, amount, &desc);
            let existing_id = existing.get(&key).cloned();
            let is_in_batch_dup = !seen.insert(key);
            if existing_id.is_some() || is_in_batch_dup {
                let reason = match &existing_id {
                    Some(id) => format!(
                        "likely duplicate of existing transaction {} (date, amount, description)",
                        id
                    ),
                    None => "likely duplicate of another row in this batch (date, amount, description)".into(),
                };
                let csv_row = row + 2;
                let allowed = allow_duplicates.contains(&csv_row);
                out.duplicates.push(BulkDuplicate {
                    row: csv_row,
                    reason: reason.clone(),
                    existing_id,
                    allowed,
                });
                if !allowed {
                    return Err(reason);
                }
            }

            let recurring = get_cell("recurring")
                .map(|s| ["true", "yes", "1"].contains(&s.to_lowercase().as_str()))
                .unwrap_or(false);

            Ok(PreparedRow {
                description: desc,
                amount,
                transaction_type: type_cell,
                transaction_date: date,
                currency_code: currency,
                budget_category_id: cat_id,
                merchant: get_cell("merchant").map(|s| s.to_string()),
                notes: get_cell("notes").map(|s| s.to_string()),
                recurring,
            })
        })();

        match result {
            Ok(prepared) => {
                if dry_run {
                    out.preview.push(serde_json::json!({
                        "row": row + 2,
                        "date": prepared.transaction_date,
                        "description": prepared.description,
                        "amount": prepared.amount,
                        "type": prepared.transaction_type,
                        "category": get_cell("category").unwrap_or(""),
                        "currency": prepared.currency_code,
                        "recurring": prepared.recurring,
                    }));
                } else {
                    // Record duplicates separately as well as an error so the UI can flag them.
                    out.inserts.push(prepared);
                }
            }
            Err(error) => {
                out.errors.push(BulkError { row: row + 2, error });
            }
        }
    }

    out
}

/// Record of a simulated batch call used by unit tests to assert that
/// replaying the same idempotency key adds no rows.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::idempotency_key_hash;

    fn cat_map() -> HashMap<String, String> {
        HashMap::from([("rent".into(), "cat-rent".into())])
    }

    fn now() -> String { "2026-01-01T00:00:00Z".into() }

    fn expires() -> String { "2026-01-02T00:00:00Z".into() }

    /// Mirrors the handler's idempotency + insert flow against an in-memory store.
    fn send_batch(
        rows: &mut Vec<PreparedRow>,
        idempotency: &mut HashMap<String, IdempotencyRecord>,
        key_hash: &str,
        csv: &str,
        existing: &HashMap<(String, i64, String), String>,
    ) -> serde_json::Value {
        let stored = idempotency.get(key_hash).cloned();
        if let IdempotencyDecision::Replay(json) = idempotency_decision(stored.as_ref()) {
            return serde_json::from_str(&json).unwrap();
        }
        assert_eq!(idempotency_decision(stored.as_ref()), IdempotencyDecision::Proceed);

        let v = validate_bulk_csv(csv, &cat_map(), existing, &HashSet::new(), false);
        let response = serde_json::json!({
            "imported": v.inserts.len(),
            "errors": v.errors,
            "duplicates": v.duplicates,
        });
        // D1 batch: inserts and the idempotency marker commit atomically.
        rows.extend(v.inserts);
        idempotency.insert(key_hash.to_string(), IdempotencyRecord {
            status: "done".into(),
            response_json: response.to_string(),
            created_at: now(),
            expires_at: expires(),
        });
        response
    }

    #[test]
    fn sending_the_same_batch_twice_adds_no_rows() {
        let csv = "date,description,amount,type,category\n2026-01-05,Rent,12500,expense,Rent";
        let mut rows = Vec::new();
        let mut idem = HashMap::new();
        let existing = HashMap::new();
        let key = idempotency_key_hash("user-1", "POST", BULK_CREATE_PATH, "batch-1");

        let first = send_batch(&mut rows, &mut idem, &key, csv, &existing);
        assert_eq!(rows.len(), 1);
        assert_eq!(first["imported"], 1);

        let second = send_batch(&mut rows, &mut idem, &key, csv, &existing);
        assert_eq!(rows.len(), 1, "replay must not add rows");
        assert_eq!(second, first, "replay returns the original response");
    }

    #[test]
    fn unknown_type_is_rejected_not_saved_as_income() {
        let csv = "date,description,amount,type,category\n2026-01-05,Tea,50,transfer,Rent";
        let v = validate_bulk_csv(csv, &cat_map(), &HashMap::new(), &HashSet::new(), false);
        assert!(v.inserts.is_empty());
        assert!(v.errors.iter().any(|e| e.error.contains("unknown transaction type: transfer")));
    }

    #[test]
    fn unknown_category_is_reported_not_dropped_silently() {
        let csv = "date,description,amount,type,category\n2026-01-05,Tea,50,expense,Mystery";
        let v = validate_bulk_csv(csv, &cat_map(), &HashMap::new(), &HashSet::new(), false);
        assert!(v.inserts.is_empty());
        assert!(v.errors.iter().any(|e| e.error.contains("unknown category: Mystery")));

        let known = "date,description,amount,type,category\n2026-01-05,Tea,50,expense,Rent";
        let v = validate_bulk_csv(known, &cat_map(), &HashMap::new(), &HashSet::new(), false);
        assert_eq!(v.inserts.len(), 1);
        assert_eq!(v.inserts[0].budget_category_id.as_deref(), Some("cat-rent"));
    }

    #[test]
    fn likely_duplicates_are_flagged_before_saving() {
        let mut existing = HashMap::new();
        existing.insert(
            ("2026-01-04".into(), 9000, "groceries".into()),
            "txn-existing".into(),
        );
        let csv = "date,description,amount,type,category\n\
                   2026-01-05,Rent,12500,expense,\n\
                   2026-01-05,Rent,12500,expense,\n\
                   2026-01-04,Groceries,90,expense,\n\
                   2026-01-06,Coffee,120,expense,";
        let v = validate_bulk_csv(csv, &cat_map(), &existing, &HashSet::new(), true);
        assert_eq!(v.duplicates.len(), 2, "both the in-batch and DB duplicates are flagged");
        assert_eq!(v.preview.len(), 2, "only the two unique rows are previewed");
        assert!(v.errors.iter().all(|e| e.error.contains("likely duplicate")));
    }

    #[test]
    fn duplicate_can_be_saved_on_purpose_only_with_save_anyway() {
        let csv = "date,description,amount,type,category\n\
                   2026-01-05,Tea,20,expense,\n\
                   2026-01-05,Tea,20,expense,";
        // Rows without the explicit choice stay rejected.
        let rejected = validate_bulk_csv(csv, &cat_map(), &HashMap::new(), &HashSet::new(), false);
        assert_eq!(rejected.inserts.len(), 1);
        assert_eq!(rejected.errors.len(), 1);
        assert!(rejected.errors[0].error.contains("likely duplicate"));
        assert_eq!(rejected.duplicates.len(), 1);
        assert!(!rejected.duplicates[0].allowed);

        // Row 3 flagged with "Save anyway" is saved.
        let allowed = validate_bulk_csv(
            csv,
            &cat_map(),
            &HashMap::new(),
            &HashSet::from([3]),
            false,
        );
        assert_eq!(allowed.inserts.len(), 2);
        assert!(allowed.errors.is_empty());
        assert_eq!(allowed.duplicates.len(), 1);
        assert!(allowed.duplicates[0].allowed);
    }

    #[test]
    fn pending_idempotency_record_blocks_concurrent_retry() {
        let pending = IdempotencyRecord {
            status: "pending".into(),
            response_json: String::new(),
            created_at: now(),
            expires_at: expires(),
        };
        assert_eq!(idempotency_decision(Some(&pending)), IdempotencyDecision::InProgress);
    }
}
