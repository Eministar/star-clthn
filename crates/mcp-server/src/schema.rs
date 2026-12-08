//! Minimal JSON Schema subset used by the tool definitions, and a validator
//! for incoming tool arguments (types, required, enums, ranges, nested
//! objects/arrays). Every tool schema is checked by a test against this subset.

use serde_json::{json, Map, Value};

pub fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

pub fn s(desc: &str) -> Value {
    json!({ "type": "string", "description": desc })
}
pub fn int(desc: &str, min: i64, max: i64) -> Value {
    json!({ "type": "integer", "description": desc, "minimum": min, "maximum": max })
}
pub fn bool_(desc: &str) -> Value {
    json!({ "type": "boolean", "description": desc })
}
pub fn en(desc: &str, values: &[&str]) -> Value {
    json!({ "type": "string", "description": desc, "enum": values })
}
pub fn arr(desc: &str, items: Value, max: usize) -> Value {
    json!({ "type": "array", "description": desc, "items": items, "maxItems": max })
}

const KEYS: &[&str] = &[
    "type",
    "description",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "enum",
    "minimum",
    "maximum",
    "maxItems",
    "minItems",
    "oneOf",
    "default",
    "title",
];

/// Check that a schema only uses the supported subset and is self-consistent.
pub fn check_schema(v: &Value, path: &str) -> Result<(), String> {
    let o = v
        .as_object()
        .ok_or_else(|| format!("{path}: schema is not an object"))?;
    for k in o.keys() {
        if !KEYS.contains(&k.as_str()) {
            return Err(format!("{path}: unsupported keyword {k}"));
        }
    }
    if let Some(one) = o.get("oneOf") {
        for (i, s) in one
            .as_array()
            .ok_or(format!("{path}: oneOf"))?
            .iter()
            .enumerate()
        {
            check_schema(s, &format!("{path}.oneOf[{i}]"))?;
        }
        return Ok(());
    }
    let t = o
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{path}: missing type"))?;
    match t {
        "object" => {
            let props = o
                .get("properties")
                .and_then(Value::as_object)
                .ok_or_else(|| format!("{path}: object without properties"))?;
            for (k, p) in props {
                check_schema(p, &format!("{path}.{k}"))?;
                if p.get("description")
                    .and_then(Value::as_str)
                    .map(str::is_empty)
                    .unwrap_or(true)
                    && path.matches('.').count() < 1
                {
                    return Err(format!("{path}.{k}: missing description"));
                }
            }
            if let Some(req) = o.get("required") {
                for r in req.as_array().ok_or(format!("{path}: required"))? {
                    let r = r.as_str().ok_or(format!("{path}: required entry"))?;
                    if !props.contains_key(r) {
                        return Err(format!("{path}: required {r} not in properties"));
                    }
                }
            }
        }
        "array" => check_schema(
            o.get("items")
                .ok_or_else(|| format!("{path}: array without items"))?,
            &format!("{path}[]"),
        )?,
        "string" | "integer" | "number" | "boolean" => {}
        other => return Err(format!("{path}: unsupported type {other}")),
    }
    Ok(())
}

