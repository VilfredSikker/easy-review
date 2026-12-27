#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tag="${1:?usage: npm-versions-check.sh <version>}"
platforms=(darwin-arm64 darwin-x64 linux-x64)

for dir in npm/er-mcp npm/skills "${platforms[@]/#/npm/platforms/}"; do
  version=$(node -p "require('$root/$dir/package.json').version")
  if [ "$tag" != "$version" ]; then
    echo "Version mismatch in $dir: $version != tag $tag"
    exit 1
  fi
done

for platform in "${platforms[@]}"; do
  pkg="easy-review-mcp-$platform"
  pin=$(node -p "require('$root/npm/er-mcp/package.json').optionalDependencies['$pkg']")
  if [ "$tag" != "$pin" ]; then
    echo "optionalDependencies pin mismatch: $pkg=$pin != tag $tag"
    exit 1
  fi
done
