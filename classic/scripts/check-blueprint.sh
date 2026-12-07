#!/usr/bin/env bash
# Verify the committed assets. Pass a Blueprint checkout to verify the pins too.
set -euo pipefail

classic_dir=$(cd "$(dirname "$0")/.." && pwd)
upstream_dir=${1:-}

check_object() {
  local repo=$1 revision=$2 path=$3 expected=$4 actual
  actual=$(git -C "$repo" rev-parse --verify "$revision:$path")
  if [[ "$actual" != "$expected" ]]; then
    echo "$path differs from Blueprint (expected $expected, found $actual)" >&2
    exit 1
  fi
}

{
  read -r revision
  [[ "$revision" =~ ^[0-9a-f]{40}$ ]]
  while read -r expected upstream_path local_path; do
    [[ -z "$expected" || "$expected" == "#" ]] && continue
    check_object "$classic_dir" HEAD "classic/$local_path" "$expected"
    if [[ -n "$upstream_dir" ]]; then
      check_object "$upstream_dir" "$revision" "$upstream_path" "$expected"
    fi
  done
} < <(git -C "$classic_dir" show HEAD:classic/blueprint.lock)
echo "Verified Classic assets against Blueprint object IDs for $revision."
