#!/usr/bin/env bash
# pack.sh OUT: the npm package, the desktop bundle and the registry entry for one version.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); mkdir -p "$1"; out=$(cd "$1" && pwd); cd "$here"
cp ../page/gnomon.wasm .
cp ../../../LICENSE .
v=$(sed -n 's/^  "version": "\(.*\)",/\1/p' package.json)
[ "$v" = "$(sed -n 's/^version = "\(.*\)"/\1/p' ../../../Cargo.toml | head -1)" ] && grep -q "\"version\": \"$v\"" manifest.json || { echo "the versions differ" >&2; exit 1; }
node test.mjs
npm pack --silent --pack-destination "$out" >/dev/null && mv "$out/gnomon-dxf-$v.tgz" "$out/gnomon-dxf.tgz"
rm -f "$out/gnomon.mcpb"
zip -qX "$out/gnomon.mcpb" manifest.json package.json cli.mjs gnomon.mjs gnomon.wasm icon.png README.md LICENSE
sha=$(openssl dgst -sha256 -r "$out/gnomon.mcpb" | cut -d' ' -f1)
cat > "$out/server.json" <<J
{
  "\$schema": "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json",
  "name": "io.github.draconitic-labs/gnomon",
  "title": "gnomon",
  "description": "Check, repair, dimension, draw and print DXF files for laser, plasma, waterjet and router cutting.",
  "version": "$v",
  "websiteUrl": "https://draconitic.com/gnomon/",
  "repository": { "url": "https://github.com/draconitic-labs/gnomon", "source": "github" },
  "packages": [
    {
      "registryType": "mcpb",
      "identifier": "https://github.com/draconitic-labs/gnomon/releases/download/v$v/gnomon.mcpb",
      "version": "$v",
      "fileSha256": "$sha",
      "transport": { "type": "stdio" }
    }
  ]
}
J
