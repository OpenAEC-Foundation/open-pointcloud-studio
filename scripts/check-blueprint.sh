#!/usr/bin/env bash
# Verify the committed assets. Pass a Blueprint checkout to verify the pins too.
set -euo pipefail

repo_dir=$(cd "$(dirname "$0")/.." && pwd)
upstream_dir=${1:-}

check_object() {
  local repo=$1 revision=$2 path=$3 expected=$4 actual
  actual=$(git -C "$repo" rev-parse --verify "$revision:$path")
  if [[ "$actual" != "$expected" ]]; then
    echo "$path differs from Blueprint (expected $expected, found $actual)" >&2
    exit 1
  fi
}

# A Git path at a fixed commit cannot acquire a different object ID. Check
# previously recorded pins even on public runners without a Blueprint checkout.
if [[ -n ${BLUEPRINT_BASE_COMMIT:-} ]]; then
  git -C "$repo_dir" cat-file -e "$BLUEPRINT_BASE_COMMIT^{commit}"
  if git -C "$repo_dir" cat-file -e "$BLUEPRINT_BASE_COMMIT:blueprint.lock" 2>/dev/null; then
    awk '
      FNR == 1 && NR == 1 { revision = $1; next }
      FNR == 1 { if ($1 != revision) exit; next }
      NF == 0 || $1 == "#" { next }
      FNR == NR { pins[$2] = $1; next }
      ($2 in pins) && $1 != pins[$2] {
        print $2 " changed object ID at the same Blueprint revision" > "/dev/stderr"
        exit 1
      }
    ' <(git -C "$repo_dir" show "$BLUEPRINT_BASE_COMMIT:blueprint.lock") \
      <(git -C "$repo_dir" show HEAD:blueprint.lock)
  fi
fi

{
  read -r revision
  [[ "$revision" =~ ^[0-9a-f]{40}$ ]]
  while read -r expected upstream_path local_path; do
    [[ -z "$expected" || "$expected" == "#" ]] && continue
    check_object "$repo_dir" HEAD "$local_path" "$expected"
    if [[ -n "$upstream_dir" ]]; then
      check_object "$upstream_dir" "$revision" "$upstream_path" "$expected"
    fi
  done
} < <(git -C "$repo_dir" show HEAD:blueprint.lock)
echo "Verified web and native assets against Blueprint object IDs for $revision."
