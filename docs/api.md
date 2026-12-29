# SuperCloud point-cloud API

Use `GET /v1/health` for the service version and `GET /v1/openapi.json` for its OpenAPI 3.1 description. Both routes are public. Use the environment’s bearer key for tool discovery and execution.

| Tool | Result |
| --- | --- |
| `inspect` | Point count, bounds, attributes and scanner stations |
| `convert` | Converted scan, optionally cropped to a box |
| `section_drawing` | DXF or DWG section drawing |
| `terrain_mesh` | OBJ terrain mesh |
| `surface_mesh` | OBJ surface mesh |

Set `API_URL` to the service URL and `API_KEY` to the key for that environment. This example discovers the tools and inspects a two-point XYZ scan. The base64 string encodes two lines, `0 0 0` and `1 2 3`.

```sh
curl --fail-with-body --silent --show-error \
  -H "Authorization: Bearer $API_KEY" "$API_URL/v1/tools"

curl --fail-with-body --silent --show-error \
  -H "Authorization: Bearer $API_KEY" \
  -H 'Content-Type: application/json' \
  --data '{"input":{"format":"xyz","data":"MCAwIDAKMSAyIDMK"}}' \
  "$API_URL/v1/tools/inspect"
```

The second response has `report.points` equal to 2 and `report.bounds.max` equal to `[1, 2, 3]`. A JSON object missing a required tool argument returns HTTP 422 with `error_code`, `melding` and `remedie`.

MCP clients use the same bearer key at `POST /mcp`. The service returns computed results to the caller. The SuperCloud client must obtain user confirmation before storing a result in Docs or changing ERPNext. See the [complete API reference](cloud-api.md) for request schemas, file formats, error codes, limits and deployment settings.

## Run the SuperCloud service

Run the published AMD64 or ARM64 image with the [SuperCloud settings](../deploy/cloud-api/supercloud.env). The example starts v2026.53.0 from the root of this checkout. Docker needs pull access to the GHCR package. Set `API_KEY` to the environment’s bearer key.

```sh
: "${API_KEY:?Set API_KEY first}"
VERSION=2026.53.0
docker run --rm --name pointcloud-api \
  --read-only --tmpfs /work:uid=10001,gid=10001 --memory 1g --cpus 2 \
  --env-file deploy/cloud-api/supercloud.env \
  -e "OPENAEC_API_SLEUTELS=$(printf '%s' "$API_KEY" | sha256sum | cut -d' ' -f1)" \
  -p 127.0.0.1:8080:8080 "ghcr.io/openaec-foundation/open-pointcloud-studio-api:$VERSION"
```

The service uses `/work` for temporary scan data and `/work/tmp` for scratch files. It accepts bodies up to 2 MiB and allows up to 300 seconds per call. Two calculations can run at once. While both places are occupied, another calculation receives HTTP 503 with `error_code` set to `DRUK` and a `Retry-After` header. The caller can retry after that interval.
