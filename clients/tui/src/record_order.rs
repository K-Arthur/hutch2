use serde_json::Value;

fn record_seq(record: &Value) -> Option<u64> {
    record.get("run_seq").and_then(Value::as_u64)
}

/// Inserts a record in run_seq order when absent. Returns false for a duplicate.
pub(crate) fn insert_unique_record(records: &mut Vec<Value>, value: Value) -> bool {
    let Some(seq) = record_seq(&value) else {
        records.push(value);
        return true;
    };
    if let Some(last) = records.last().and_then(record_seq) {
        if seq > last {
            records.push(value);
            return true;
        }
        if seq == last {
            return false;
        }
    } else if records.is_empty() {
        records.push(value);
        return true;
    }
    match records.binary_search_by_key(&seq, |item| record_seq(item).unwrap_or(0)) {
        Ok(_) => false,
        Err(position) => {
            records.insert(position, value);
            true
        }
    }
}

/// Replaces the record with the same run_seq or inserts it in run_seq order.
pub(crate) fn upsert_record(records: &mut Vec<Value>, value: Value) {
    let Some(seq) = record_seq(&value) else {
        return;
    };
    if let Some(last) = records.last().and_then(record_seq) {
        if seq > last {
            records.push(value);
            return;
        }
        if seq == last {
            let index = records.len() - 1;
            records[index] = value;
            return;
        }
    } else if records.is_empty() {
        records.push(value);
        return;
    }
    match records.binary_search_by_key(&seq, |item| record_seq(item).unwrap_or(0)) {
        Ok(index) => records[index] = value,
        Err(position) => records.insert(position, value),
    }
}
