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
