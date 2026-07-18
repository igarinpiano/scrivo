#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# OPTIONAL: rename the working folder tscode -> scrivo AND carry over this
# Claude Code conversation history so it is not orphaned.
#
# ⚠️ You almost certainly do NOT need this. The local folder name is purely
#    cosmetic: the product name `scrivo` comes from Cargo.toml / the binary /
#    the GitHub repo, none of which depend on the folder name. Renaming buys
#    nothing and risks your Claude history. Safest countermeasure = don't rename.
#
# ⚠️ If you still want to rename, run this ONLY when Claude Code is fully CLOSED
#    (no active session in this folder). It touches ~/.claude internals, which
#    are undocumented and may change between versions. A backup is made first.
#
# Usage:
#   ./rename-workspace.sh            # dry run: prints what it WOULD do
#   ./rename-workspace.sh --confirm  # actually do it
# ---------------------------------------------------------------------------
set -euo pipefail

OLD_DIR="/Users/chimo/Desktop/Development/GitHub/repo/tscode"
NEW_DIR="/Users/chimo/Desktop/Development/GitHub/repo/scrivo"

# Claude Code stores each project's transcripts under ~/.claude/projects/<enc>,
# where <enc> is the absolute path with every "/" replaced by "-".
# (Paths containing "." or "_" may be encoded differently; these ones don't.)
encode() { printf '%s' "$1" | sed 's#/#-#g'; }
PROJECTS="$HOME/.claude/projects"
OLD_PROJ="$PROJECTS/$(encode "$OLD_DIR")"
NEW_PROJ="$PROJECTS/$(encode "$NEW_DIR")"

echo "Working dir : $OLD_DIR"
echo "          -> $NEW_DIR"
echo "History dir : $OLD_PROJ"
echo "          -> $NEW_PROJ"

if [ "${1:-}" != "--confirm" ]; then
  echo
  echo "(dry run) Re-run with --confirm to apply. Make sure Claude Code is CLOSED first."
  exit 0
fi

# 1) back up Claude history
BACKUP="$HOME/.claude/backup-projects-$(date +%Y%m%d-%H%M%S).tgz"
tar czf "$BACKUP" -C "$HOME/.claude" projects
echo "Backup: $BACKUP"

# 2) rename the working folder (git and its history travel with it)
mv "$OLD_DIR" "$NEW_DIR"

# 3) carry the transcript history over to the new path key
if [ -d "$OLD_PROJ" ]; then
  mv "$OLD_PROJ" "$NEW_PROJ"
  echo "Migrated history -> $NEW_PROJ"
fi

echo "Done. Reopen Claude Code in: $NEW_DIR"
echo "NOTE: ~/.claude.json may still list the old path under \"projects\" (cosmetic)."
