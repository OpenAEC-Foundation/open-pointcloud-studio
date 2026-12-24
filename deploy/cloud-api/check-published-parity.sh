#!/usr/bin/env bash
# Compare a trusted desktop release archive with its API image, pinned by digest.
set -euo pipefail
archive=$(realpath "${1:?desktop tarball}")
image=${2:?image reference by digest}
number=${3:?release version}
[[ "$number" =~ ^[0-9]{4}\.[0-9]{1,2}\.[0-9]+$ && "$image" =~ @sha256:[a-f0-9]{64}$ ]]
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
container=
cleanup() {
  if [[ -n "$container" ]]; then docker rm -f "$container" > /dev/null; fi
  rm -rf "$work"
}
trap cleanup EXIT
desktop="open-pointcloud-studio_${number}_linux-amd64/open-pointcloud-studio"
tar -xzf "$archive" -C "$work" "$desktop"
export API_KEY
API_KEY=$(openssl rand -hex 32)
hash=$(printf '%s' "$API_KEY" | sha256sum | cut -d' ' -f1)
container=$(docker run -d --read-only --memory 4g --cpus 2 --tmpfs /work:uid=10001,gid=10001 \
  -e "OPENAEC_API_SLEUTELS=$hash" -e OPENAEC_API_MAX_LICHAAM_MIB=2 \
  -p 127.0.0.1::8080 "$image")
url="http://$(docker port "$container" 8080/tcp)"
curl --fail --silent --show-error --retry 10 --retry-connrefused --retry-max-time 30 "$url/v1/health" > /dev/null
python3 -I "$here/check-desktop-parity.py" "$work/$desktop" "$url" "$number"
left=$(docker exec "$container" find /work -mindepth 1 ! -path /work/tmp)
[[ -z "$left" ]] || { echo "Unexpected files left in the service work directory" >&2; exit 1; }
echo "The service work directory is empty apart from /work/tmp."
