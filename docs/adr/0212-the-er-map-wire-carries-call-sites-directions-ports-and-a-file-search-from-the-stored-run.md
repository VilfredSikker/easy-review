# The er Map wire carries call sites, directions, ports and a file search, all read from the stored run

_Area: desktop-protocol._

_Amends ADRs 0130 and 0158._

_Amended by ADR 0214: the wire also carries a part's inside and the command that marks a call on purpose._

## Context

The architecture explorer (the design for Repo Home's Architecture page) needs
more than the parts, calls and findings the map sent: each part's layer rank
and paths, which call a finding means, the ports the model declares, where a
call is made, whether a call goes up a layer and whether that breaks a rule,
how many commits a part's doc has missed, and a way to find the part a file is
in. The front end also read a port bypass's call back out of its summary
sentence, so changing the wording broke the map. The owner approved the new
data as additive only, with no stored kind or version bump.

## Decision

**Everything new is computed from the extractor output already in the
`arch-map` cache.** The extractor is unchanged and the cache does not grow.
The extractor already writes, for each file-to-file edge, the first three
lines it found (`e.l`); a call between two parts takes its sites from those.
A call keeps at most 5 sites, from its busiest files first and one line per
file per round, so a call made from many files shows several of them rather
than five lines of one. Sites come from production references only, like the
findings (ADR 0130).

**A call carries its direction and whether it is allowed.** The direction is
that of the reference between the two top-level parts, where a group counts
as one part, the same level the findings read; a call inside one group has
none. A call is allowed when an exception covers every edge in it, when it is
an event that answers a command, or when it is a request, which crosses a
process boundary and so cannot point up (ADR 0130). The map says whether its
layers are declared, and each finding whether the rule it judges came from
`architecture.json`. With inferred layers an upward call only points up;
only a declared layer makes it break a rule, and only a declared port makes a
call skip one.

**A port bypass names its call and its port as fields.** The front end reads
them, so the summary is free to change wording. A bypass that the release
compare or the PR overlay lists is that call itself: it reports the call's
references, direction and sites, not the count the bypass finding made from
the edges it judged, so a bypass and its call never disagree on the page.

**The map sends every declared port**, as an outside system and the part that
owns it, not only the git, disk and service ports the bypass finding judges:
the page shows the port on any outside system the model names. A system may
be the port of several parts, and the page names every one.

**The map sends the name the extractor gave each outside system**, such as
"Google Cloud" for `x-svc-gcp`, and the page labels the system by it. Rebuilt
from the id, that name lost its spacing and case. A system the extractor
named nothing keeps the label read from its id, and the field is left out of
a map that has no stored run, so it stays additive.

**Commits since stamp are one `rev-list --count` per stamp and head.** They
are the commits from a doc's stamped commit to the default branch head, held
in the freshness cache and dropped with it when the repo's generation moves.
Knowledge rows carry it, and a part with a doc carries its doc's. A stamp or
head that is not a full commit id counts nothing, so it can never reach git
as an option.

**Finding a file is a resource keyed by its query, `arch_files`, not a list
sent with the map and not a command.** A repo's map can name tens of
thousands of files, and the map resource is sent on every push. A command
answers only an `Ack`, so a search through one would need a second read
anyway. The resource reads the newest stored run, answers at most 20 files
with the part each is in, file name matches first, and says when it cut the
list. Its version is the map's stored version, so a new map refreshes an open
search. The service keeps one file index per repo, its paths and parts only,
and builds it again only when that version or the service's own run count
moves: a stored run can reach 9 MB, and the box asks on each keystroke. The
index is keyed per repo because that version is per repo; if the version
became per worktree, the key would have to follow, or two worktrees of one
repo would rebuild it in turn. It is built outside the cache's lock, so a
search in one repo does not wait on a build in another, and it is never
released: the process holds one per repo it searched.

**The desktop holds the last 8 parts it opened, not every one.** A held part's
version is pushed on each relay pass, and the page never says it stopped
reading a key, so nothing could release a part it left. A part dropped from
the eight gets no push until the page fetches or version-checks it again,
and either holds it again. A part shown again from the page's linger is only
version-checked, not fetched, so the version read has to hold it too.

## Considered Options

- **Recording sites in the extractor.** It would let a call keep more than
  three lines per file, at the cost of a bigger cache and an extractor change
  the page tests would have to pin. Three lines per file and five per call
  answer "where is this call made".
- **Letting the front end work out upward calls from layer ranks.** The ranks
  alone cannot see exceptions, answered commands or requests, so the front
  end would flag calls the findings do not.
- **Sending each file's part with the map.** It is the simplest search, but
  it multiplies the map's size for a box that is usually closed.
