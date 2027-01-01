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

/// The words of a slide element, from its RTF: bytes in ProPresenter 22's
/// database, text from the older files.
pub fn words(element: &Value) -> String {
    let data = &element["text"]["rtf_data"];
    let bytes: Vec<u8> = list(data)
        .iter()
        .filter_map(|b| u8::try_from(b.as_u64()?).ok())
        .collect();
    let rtf = match data {
        Value::String(rtf) => rtf.into(),
        _ => String::from_utf8_lossy(&bytes),
    };
    let plain = kairo_domain::lyrics::rtf::rtf_to_plain_text(&rtf);
    plain.trim().to_owned()
}
