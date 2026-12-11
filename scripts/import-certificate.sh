#!/bin/bash
# Makes the Developer ID in DEVELOPER_ID_P12 available to codesign. Only for CI, as it changes which
# keychains are searched.
set -euo pipefail

folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
keychain="${RUNNER_TEMP:?}/sail.keychain-db"
password=$(openssl rand -hex 24)

printf '%s' "${DEVELOPER_ID_P12:?}" | base64 --decode > "$folder/certificate.p12"
curl --fail --silent --show-error --location --output "$folder/intermediate.cer" \
    https://www.apple.com/certificateauthority/DeveloperIDG2CA.cer

security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 7200 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$folder/certificate.p12" -k "$keychain" -P "${DEVELOPER_ID_PASSWORD:?}" \
    -T /usr/bin/codesign
security import "$folder/intermediate.cer" -k "$keychain"
# Lets codesign use the key without asking.
security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" > /dev/null
security list-keychains -d user -s "$keychain" login.keychain-db

security find-identity -v -p codesigning "$keychain" | grep "Developer ID Application"
