# ADR @the-herdr-plugin-opens-er-in-a-review-pane@
open_review_pane() {
  local herdr_bin="${HERDR_BIN_PATH:-herdr}"
  local args=(plugin pane open --plugin easy-review --entrypoint review --placement tab)
  args+=("$@")

  local out
  out="$("$herdr_bin" "${args[@]}" 2>&1 || true)"

  local tab_id
  tab_id="$(json_field_string tab_id "$out")"
  if [[ -n "$tab_id" ]]; then
    "$herdr_bin" tab rename "$tab_id" "Review" >/dev/null 2>&1 || true
  fi
}
