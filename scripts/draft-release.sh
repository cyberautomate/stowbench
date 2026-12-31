#!/usr/bin/env bash
# Makes a draft release on GitHub for the tag in $TAG, with the files in dist
# and the notes in docs/releases/<version>.md. A person looks at the draft and
# publishes it; see docs/release.md. Run by the automated checks.
set -euo pipefail

version="${TAG#v}"
in_cargo=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
if [ "$version" != "$in_cargo" ]; then
    echo "The tag $TAG doesn't match version $in_cargo in Cargo.toml" >&2
    exit 1
fi
notes="docs/releases/$version.md"
if [ ! -f "$notes" ]; then
    echo "There are no release notes in $notes" >&2
    exit 1
fi
(cd dist && sha256sum --check SHA256SUMS.txt)
gh release create "$TAG" dist/* --draft --verify-tag \
    --title "StowBench $version" --notes-file "$notes"
