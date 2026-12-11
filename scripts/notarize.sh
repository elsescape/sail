#!/bin/bash
# Has Apple notarize a disk image, or only checks that the key for that works if there is none.
# Needs the App Store Connect key in NOTARY_KEY_P8, as base64, NOTARY_KEY_ID and NOTARY_ISSUER_ID.
set -euo pipefail

folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
(umask 077 && printf '%s' "${NOTARY_KEY_P8:?}" | base64 --decode > "$folder/key.p8")
key=(--key "$folder/key.p8" --key-id "${NOTARY_KEY_ID:?}" --issuer "${NOTARY_ISSUER_ID:?}")

if [[ $# -eq 0 ]]; then
    xcrun notarytool history "${key[@]}" > /dev/null
    echo "The key works"
    exit
fi

image=$1
result="$folder/result.json"
xcrun notarytool submit "$image" "${key[@]}" --wait --timeout 45m --output-format json \
    | tee "$result" || true
if [[ "$(jq -r .status "$result")" != Accepted ]]; then
    id=$(jq -r '.id // empty' "$result")
    if [[ -n "$id" ]]; then xcrun notarytool log "$id" "${key[@]}"; fi
    exit 1
fi
xcrun stapler staple "$image"
# As macOS does when it is opened.
spctl --assess --type open --context context:primary-signature --verbose "$image"
