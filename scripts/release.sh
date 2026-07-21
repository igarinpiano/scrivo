#!/usr/bin/env bash
# Cut a release: bump the version in Cargo.toml + npm/package.json, refresh the
# lockfile, and commit. Publishing itself is a separate, manual step — push
# this commit, then run the `publish-all` GitHub Actions workflow (Actions tab
# -> publish-all -> Run workflow, or `gh workflow run publish-all.yml`). That
# workflow builds binaries and publishes GitHub Releases + npm + crates.io via
# Trusted Publishing (OIDC) — no tokens involved, and nothing runs from a tag
# push, so this script never pushes or tags anything itself.
#
# Usage:
#   scripts/release.sh X.Y.Z
set -euo pipefail

ver="${1:-}"
if [ -z "$ver" ]; then
  echo "usage: scripts/release.sh X.Y.Z" >&2
  exit 1
fi
ver="${ver#v}"
if ! printf '%s' "$ver" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([.-].+)?$'; then
  echo "error: '$ver' does not look like a semver version" >&2
  exit 1
fi

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if [ -n "$(git status --porcelain)" ]; then
  echo "error: working tree is not clean; commit or stash first" >&2
  exit 1
fi

echo "==> bumping Cargo.toml to $ver"
# Replace the first `version = "..."` (the [package] version).
sed -i.bak -E "0,/^version = \"[^\"]*\"/s//version = \"$ver\"/" Cargo.toml
rm -f Cargo.toml.bak

echo "==> bumping npm/package.json to $ver"
( cd npm && npm version --no-git-tag-version --allow-same-version "$ver" >/dev/null )

echo "==> refreshing Cargo.lock"
# Touches only the scrivo entry; deps stay pinned. Requires the crate to compile.
cargo check --quiet

git add Cargo.toml Cargo.lock npm/package.json
git commit -m "Release v$ver"

branch="$(git rev-parse --abbrev-ref HEAD)"
echo
echo "Created commit on '$branch'."
echo "Next steps:"
echo
echo "    git push origin $branch"
echo "    gh workflow run publish-all.yml -f version=$ver"
echo
echo "(or trigger 'publish-all' from the GitHub Actions tab instead of gh)."
echo
