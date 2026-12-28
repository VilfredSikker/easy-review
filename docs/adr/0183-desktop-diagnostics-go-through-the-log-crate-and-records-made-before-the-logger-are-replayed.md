# Desktop diagnostics go through the log crate, and records made before the logger are replayed

_Area: tooling._

The desktop's diagnostics have two readers: the console of a dev run, and the log file that `tauri_plugin_log` writes under the platform's log directory, which is what a user can send back. `eprintln!` reaches only the console. The `ER_LOG` filter, or `--logs`, chooses which groups reach either, by mapping each record's `log` target to a group.

## Decision

- **Diagnostics are written with the `log` crate, the idle profile included.** A profile line written with `eprintln!` reaches the console and never the file, and a profile that cannot be read back is not a measurement.
- **Profile records use the `er.profile` target, and the filter maps that target to the profile group.** If the mapping drifted, every profile line would be filtered out and the file would stay empty with nothing to report it, so a test pins the mapping. The older `profile_log` module target still maps to the same group.
- **A record made before the logger is installed is held and replayed.** The `log` crate drops records while no logger is set, and the startup work (loading the persisted PR and GitHub status caches, early notices) runs before the Tauri builder installs `tauri_plugin_log`. Such a record goes to stderr at once and is held in memory, and the setup hook replays the held records into the log once the logger is in place. Whether a logger is set is read from `log::max_level()`, which stays off until one is.

## Consequences

- A startup failure shows in both the console and the file, at the cost of a small buffer that is emptied once per launch.
- A new record that can happen before setup goes through `dev_log::startup_record`, not straight to `log::warn!`, or it is lost.
- The browser presentation's few error lines still use `eprintln!`, so they reach the console only.
