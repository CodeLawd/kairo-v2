//! Reading the documents' JSON: anything missing reads as null or empty.

use serde_json::Value;

/// The value at a dotted path.
pub fn at<'a>(value: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(value, |value, key| &value[key])
}

pub fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

pub fn num(value: &Value) -> Option<f64> {
    value.as_f64()
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// The words of a slide element, from its RTF bytes.
pub fn words(element: &Value) -> String {
    let rtf: Vec<u8> = list(&element["text"]["rtf_data"])
        .iter()
        .filter_map(|b| u8::try_from(b.as_u64()?).ok())
        .collect();
    let plain = kairo_domain::lyrics::rtf::rtf_to_plain_text(&String::from_utf8_lossy(&rtf));
    plain.trim().to_owned()
}
