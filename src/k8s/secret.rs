use std::collections::BTreeMap;

use anyhow::Result;
use k8s_openapi::ByteString;
use serde::Deserialize;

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
    fn decodes_secrets_without_data() {
        assert_eq!(decode_secret(r#"{"type":"Opaque"}"#).unwrap(), "");
        assert_eq!(decode_secret(r#"{"data":null}"#).unwrap(), "");
    }
}
