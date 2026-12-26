#!/usr/bin/env bash
# Posts the diff as one pull request comment and edits it on later pushes,
# found by a hidden marker, so a PR never collects a pile of gauge comments.
#
# Env: GH_TOKEN, DIFF (path), PR, REPO.
set -euo pipefail

marker="<!-- soroban-gauge -->"
body="$(mktemp)"
{
  echo "$marker"
  cat "$DIFF"
} > "$body"

existing="$(gh api "repos/$REPO/issues/$PR/comments" --paginate \
  -q ".[] | select(.body | startswith(\"$marker\")) | .id" | head -1)"
if [ -n "$existing" ]; then
  gh api -X PATCH "repos/$REPO/issues/comments/$existing" -F "body=@$body" >/dev/null
  echo "Updated comment $existing"
else
  gh api -X POST "repos/$REPO/issues/$PR/comments" -F "body=@$body" >/dev/null
  echo "Posted a new comment"
fi