/// Validate `v` against `schema`. Returns a readable error (German).
pub fn validate(schema: &Value, v: &Value, path: &str) -> Result<(), String> {
    if let Some(one) = schema.get("oneOf").and_then(Value::as_array) {
        if one.iter().any(|s| validate(s, v, path).is_ok()) {
            return Ok(());
        }
        return Err(format!("{path}: passt zu keiner der erlaubten Formen"));
    }
    let name = if path.is_empty() { "Argumente" } else { path };
    match schema.get("type").and_then(Value::as_str).unwrap_or("") {
        "object" => {
            let o = v
                .as_object()
                .ok_or_else(|| format!("{name}: Objekt erwartet"))?;
            let props = schema
                .get("properties")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for r in schema
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if o.get(r).map(Value::is_null).unwrap_or(true) {
                    return Err(format!(
                        "Pflichtfeld {}{r} fehlt",
                        if path.is_empty() {
                            String::new()
                        } else {
                            format!("{path}.")
                        }
                    ));
                }
            }
            for (k, val) in o {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                match props.get(k) {
                    Some(s) => {
                        if !val.is_null() {
                            validate(s, val, &p)?
                        }
                    }
                    None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => {
                        return Err(format!(
                            "Unbekanntes Feld {p} (erlaubt: {})",
                            props.keys().cloned().collect::<Vec<_>>().join(", ")
                        ))
                    }
                    None => {}
                }
            }
        }
        "array" => {
            let a = v
                .as_array()
                .ok_or_else(|| format!("{name}: Liste erwartet"))?;
            if let Some(max) = schema.get("maxItems").and_then(Value::as_u64) {
                if a.len() as u64 > max {
                    return Err(format!("{name}: höchstens {max} Einträge"));
                }
            }
            if let Some(min) = schema.get("minItems").and_then(Value::as_u64) {
                if (a.len() as u64) < min {
                    return Err(format!("{name}: mindestens {min} Einträge"));
                }
            }
            if let Some(items) = schema.get("items") {
                for (i, x) in a.iter().enumerate() {
                    validate(items, x, &format!("{name}[{i}]"))?;
                }
            }
        }
        "string" => {
            let s = v.as_str().ok_or_else(|| format!("{name}: Text erwartet"))?;
            if let Some(e) = schema.get("enum").and_then(Value::as_array) {
                if !e.iter().any(|x| x.as_str() == Some(s)) {
                    let allowed: Vec<&str> = e.iter().filter_map(Value::as_str).collect();
                    return Err(format!(
                        "{name}: \"{s}\" ist nicht erlaubt (erlaubt: {})",
                        allowed.join(", ")
                    ));
                }
            }
        }
        "integer" => {
            let n = v
                .as_i64()
                .ok_or_else(|| format!("{name}: ganze Zahl erwartet"))?;
            if let Some(m) = schema.get("minimum").and_then(Value::as_i64) {
                if n < m {
                    return Err(format!("{name}: mindestens {m}"));
                }
            }
            if let Some(m) = schema.get("maximum").and_then(Value::as_i64) {
                if n > m {
                    return Err(format!("{name}: höchstens {m}"));
                }
            }
        }
        "number" => {
            v.as_f64().ok_or_else(|| format!("{name}: Zahl erwartet"))?;
        }
        "boolean" => {
            v.as_bool()
                .ok_or_else(|| format!("{name}: true oder false erwartet"))?;
        }
        _ => {}
    }
    Ok(())
}

/// Arguments as an object (missing = empty object).
pub fn args_obj(v: Option<&Value>) -> Value {
    match v {
        Some(Value::Object(_)) => v.unwrap().clone(),
        _ => Value::Object(Map::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates() {
        let sc = obj(
            json!({ "a": int("x", 1, 10), "b": en("y", &["p", "q"]), "c": arr("z", s("w"), 2) }),
            &["a"],
        );
        check_schema(&sc, "t").unwrap();
        assert!(validate(&sc, &json!({ "a": 3 }), "").is_ok());
        assert!(validate(&sc, &json!({}), "").is_err_and(|e| e.contains("Pflichtfeld a")));
        assert!(validate(&sc, &json!({ "a": 11 }), "").is_err());
        assert!(validate(&sc, &json!({ "a": "3" }), "").is_err());
        assert!(validate(&sc, &json!({ "a": 1, "b": "r" }), "").is_err());
        assert!(validate(&sc, &json!({ "a": 1, "c": ["1", "2", "3"] }), "").is_err());
        assert!(validate(&sc, &json!({ "a": 1, "zz": 1 }), "")
            .is_err_and(|e| e.contains("Unbekanntes Feld")));
        assert!(check_schema(
            &json!({ "type": "object", "properties": {}, "required": ["x"] }),
            "t"
        )
        .is_err());
    }
}
