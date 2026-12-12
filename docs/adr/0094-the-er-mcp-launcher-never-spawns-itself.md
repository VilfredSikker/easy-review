# The er-mcp npm launcher never spawns itself

_Area: tooling._

The npm package `npm/er-mcp` is a launcher: it finds a real `er-mcp` binary
(the platform package's, or one on the PATH) and spawns it once. The package
declares both `easy-review-mcp` and `er-mcp` as bin names at the same script,
so a PATH search for `er-mcp` can find the launcher itself, and spawning that
would re-enter the same search forever. Resolution is built around never doing
that.

## Choices that would surprise a reader

- **The PATH search skips the launcher and keeps going.** The launcher's own
  shim can sit in front of a real binary, so finding it is not the end of the
  search.
- **The launcher is recognised by real path, by package directory, and by
  reading small files.** pnpm writes a bin entry as a script that names the
  target file rather than as a symlink, so a candidate's contents are read too.
  Only files under the shim size limit are read; a larger file that happens to
  name the launcher entry is a real binary.
- **A launch two levels deep refuses to spawn.** `ER_MCP_LAUNCH_DEPTH` reaching
  2 means the binary resolved back to the launcher through a shim inspection
  cannot recognise, and spawning again would never end.
- **`which -a`, falling back to plain `which`.** More than one `er-mcp` on the
  PATH is normal (a package manager's shim plus a `cargo install`), so every
  match is listed. BusyBox `which` has no `-a` and fails outright.
- **A candidate must be a regular file, not just pass `X_OK`.** `X_OK` also
  holds for a directory.
- **The platform binary is made executable before use, and a failed `chmod` is
  ignored.** npm does not keep the exec bit in every install path. The bit may
  already be set or the store may be read-only, and the executability check
  that follows decides.
- **The PATH-resolution tests skip hosts without a platform package and
  Windows,** because `which` exists only on the hosts the platform packages
  cover.
