#!/usr/bin/env bash
# Push the two tested images and their index by digest. The release tags
# that digest only after publication. Print the verified digest for its attestation.
set -euo pipefail
layout=${1:?expected an OCI layout}
image=${2:?expected a registry repository}
jq -e '([.manifests[].platform | .os + "/" + .architecture] | sort) == ["linux/amd64", "linux/arm64"]' \
  "$layout/index.json" > /dev/null
digest="sha256:$(sha256sum "$layout/index.json" | cut -d' ' -f1)"
reference="$image@$digest"
pushed=$(crane push --index "$layout" "$reference")
[[ "$pushed" == "$reference" && "$(crane digest "$reference")" == "$digest" ]]
printf '%s\n' "$digest"
