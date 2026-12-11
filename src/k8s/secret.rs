//! The data of secrets, which is encoded as base64.

use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use k8s_openapi::ByteString;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// Where the API takes values that are not encoded.
const PLAIN: &str = "stringData";

/// Formats the decoded data of a secret, given the secret's JSON.
///
/// Multi-line values start on a line of their own and are not indented, so that certificates and
/// files can be copied as they are.
pub fn decode_secret(json: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Secret {
        #[serde(default)]
        data: Option<BTreeMap<String, ByteString>>,
    }

    let data = serde_json::from_str::<Secret>(json)?
        .data
        .unwrap_or_default();
    let entries: Vec<_> = data
        .into_iter()
        .map(|(key, ByteString(bytes))| match String::from_utf8(bytes) {
            Ok(value) if value.trim_end().contains('\n') => {
                format!("{key}:\n{}\n", value.trim_end())
            }
            Ok(value) => format!("{key}: {}", value.trim_end_matches('\n')),
            Err(error) => format!("{key}: <{} bytes of binary data>", error.as_bytes().len()),
        })
        .collect();
    Ok(entries.join("\n"))
}

/// Moves what can be read of the data of a secret to where it need not be encoded.
pub(super) fn reveal(secret: &Value) -> Value {
    let mut secret = secret.clone();
    let Some(object) = secret.as_object_mut() else {
        return secret;
    };
    let Some(Value::Object(data)) = object.get("data") else {
        return secret;
    };
    let (mut plain, mut encoded) = (Map::new(), Map::new());
    for (key, value) in data {
        match decode_text(value) {
            Some(text) => plain.insert(key.clone(), text.into()),
            None => encoded.insert(key.clone(), value.clone()),
        };
    }
    if plain.is_empty() {
        return secret;
    }
    let position = object.keys().position(|key| key == "data");
    if encoded.is_empty() {
        object.shift_remove("data");
    } else {
        object.insert("data".into(), encoded.into());
    }
    object.shift_insert(position.unwrap_or_default(), PLAIN.into(), plain.into());
    secret
}

/// Undoes [`reveal`], after the user has changed things.
pub(super) fn conceal(mut secret: Value) -> Result<Value> {
    let Some(object) = secret.as_object_mut() else {
        return Ok(secret);
    };
    let Some(plain) = object.shift_remove(PLAIN).filter(|plain| !plain.is_null()) else {
        return Ok(secret);
    };
    let Value::Object(plain) = plain else {
        anyhow::bail!("{PLAIN} has to be a list of names and values");
    };
    let mut data = match object.get("data") {
        Some(Value::Object(data)) => data.clone(),
        _ => Map::new(),
    };
    for (key, value) in plain {
        let text = match value {
            Value::String(text) => text,
            Value::Null => String::new(),
            _ => anyhow::bail!("{PLAIN}.{key} has to be in quotes"),
        };
        ensure!(
            !data.contains_key(&key),
            "{key} is in both data and {PLAIN}"
        );
        data.insert(key, json!(ByteString(text.into_bytes())));
    }
    object.insert("data".into(), data.into());
    Ok(secret)
}

/// The text of an encoded value, unless it is something else.
fn decode_text(value: &Value) -> Option<String> {
    let ByteString(bytes) = ByteString::deserialize(value).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let is_readable = |ch: char| !ch.is_control() || matches!(ch, '\n' | '\t');
    text.chars().all(is_readable).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_text_files_and_binary() {
        // cspell:disable-next-line
        let json = r#"{"data":{"user":"YWRtaW4=","tls.crt":"LS1CRUdJTi0tCmFiYwo=","z":"/w=="}}"#;
        assert_eq!(
            decode_secret(json).unwrap(),
            "tls.crt:\n--BEGIN--\nabc\n\nuser: admin\nz: <1 bytes of binary data>"
        );
    }

    #[test]
    fn reveals_and_conceals() {
        // cspell:disable-next-line
        let secret = json!({"kind": "Secret", "data": {"user": "YWRtaW4=", "key": "/w=="}, "type": "Opaque"});
        let shown = reveal(&secret);
        assert_eq!(
            shown.to_string(),
            r#"{"kind":"Secret","stringData":{"user":"admin"},"data":{"key":"/w=="},"type":"Opaque"}"#
        );
        assert_eq!(conceal(shown).unwrap(), secret);
        let empty = json!({"kind": "Secret", "data": {}});
        assert_eq!(reveal(&empty), empty);

        let error = |secret| conceal(secret).unwrap_err().to_string();
        assert_eq!(
            error(json!({"stringData": {"port": 80}})),
            "stringData.port has to be in quotes"
        );
        assert_eq!(
            error(json!({"stringData": {"a": "x"}, "data": {"a": "eA=="}})),
            "a is in both data and stringData"
        );
    }

    #[test]
    fn decodes_secrets_without_data() {
        assert_eq!(decode_secret(r#"{"type":"Opaque"}"#).unwrap(), "");
        assert_eq!(decode_secret(r#"{"data":null}"#).unwrap(), "");
    }
}
