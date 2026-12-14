#!/bin/bash
# Writes the notes of the release of a tag: what is new and what was fixed since the tag before,
# by the subjects of the commits, which say so as feat: and fix:.
# Usage: scripts/release-notes.sh v1.2.3 [owner/repository]
set -euo pipefail

tag=${1:?which tag}
repository=${2:-elsescape/sail}
previous=$(git describe --tags --abbrev=0 "$tag^" 2>/dev/null || true)
range=${previous:+$previous..}$tag

# Each line of a kind, without its kind, beginning with a capital.
lines() {
    git log --reverse --format=%s "$range" |
        sed -n "s/^$1\(([^)]*)\)\{0,1\}!\{0,1\}: *//p" |
        awk '{ print "- " toupper(substr($0, 1, 1)) substr($0, 2) }'
}

section() {
    local found
    found=$(lines "$1")
    if [[ -n "$found" ]]; then
        printf '## %s\n\n%s\n\n' "$2" "$found"
    fi
}

section feat New
section fix Fixed
if [[ -n "$previous" ]]; then
    echo "**Full changelog**: https://github.com/$repository/compare/$previous...$tag"
fi
