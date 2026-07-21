#!/usr/bin/env bash
# Cut a release: bump the version in Cargo.toml + npm/package.json, refresh the
# lockfile, commit, and create an annotated tag. Pushing the tag triggers
# .github/workflows/release.yml, which builds binaries and publishes the
# GitHub Release + crates.io + npm.
#
# Usage:
#   scripts/release.sh X.Y.Z
#
# Then push (the script prints the exact command):
#   git push origin <branch> && git push origin vX.Y.Z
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

if git rev-parse -q --verify "refs/tags/v$ver" >/dev/null; then
  echo "error: tag v$ver already exists" >&2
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
git tag -a "v$ver" -m "v$ver"

branch="$(git rev-parse --abbrev-ref HEAD)"
echo
echo "Created commit + tag v$ver on '$branch'."
echo "Push to trigger the release pipeline:"
echo
echo "    git push origin $branch && git push origin v$ver"
echo
