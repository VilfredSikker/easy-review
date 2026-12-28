json_field_string() {
  local key="$1"
  printf '%s' "${2:-}" | sed -n "s/.*\"${key}\"[[:space:]]*:[[:space:]]*\"\\([^\"]*\\)\".*/\\1/p" | head -n1
}
