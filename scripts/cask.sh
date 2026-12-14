#!/bin/bash
# Prints the Homebrew cask of a release: cask.sh <version> <sha256 of the disk image>
set -euo pipefail

version=$1
sha256=$2
[[ "$sha256" =~ ^[0-9a-f]{64}$ ]] || { echo "Not a checksum: $sha256" >&2; exit 1; }
plist="$(dirname "$0")/../assets/macos/Info.plist"
id=$(sed -n '/CFBundleIdentifier/{n;s/.*<string>\(.*\)<\/string>.*/\1/p;}' "$plist")
[[ -n "$id" ]] || { echo "No identifier in $plist" >&2; exit 1; }

cat <<EOF
cask "sail" do
  version "$version"
  sha256 "$sha256"

  url "https://github.com/elsescape/sail/releases/download/v#{version}/Sail-#{version}.dmg"
  name "Sail"
  desc "Multi-tab viewer for Kubernetes clusters"
  homepage "https://github.com/elsescape/sail"

  # Sail installs its own updates; Homebrew leaves it to that.
  auto_updates true
  depends_on macos: :monterey

  app "Sail.app"

  uninstall quit: "$id"

  zap trash: [
    "~/Library/Application Support/Sail",
    "~/Library/Preferences/$id.plist",
    "~/Library/Saved Application State/$id.savedState",
  ]
end
EOF
