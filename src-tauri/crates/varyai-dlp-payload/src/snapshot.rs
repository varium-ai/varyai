use serde_json::Value;

pub fn same_snapshot(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| same_snapshot(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|((lk, lv), (rk, rv))| lk == rk && same_snapshot(lv, rv))
        }
        (Value::Number(left), Value::Number(right)) if left.is_f64() && right.is_f64() => {
            match (left.as_f64(), right.as_f64()) {
                (Some(left), Some(right)) => left.to_bits() == right.to_bits(),
                _ => false,
            }
        }
        _ => left == right,
    }
}
