review_cwd() {
  local json="${1:-${HERDR_PLUGIN_CONTEXT_JSON:-}}"
  local cwd=""
  cwd="$(json_field_string checkout_path "$json")"
  if [[ -z "$cwd" ]]; then
    cwd="$(json_field_string workspace_cwd "$json")"
  fi
  if [[ -z "$cwd" ]]; then
    cwd="$(json_field_string focused_pane_cwd "$json")"
  fi
  printf '%s' "$cwd"
}
