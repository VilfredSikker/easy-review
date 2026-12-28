# An agent job writes to staging, and the host validates and commits its output

_Area: agents-jobs._

_Amended by ADR 0143: the fetch a review job may run is one exact command, and the tool list names no command that can run another._

_Amended by ADR 0157: a review job may also stage an optional `proposals.json`; the host validates it after the contract commit, and a bad file never fails the job._

An agent CLI runs with the process's own permissions on a prompt that carries untrusted diff text, and the review bucket it would write is read live by both front ends and edited by the person while the job runs. So a job never writes the bucket. Each file-producing job gets its own staging directory (`crates/er-agent/src/job_staging.rs`); its prompt is re-pointed there, the inputs it reads are copied in, and after the run the host parses the staged files, applies the same version, diff-hash and required-file checks the upload path applies, and commits them through the store under one scope lock. A malformed or stale output fails the job with a reason that names the check, and the stored artifacts are left as they were. Diagram and importance runs write nothing at all: they print their result, and the host validates and commits it (ADR 0022).

## Considered Options

- **Let the agent write the bucket and validate afterwards.** A bad write is already visible to the readers and has already replaced the person's edits by the time validation refuses it.
- **Replace an edited kind wholesale with the agent's rewrite.** Questions, notes and GitHub comments are edited while the job runs, so a whole-file replace loses those edits.

## Consequences

- **The kinds a person edits merge by id** (`crates/er-core/src/job_merge.rs`), against the launch-time copy staging keeps under `.base/`. An id the agent changed takes the agent's entry unless the person changed it too; then the person's copy stays and the dropped agent change is logged, because the agent's rewrite otherwise looks successful. Only the payload crosses into staging, never the stored envelope, since staging is the agent's own input and output format.
- **A validation adds to the summary as it stands at commit.** One Validate runs a review validation and a comment validation side by side, and each appends a line to its own copy of `summary.md`. When the stored summary no longer matches the launch copy, the host appends what the agent added to the stored text. If the agent rewrote its copy, the stored text stays and the dropped change is logged. The line a re-check of accepted findings leaves (ADR 0142) is er's own: it is left out of that comparison, and the stored text's line is the one kept.
- **Every tab command name maps to a contract.** An unmapped name is an error, so a new job that writes a sidecar cannot quietly keep writing the bucket.
- **Staging is removed before completion is signalled**, since a caller may check the directory as soon as the status changes. A directory a crash left behind is swept after a day, by a thread the first staging of the process starts, so a large leftover set is never walked on the calling thread.
- **A launch is prepared on the thread that asked for it.** The storage root can be scoped to that thread, so the job captures its store and staging root there and never on a worker or an actor thread.
- **A job runs where the code is.** A remote PR whose repository is the local checkout runs in that checkout, so the agent reads real files instead of hunting the disk for a copy. A local-branch view whose bucket is in the cache dir runs like a remote one, from that bucket. A managed local tab is the exception: its bucket is outside the repo too, but it runs from the repo root, because git must run there. A review agent never needs a second checkout: clones only ever left stale copies that later runs read, so `git clone` is denied. The deny is a speed bump, not a wall. The allowed `git fetch` names the pull request and the ref it writes, since a bare `git fetch*` would let a refspec overwrite the person's local branches.
- **Claude's stream-json output is added at launch, not in the config defaults**, so a config that overrides the agent's arguments still streams. Claude refuses `--print` with stream-json unless `--verbose` is also set, so the launch adds `--verbose` too when the config left it out.
- **A Claude agent gets a targeted `--allowedTools` list, never `--dangerously-skip-permissions`.** er writes the whole prompt, so it knows which tools each job needs and grants only those.
- **The job's log lines drain off the job thread through a bounded buffer.** A slow reader cannot hold the runner's pipe readers, and a stalled drain trips the provider timeout instead of blocking the job.
- **The full transcript (`debug-agent.log`) is opt-in.** Writing it copied all of stdout and stderr on every run for a file nobody reads outside debugging a spawn. It is not a registered kind, so it is written directly, under a name the store does not own.
