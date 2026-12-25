# Unreleased (1.0.0)

## In plain terms

- **What changed.** The terminal and desktop apps now run on one review service and store data in a new `v1` folder. Reviews keep your answers: a dismissed finding stays answered in later rounds, and comments and findings follow the code when the head moves. New in 1.0: repo setup, repo memory, a PR bot for GitHub Actions, the Log, and Copy as prompt. Agents run with fewer permissions, and quitting er stops them. A GitHub comment now posts when you create it, so it needs a network connection, and "Push comments to GitHub" is gone.
- **What you need to do.** Read this list before you update.
  - **Finish or copy what you have not posted.** 1.0 starts with empty storage. Reviews, questions, notes, reviewed marks and arena runs from 0.6 do not carry over. Push local GitHub comments to GitHub and copy the export of anything else you want to keep, using your current version (#435, #518, #421).
  - **Set your settings again.** The old `config.toml` is not read, and neither is `~/.config/er/config.toml`. Settings now live in `~/Library/Application Support/easy-review/v1/` on macOS and `~/.local/share/easy-review/v1/` on Linux: `config.toml` for preferences and risk rules, `agents.toml` for agents and models. Your project list is imported once. The old files stay where they are (#413, #435, #453, #520).
  - **Write risk rules in the new form.** `[importance.<repo>]` and the tiers `foundational`, `isolated` and `normal` are gone. Use `[risk.<repo>]` with `high`, `med`, `low` or `ai` (#415).
  - **Do not carry these settings over.** `[agent] effort` (set effort in the AI Hub), `[commands].summary` (Generate summary is built in) and project auto-triage are no longer read. `ER_REPO_LOCAL` no longer puts data in `.er/` inside the repository (#413, #414, #499, #503).
  - **Send to agent is gone.** Use Copy as prompt and paste it into your agent, or let the agent read its items over MCP (#1192, #1206, #1212).
  - **Move agent settings out of the project.** Claude runs load only your user settings, so a repository's `.claude/settings.json` (permissions, hooks, environment) does not apply to runs er starts. Codex runs ignore your Codex user config, so set the model and effort in er (#1223).
  - **Check custom agent commands.** Agents no longer inherit `GH_TOKEN`, `GITHUB_TOKEN` or the other GitHub token variables. If you wrapped Claude, Codex or OpenCode in a script, the script must pass its standard input on, because the prompt now arrives there (#1184, #1223).
  - **Update the MCP server and the skills with the app.** Run `npx -y easy-review-mcp@1.0.0`, then `npx @easy-review/skills` to reinstall the skills. A 0.6 skill points at folders 1.0 no longer writes (#823).
  - **Back up managed storage before the first run.** er imports the browser notes in each `ui-annotations.json` into the new `browser-annotations.json`, with their screenshots, the first time either app opens that review. The old file stays on disk, but the import runs once per review. Copy `~/Library/Application Support/easy-review/v1/` (on Linux `~/.local/share/easy-review/v1/`) first if you want to go back (#1235, #1242).
  - **If you build from source, update Rust.** It needs 1.98: run `rustup update stable`. Inside a clone, `rust-toolchain.toml` pins 1.98.0, and rustup installs that version itself (#418).

## What's Changed

### Review flow
- Review rounds: a claim you dismissed or promoted does not come back in later rounds, later rounds re-check only the files that changed, and after three rounds that each leave an Important finding open, er shows a step-back note with the recurring defect patterns (#1016, #1024, #1034). The desktop and the terminal app show a refused round as a note, not an error (#1106, #1126).
- A Deep run can be accepted after new commits, after a newer review replaced it, or after a restart. Accepted findings from an earlier head are marked, and Validate re-checks them (#1222).
- An interrupted review run can be finished later by re-running only the unfinished stages (#501, #1223).
- If a verification finishes but its verdicts cannot be saved, you can save them again without starting an agent (#1218). Each arbiter verdict records who ruled it and when (#1217).
- "People needed" label per PR: no person, one person, two people or unknown, with per-repo rules in `[people_needed]`. It is a label only and blocks nothing (#977, #1022).
- Prompts: one confidence scale and shared "do not report" rules, a `convention` category for findings that break a `REVIEW.md` rule, and scoped reviews ask for code fixes (#1029, #1159, #1219). Remote reviews read `REVIEW.md` files in subfolders, and arena runs on remote tabs read `REVIEW.md` too (#1152, #1105).
- Review and arena scopes must match the tab you are on, so a staged or unstaged review no longer lands in the branch's results, and History refuses a review (#1128, #1146, #1219).

### Findings and comments
- Dismissing or resolving a finding records your answer (fixed, wrong, intentional, doesn't matter) with an optional reason, in both apps (#978, #980).
- Findings are marked Important, Nit or Pre-existing, and pre-existing bugs are drawn apart from the change's own (#990, #992, #1000, #1018).
- Findings may carry their fix as code. You can apply it from either app, or post it as a GitHub suggestion when you promote the finding (#1028, #1033, #1038, #1043).
- Findings get a count of what is still open, and "Fix open findings" (#1014).
- Comments, notes, questions and findings follow their lines when the head moves. Ones that cannot be placed are listed under "Could not reattach" (#1027, #1035, #1037, #1040, #1041, #1128).
- Ask AI on a card says which revision is under review, reads the PR head when your checkout is elsewhere, and reads the selected commit from History (#1078, #1106, #1219).

### GitHub
- A GitHub comment, thread or reply posts when you create it. There is no separate push step and no unpushed local state (#416, #421).
- Approvals and review posts are pinned to the commit you reviewed, adding a pending-review comment refuses a moved head, and an approval that covers an older commit says so (#952, #1026, #1106).
- Resolving a thread in er resolves it on GitHub (#959).
- Comments you wrote on github.com can be edited and deleted from er (#1219).
- Every write to GitHub (comments, promoted notes, merge, close) goes to the PR on screen, and is refused when er cannot tell which that is (#1223).
- Rate limits: background calls stop until GitHub's reset time, back off after failures and are capped. You get one notice saying why (#1057, #1065).
- Fewer calls: list views fetch summaries only, a PR you return to is shown from memory, and an idle tab no longer re-reads its pending review in a loop (#1061, #1064, #1066).
- The desktop refreshes faster while focused and slower when hidden or when little API budget is left (#1077). "Copy GitHub usage" in the palette shows which calls used it (#1060).
- The sidebar highlights the PR you are viewing, and a PR you approved or merged leaves "To review" without waiting for the next list refresh (#1058, #1075).

### Desktop app
- The Overview fits narrow panes, uses wide windows, and its right panel can be hidden (#1069, #1071, #1125).
- Overview analytics: review numbers per repository (#1165, #1170).
- Settings → Projects is a list with one detail pane (#1072).
- **Tab keys.** ⌘W closes the review tab, ⇧⌘W closes the window, and Ctrl+Tab and Ctrl+Shift+Tab switch tabs (#1073).
- In the Tour, `]` toggles the right panel again; the next-section key is gone (#1068).
- Browser pane: icon toolbar, a native ⋯ menu, Copy annotations, Esc ends annotate mode, and Select All works again (#1067, #1070, #1079, #1081). Annotate no longer blacks out the page, and pages get a Safari user agent (#1062, #1063). The review browser was rebuilt for 1.0; see Review browser below.
- Fixes: the terminal prompt is no longer clipped, the top bar no longer overlaps itself, "Generate tour" works on PR tabs, opening the Tour no longer fails with "the tab changed while it loaded", and file links in a tour no longer open the system browser (#1074, #1082, #1083, #1084, #1109, #1105).

### Review browser
- **Pages are kept across dialogs.** On macOS a dialog, the command palette or a tab switch hides the page instead of closing it, so typed text, scroll and history survive. On Windows and Linux the page still reloads when a dialog closes, and the pane says so (#1228).
- **Back, Forward and Stop** follow what the page actually did, including redirects and failed loads, and the address bar shows the page that loaded, not the one that was asked for (#1227).
- **Popups open in your default browser.** A link that opens a new window, or `target=_blank`, opens there, and the toolbar says so. The app opens at most one a second per tab (#1227).
- **The annotation strip.** Click an element or drag a region on the page, then type the note in the strip under it. The page never sees your text. Notes are numbered, keep their number after others are deleted, and their markers follow the element as the page changes. A note is deleted from the Comments list only. On macOS, ⌘B, ⇧⌘B and ⇧⌘E are meant to work while the page has focus; this is not yet confirmed on a Mac (#1237, #1240).
- **Screenshots.** On macOS each note gets a picture of its target with its number, taken by the app with no screen-sharing prompt, shown in the strip before you save, with Recapture and Remove image. A picture is kept only if the page held still while it was taken. Windows and Linux save the note without one and say so (#1241, #1243).
- **Agents see the notes.** Copy as prompt and the export use one format for browser notes, and the new er-mcp tool `pr_browser_annotations` returns them with their screenshots (`include_images` turns them off) (#1238, #1239).
- **Old notes are imported once.** Notes from `ui-annotations.json` move to `browser-annotations.json` with their screenshots the first time a review opens. A damaged file stops writes and shows why in the Comments tab instead of being replaced. Back up managed storage first (#1235, #1242).
- On macOS the page's script is built to run where the page cannot reach it, so a page should not be able to read or fake your notes; this is not yet confirmed on a Mac. On Windows and Linux it runs in the page, and the strip says the page can fake a selection there (#1234, #1236).

### Terminal app
- `er` runs on the same review service as the desktop app. Every AI pick saves at once, and a failed commit, copy or tab load shows a message where the old app quit (#759, #763).
- Submit a review from the terminal: "Review and submit…" in the Git hub (`g`) lists the pending review's comments and submits it. On a line comment, Ctrl+T in the composer cycles the kind, including a comment for your pending review (#736).
- Editing a posted comment changes it on GitHub, in both apps. Before, only the local copy changed (#736).

### Repo setup
- `er setup` reads a repository's instruction files from the default branch and writes a repo profile, risk rules and memory entries. It names the files and the number of agent calls and asks first; `--yes` skips the question (#1203, #1208, #1211).
- Both apps offer setup once, suggest a re-run when an instruction file changes, and remember "Not now" across restarts (#1198, #1215, #1221).

### Memory
- Repo memory: short entries per repository that reviews and triage read as input (#1190, #1194).
- Repeated dismissals propose learned entries, which stay off until you enable them (#1199, #1207).
- A Memory page (`M` in the terminal, the Overview in the desktop) to add, edit, turn off and delete entries, and "dismiss and remember why" on a finding (#1204, #1205, #1216).

### PR bot
- A GitHub Action reviews each push to a pull request and posts Confirmed findings as line comments and one summary, edited in place on the next push. The same run is available as `er review --pr` (#1197, #1200). See `docs/guide/pr-bot.html`.
- The review job holds no GitHub token and posting runs in a second job (#1184). It never runs Deep (#1184, #1197). The example workflow skips pull requests from forks (#1200). The review job needs a Linux runner (#1210).

### Log and handoff
- The Log, a desktop view of review items and the commits between them in time order, each item with the code it was written against (#1202, #1209).
- Items are marked "changed since" when later commits change their lines, and the Comments tab filters by status (#1186, #1209).
- Copy as prompt puts the items you pick, with their code, on the clipboard (#1206).
- The Log links a commit to an item when an agent resolves it with that commit, or the commit has an `Er-Item:` trailer (#1214).

### MCP and skills
- `easy-review-mcp` and `@easy-review/skills` are 1.0.0. The MCP server runs on the review service, and from 1.0 its tool names, arguments and reply keys only grow (#802, #823).
- New `pr_items_get` lists your open notes, questions and AI findings on a branch. `pr_feedback_resolve` takes the fixing commit. A reply over 16,000 characters is refused (#1212).
- New `memory_get` and `memory_add`. An agent can only propose entries: they are marked as from an agent and stay off until you enable them (#1213, #1221).

### er Map
- New `tools/er-arch-map`: an extractor and a page that map a repository's parts and dependencies and check them against its `architecture.json` (#904).
- Hardened against untrusted repositories and imported files, with resolution, correctness and speed fixes (#1157, #1158, #1185, #1219).

### Security and privacy
- A review of a checked-out PR no longer runs code from that PR through agent settings, read-only asks cannot write on Claude, Cursor or Codex, and the unused browser proxy is removed (#1223).
- Pages in the review browser can send annotations and nothing else (#1174). Each page message is checked against the page that sent it, and on macOS pages hold no app permission at all (#1234, #1236).
- Claude diagram runs can only read. Diagrams and risk rules are refused on a custom agent CLI, which er cannot make read-only (#1105, #1219).
- Quitting er stops its agents. Claude, Codex and OpenCode get the prompt on standard input, so it does not show in the process list; Cursor and custom commands still take it as an argument (#1223).
- `install.sh` verifies checksums (#1223).

### Performance
- Desktop: scrolling no longer recomputes the whole diff each frame, view switches keep panels loaded, and Tour ↔ Diff switches reuse the loaded diff (#1054, #1056).
- Fixes for freezes from crafted PR text, slow `gh` calls, a busy terminal and very long lines (#1223).

### Storage and settings
- Every stored file carries its kind and version, and a file written by a newer build is not overwritten. Agent settings moved to `agents.toml` (#518, #520).
- Saving settings keeps keys in `config.toml` that this build does not know, and er names values it cannot read (#1126, #1218).

### Chores
- Removed the CRAP score tooling and its CI job for 1.0.0: the gate never ran in CI and the baseline never got under the threshold (ADR 0104).
- The `er-engine` crate is gone; its code lives in smaller crates (#918, #938, #963, #989, #1009).
- Code comments are removed and gated; the reasons live in ADRs (#848, #933).
- `just test` uses `cargo-nextest`: run `just install-deps` once (#1223).

# Easy Review v0.6.5

## In plain terms

- **What changed.** The desktop Overview gets Copy branch, Copy worktree and Copy PR link quick actions, every section can be folded, and file links open the diff (⌘-click opens the source). The right panel beside Tour and Diff gains a Diagrams tab. Once a review exists, the triage card shows the risk and next step from its open findings, such as "Fix 2 high findings".
- **What you need to do.** Nothing. `triage.json` is not rewritten; the regraded view is worked out from the open findings each time the app reads the review.

## What's Changed

### Features
- Overview quick actions: Copy branch, Copy worktree (⌘-click reveals it) and Copy PR link (⌘-click opens it), which the branch bar carried before the top bar replaced it. File links in Files changed, File risks and triage priority files open the diff on a click and the source on ⌘-click (#366).
- Every Overview section folds from a gutter chevron and remembers its state. Agent output moves to the bottom, folded by default. In the aside, Branch & PR sits under Reviewers and starts open; Checks and Files changed have a capped height and scroll (#366).
- Right panel: a Diagrams tab beside Tour and Diff. The palette's Diagrams item opens it there instead of switching to the Overview (#366).
- Triage card: once a review of the current diff exists, it shows the risk, the regraded priority files and the next step, derived from the open findings of every lens. ADR 0052 records why `triage.json` stays untouched (#366).

# Easy Review v0.6.4

## In plain terms

- **What changed.** Very large PRs can now be opened. Once a PR touched more than 300 files, GitHub refused to send its diff and the PR could not be opened. Easy Review now builds the diff from your local clone instead. "Generate tour" also works while a Deep review is waiting for you to confirm its cost; before, it failed saying a review flow was already running.
- **What you need to do.** Nothing.

## What's Changed

### Fixes
- GitHub: a PR that GitHub would not render (HTTP 406, such as one touching more than 300 files) could not be opened, refreshed or auto-triaged from a local clone. Easy Review now fetches the PR's base and head from origin and diffs them locally, the same way Files changed does, and falls back to a temporary clone when that is not possible (#363).
- Tour: a Deep review waiting for cost confirmation blocked "Generate tour" with "A review flow is already using this review bucket". A tour now prepares its own diff and writes only `tour.json`, so it neither waits for a review flow nor holds one up. ADR 0051 records why (#363).

# Easy Review v0.6.3

## In plain terms

- **What changed.** In the desktop app, comments, questions and notes hidden by an old "Hide all" setting can be shown again. The redesign in v0.6.0 removed every control for it, so anyone who had switched it on saw an empty diff with no way back. Settings → General now has a Diff display section with all the display options in one place.
- **What you need to do.** Nothing. If comments were missing from your diff, open the display menu and tick the kind you want, or turn off Hide all under Settings → General → Diff display.

## What's Changed

### Fixes
- Desktop: a stored Hide all choice from the old Comments panel hid every comment, question and note with no control to undo it. The display menu shows each kind unticked while Hide all is on and a click shows it again, it gains Resolved comments and Outdated comments rows, and the Comments tab names Hide all when it is the reason nothing shows (#360).
- Desktop: "All display settings…" in the display menu opened Settings → General, which had no desktop display settings. General now has a Diff display section for split view, wrap, line numbers, Hide all, each annotation kind, and resolved and outdated comments, bound to the same state as the display menu. The TUI's display settings stay separate (#361).

# Easy Review v0.6.2

## In plain terms

- **What changed.** Release plumbing only; the app is the same as v0.6.1. The `easy-review-mcp` npm packages publish again (npm was stuck on 0.5.9), and the desktop DMG is built and signed in CI along with the in-app update files.
- **What you need to do.** If you use `easy-review-mcp` through npm, update it to get everything since 0.5.9. Desktop apps from v0.5.11 on should offer this update from the sidebar pill; older ones need a manual download.

## What's Changed

### Fixes
- Release: npm publishing uses trusted publishing instead of a token that had expired, so every npm publish from 0.5.10 to 0.6.1 had failed (#359).
- Release: CI now has the Developer ID certificate, so it builds the signed DMG and the updater archive and `latest.json` instead of skipping them.

# Easy Review v0.6.1

## In plain terms

- **What changed.** In the desktop app, comments, questions and notes stay put again. On a normal working tab they showed up and then vanished, and promoting a finding to a comment did nothing, because the app never saved them. The "open in a new tab?" dialog's "don't ask again" box now remembers **Open here**.
- **What you need to do.** Nothing. Comments you added on v0.6.0 that vanished were never saved, so add them again. If you had ticked "always open in a new tab", the dialog asks you once more. Cmd/Ctrl-click or middle-click still opens a new tab.

## What's Changed

### Fixes
- Desktop: comments, questions and notes added on a working tab vanished, and promoting a finding to a comment did nothing. The app compared the branch name from the wrong field, so it took every write for a switched view and skipped it (#357).
- Desktop: the open-in-new-tab dialog's "don't ask again" box remembers "Open here" instead of "Always open in a new tab", and says that Cmd/Ctrl-click or middle-click opens a new tab. Ticking the box moves the highlight to "Open here". The choice uses a new saved key, so you are asked once more.

# Easy Review v0.6.0

## In plain terms

- **What changed.** The desktop app is redesigned around three review pages: **Overview** (what the PR is and what to look at), **Tour** (the change in reading order) and **Diff** (every file), switched with 1, 2 and 3. A new top bar and view bar replace the branch bar, the right panel splits into Findings, Risks and Comments, and most screens are restyled: the file list, comment and finding cards, the composer, the command palette, toasts, the side menu, the Inbox, Settings, the Arena and the verification results.
- **What you need to do.** Nothing. Update as usual; reviews, comments and settings carry over. Importance rules keep working as risk rules (foundational → high, isolated → low, normal → ai). The first time you edit a repo's rules, or an agent proposes rules for it, its `[importance]` table is converted to `[risk]` and removed, so going back to 0.5.x after that loses those rules (ADR 0048).
- **TL;DR.** A new review layout with an Overview page, a section-by-section Tour, a GitHub-style review popup, risk rules you edit in Settings, and faster switching between pages.

## Highlights

- **Overview page.** The PR description rendered like GitHub (images, alerts, task lists, tables, `<details>`), a Links section for preview, Linear and CI links, Triage takeaways, File risks, findings, the Tour sections, an activity timeline with bot comments rendered properly, and quick actions for Triage, AI review, Tour, Copy export, Export and Arena. New tabs open here.
- **Tour.** Each section starts with its own header and summary, the section list on the left expands the one you are reading, `]` jumps to the next section, `r` marks the current file reviewed, and file names in the tour text are links.
- **Diff.** A file rail with reviewed checkboxes and a Commits section, file headers with rename highlighting, a toolbar with Hide reviewed and line numbers, **Mark lines** to colour each line by the commit that introduced it, and hover rulers beside the code that list every file or section.
- **Reviewing on GitHub.** The Approve button became **Review**: your review request, your pending line comments, and Comment / Approve / Request changes in one popup. The comment box offers "Add single comment" or "Start a review" (ADR 0049).
- **Findings.** Resolve and Reopen findings (ADR 0047), one-click Ask AI, and Elaborate rewrites a question or note into a self-contained one. The redesigned verification results screen filters by kept, escalated, merged and dropped.
- **One rule set for importance and risk.** Each file takes the tier of its most specific rule; "ai" means the AI review rates it from what the code does. Edit the rules in Settings → Review (ADR 0048).
- **Faster page switching.** Moving between Tour and Diff reuses the loaded diff when nothing changed, and the Diff stays loaded behind the Overview (ADR 0050).

## What's Changed

### Features
- Overview / Tour / Diff review pages with 1/2/3 keys, a top bar (breadcrumb, Live state, running-AI pill and jobs panel) and a view bar (display menu, stale and local-branch banners) (#301, #323, #326, #334, #339).
- Overview sections: Triage takeaways, File risks, findings, Tour list, activity timeline with bot comments rendered as on GitHub, rich PR description, Links, reviewer comments popover (#331, #333, #337, #339, #344).
- Tour view with section headers, an accordion section list, `]` / `r` keys and narrative file links; tour sections carry a one-line summary (#319, #340, #342).
- Diff: file rail rows and filter, scope segment and Commits section, file card headers, diff toolbar, Mark lines, rulers in their own gutter (#306, #307, #312, #325, #336, #338, #342, #346).
- History opened from the PR diff lists the PR's commits, and "All changes" returns to the PR diff (#304).
- Display menu: Hide notes; the stale banner says how many commits behind the diff is, and inactive tabs show a stale dot; ⌘⇧C copies the review export (#301, #302, #303, #308).
- Comments and findings: restyled cards, composer and line-number click target, Resolve / Reopen for findings, one-click Ask AI, Elaborate rewrite (#305, #309, #310, #311, #328).
- **Send to agent** on notes: runs your configured agent CLI on the note as a tracked job that takes an agent slot and can be stopped (#328).
- Review popup with pending review comments, "Start a review" vs "Add single comment" (#341, #348).
- Right panel Findings / Risks / Comments tabs, with a reviewer filter on Comments (#327, #339).
- Risk rules: importance and risk merged into one declared rule system, editable in Settings (#320, #322).
- Restyled command palette with lettered menus, toasts, side menu groups, window tab strip, Inbox page with an open-in-new-tab dialog, terminal and browser panes, Settings, Arena and verification results (#313, #314, #315, #317, #318, #321, #322, #316, #329).
- Export view redesign with per-item picks and Copy export (#303).
- "Run standard instead" for a Deep review waiting on confirmation; per-line commit attribution (#338). The Overview's AI review button runs the same review flow as ⌘K → a → r (#349).
- Close the Inbox with Esc or a second click (#350).

### Fixes
- Local commits showed 0/0 lines changed in the commit list (#297).
- A seeded arena run could read Complete before its verdicts were written (#351).
- Inside the side menu's To review group, rows show the CI status instead of repeating the "review" tag (#350).

### Performance
- Tour ↔ Diff switches reuse the loaded diff when its inputs are unchanged: 110 ms → under 1 ms on a 400-file diff, and no `gh pr diff` call when switching between a PR's Tour and its PR diff. Overview → Diff keeps the Diff mounted: about 100 ms → 33 ms (#347).
- Commit selection no longer blocks the UI (#304).

### Chores
- Shared colours for notes, questions, comments, findings and commits across the TUI and desktop; in the TUI, comments turn from cyan to blue (#298).
- GitHub PR metadata: opened date, review requests, commit count, check durations (#299, #324).
- Formatting fix for CI (#343).

# Easy Review v0.5.11

## In plain terms

- **What changed.** The desktop app can update itself again. v0.5.9 and v0.5.10 trusted an updater key that no release was signed with, so every in-app update failed. v0.5.11 trusts the key releases are signed with.
- **What you need to do.** On v0.5.9 or v0.5.10, download `Easy.Review_0.5.11_aarch64.dmg` from this release and install it over the old app, once. Your current app can't verify this update, so it can't install it for you. From v0.5.11 on, updates install from the sidebar pill.

## What's Changed

### Fixes
- The desktop updater trusts the key that signs releases (#296).
- `scripts/tauri-sign-release.sh` drops an updater archive signed by any key other than the one in `tauri.conf.json`. A release signed with the wrong key ships without `latest.json`, so installed apps never download an update they would reject (#296).

### Chores
- CI refreshes apt package lists before installing the Tauri libraries, and fails early when the install or restored cache comes back empty (#295).

# Easy Review v0.5.10

## In plain terms

- **What changed.** A single **Review** action in the desktop and the TUI now runs triage, the general and expert finders, and verification on one captured diff, and shows each agent's stage, model and state while it runs. Quick and Standard reviews verify their findings automatically; Deep shows its estimated cost and asks before it starts. Reviews also read the repository's `REVIEW.md` from the base branch, and a PR blocked by a rule you are allowed to bypass can be merged from the merge box.
- **TL;DR.** One Review button with live progress, `REVIEW.md` rules in every review prompt, bypass-and-merge in the merge box, and faster Claude agent startup.

## Highlights

- **One Review action with progress.** Review picks its depth, runs every stage against the same diff and review bucket, and lists each task with its purpose, provider and model, queue state, failures and Deep round. Review-only model groups default to Haiku for fast work, Sonnet for ordinary work and Opus for Deep and arbitration; standalone actions keep the selected default model. Evidence of sensitive code adds the security lens. It works on a PR that is not checked out: the agents run in the main checkout and read the PR's code from `refs/er/pr/<N>/head` (ADR 0044, ADR 0045).
- **`REVIEW.md` from the base branch.** `er` reads `REVIEW.md` at the repository root and in the ancestor folders of changed files from the base ref, never from the PR head, so a PR cannot rewrite the rules it is reviewed against. Review, expert, triage, Professor and validate prompts point at it, and arena round 1 and the arbiter get its text inline. A read failure skips the file and the review still runs (ADR 0046).
- **Bypass rules from the merge box.** When a PR is blocked and GitHub says you can bypass, a red checkbox enables a red merge button that runs `gh pr merge --admin`, still pinned to the reviewed head. A base with a merge queue never offers it, and a failed lookup hides it.

## What's Changed

### Features
- **Review flow** in the desktop and TUI, with model groups, per-task progress, read-only verification history and provider provenance that survives verification and acceptance (#281).
- **Review on a PR with no checkout.** Every stage gets a note naming the PR's head ref and how to read it; staged and unstaged reviews still need a checkout (#291).
- **`REVIEW.md` from the base branch**, written to `review-md.md` in the review bucket and carried by the MCP kit as `review_md_path` (#292).
- **Bypass rules and merge** from the merge box (#270).

### Performance
- Claude agent spawns skip the user's MCP servers and skill listing (`--strict-mcp-config`, `--disable-slash-commands`): 2–4 s less startup and about 20k fewer prompt-cache tokens per run (#278).
- Card AI (Ask AI, Validate with AI) returns as soon as Claude prints its result, without waiting 0.6–2.3 s for the CLI to exit (#279).

### Fixes
- The Guide rail renders pillar descriptions as markdown, so inline code shows as code (#269).
- The npm launcher no longer finds and runs itself when the platform package is missing; it stops with an error naming the missing package (#265).

### Chores
- `er-mcp` ships only through npm; the launcher's GitHub download fallback is gone, and `er uninstall` removes its old cache (#265).
- CI caches the Tauri apt packages, runs only the jobs a PR touches, and runs the npm launcher's tests (#271, #265).
- `just install-deps` installs the locked workspace and desktop dependencies (#281).

# Easy Review v0.5.9

## In plain terms

- **What changed.** Easy Review now updates itself. The terminal's top bar shows `↑ vX.Y.Z · er update` when a newer release is out, and running `er update` downloads that release, checks it against the release's `SHA256SUMS`, and swaps it in for the running binary. On the desktop, the update pill above Settings downloads the signed release, verifies it, installs it, and relaunches the app. The triage card now leads with pills — risk, reach, whether a guard holds, confidence and files changed — and keeps its reasoning (verdict, priority files, reach detail, first impression) in rows that open on a click.
- **TL;DR.** In-app updates in both front ends, and a triage card that shows its signals first and its reasoning on request.

## Highlights

- **`er update` swaps the TUI binary for the latest release.** It downloads this platform's archive (`er-aarch64-apple-darwin.tar.gz`, `er-x86_64-apple-darwin.tar.gz` or `er-x86_64-unknown-linux-gnu.tar.gz`), verifies the archive against the checksum listed in the release's `SHA256SUMS`, and renames the new binary over the running one. Two cases refuse: a binary under `~/.cargo/bin` or a `target/` directory, where a release binary would silently replace a source build — it names the matching `cargo install` command instead — and a platform with no prebuilt archive. The status-bar check asks the same question, so a cargo-installed or locally built `er` sees no hint and no request goes to GitHub. The check runs off the render thread and reuses its answer for six hours from managed storage; offline or rate-limited, it stays silent.
- **The desktop installs its update from the sidebar pill.** The pill above Settings reads **Update to vX.Y.Z** and downloads, verifies and installs the release, then relaunches — showing Checking…, Downloading… 42%, Installing… as it goes and staying disabled while it works, so a second click cannot start a parallel install. A failure, including a release with no signed archive, leaves the pill reading **Update failed — open release**, and the next click opens the release page. Updates are verified against a minisign key compiled into the app, so the key cannot be rotated without a manual reinstall; desktops built before this release have no updater, and their first update is a manual download (ADR 0043).
- **The triage card shows its signals first.** Risk, reach, a guard, confidence and file count render as a row of pills, tinted by what each word means: a `broad` reach warns while an `isolated` one reads as safe, and `guarded` reads as good. The reasoning sits below in up to four rows — Verdict, Priority files, Reach, First impression — each collapsed to a one-line teaser (the rationale's first line with its markup stripped, the top priority file and why, the reach reason or first touch point) and opened by a click. Priority files keep their one-click jump into the diff.

## What's Changed

### Features
- **In-app updates in both front ends** (ADR 0043). `er update` for the terminal and the updater pill on the desktop, each fetching for itself — release assets are public downloads that need no `gh` login — while `er-engine` holds only the decisions: version order, archive naming, the checksum match and the atomic swap. The TUI's check cache is written atomically, so two `er` instances starting at once cannot tear it, and the desktop's release check shares the engine's version comparison.
- **Triage card pills and rows.** Risk, reach, guard, confidence and file count as tone-tinted pills; Verdict, Priority files, Reach and First impression as collapsed rows with one-line teasers. A signal the triage did not record gets no pill, and a guard counts only with the line where it is checked (ADR 0039).
- **Releases carry what the updaters read.** Every release attaches `SHA256SUMS` for `er update` and, when the signing key is configured, the signed updater archive plus `latest.json` for the desktop. The release job fails when the tag disagrees with the version in `Cargo.toml` or `tauri.conf.json`, since both updaters compare the tag with the version compiled into the app, and a missed bump would offer the same update forever.

### Chores
- GitHub releases no longer attach `er-mcp` archives. npm installs the MCP server from the platform packages, and the tarball was the launcher's last-resort fallback.

# Easy Review v0.5.8

## In plain terms

- **What changed.** The Claude model list offers Haiku 5.5 in place of Haiku 4.5. The model lists in Settings and the ⌘K picker now always match the models Easy Review ships, in the shipped order, with current prices and labels. Before, each config kept a copy of the models from the release that first saved it.
- **TL;DR.** Haiku 5.5 replaces Haiku 4.5, and the model list follows each release.

## What's Changed

### Fixes
- AI: the Claude preset `haiku-4.5` (`claude-haiku-4-5-20251001`) is replaced by `haiku-5.5` (`claude-haiku-5-5`). v0.5.7 said Haiku 4.5 was still the newest Haiku; that was wrong. Like Haiku 4.5, the preset offers no effort levels.
- AI: the shipped model catalog now owns its preset models (ADR 0042). Each load builds them from the catalog, and saving no longer writes them into `config.toml`, so new models, prices, labels and order reach existing configs. Your own models are kept and listed first. A preset you save from Settings is marked `edited` and kept as you wrote it. One-time effect: a preset you hand-edited before this release is reset to the shipped version, because old configs cannot tell an edit from an untouched copy.

# Easy Review v0.5.7

## In plain terms

- **What changed.** The Claude model list offers Sonnet 5.5 in place of Sonnet 5, and it is the default model. Sonnet 5.5 costs the same as Sonnet 5. If your saved settings still pick Sonnet 5, they move to Sonnet 5.5 the next time the app loads.
- **TL;DR.** Sonnet 5.5 replaces Sonnet 5.

## What's Changed

### Features
- AI: the Claude preset `sonnet-5` (`claude-sonnet-5`) is replaced by `sonnet-5.5` (`claude-sonnet-5-5`), which is also the new catalog default. A saved default of `sonnet-5` or `sonnet-4.6` moves to `sonnet-5.5`. Haiku stays on Haiku 4.5, which is still the newest Haiku.

### Fixes
- Release: the release workflow uploaded each `er-mcp` archive twice in parallel, which could fail Create Release and skip the npm publish. Each archive is now uploaded once.

# Easy Review v0.5.6

## In plain terms

- **What changed.** Claude Code shows the Easy Review MCP tools again. Before, it connected to `easy-review-mcp` but listed no tools, with "tools fetch failed" and an error about `ttlMs` and `cacheScope`.
- **TL;DR.** A hotfix for Claude Code seeing no Easy Review MCP tools.

## What's Changed

### Fixes
- MCP: protocol 2026-07-28 requires `ttlMs` and `cacheScope` on a `tools/list` result, and the reply from `er-mcp` had neither, so Claude Code rejected the whole tool list. `er-mcp` now sends both (fresh for 0 ms, private scope).

# Easy Review v0.5.5

## In plain terms

- **What changed.** The desktop Branch panel can merge a PR, update its branch, close or reopen it, mark it ready or draft, and delete or restore its branch, without opening GitHub. Markdown files get a Side by side view: the raw lines on the left, where line comments still work, and the rendered document beside them. A changed image file now shows the image instead of "No changes". The desktop also opens on a fresh install with no repo, and the line-number gutter widens for long files.
- **TL;DR.** GitHub merge actions in the Branch panel, side by side Markdown, image diffs, and a desktop that opens with no repo.

## Highlights

- **GitHub actions in the Branch panel.** The GitHub card gains the actions from GitHub's PR page: merge, update branch, delete or restore the head branch, close/reopen, and ready/draft. Merge, close and delete ask twice. A merge is pinned to the head commit of the diff you reviewed, so commits pushed after you loaded it are never merged unseen. The head branch is deleted through `git/refs`, and only while it still points at the PR head. An action is refused if the active tab moved to another PR while a confirm was open. Repo merge settings, merge-queue presence and branch existence are cached, so the 30s status poll does not multiply `gh` calls (ADR 0040).
- **Side by side Markdown.** Markdown files switch between Raw, Preview and Side by side from the file header. Side by side keeps the raw diff rows on the left and places each rendered block beside the lines it came from.
- **Highlight to comment in Preview.** In Preview, highlight words in a Markdown or text file to open a composer under that passage. The highlighted words are saved as a quote at the top. A question or note can go on any line, including lines the diff does not show. A GitHub comment is offered only when the passage is on diff lines. Saved questions, notes and comments show under the blocks they refer to (ADR 0041).
- **Image files render in the diff.** The desktop shows png, jpg, gif, webp, avif, bmp, ico and svg files as images. A changed image used to show "+0 -0" and "No changes". A modified image shows Before and After panes, an added one shows the new file, and a deleted one the old file. An SVG keeps its text diff, with the rendered image above it, and is drawn through an `<img>` element so scripts inside it never run. Click an image to view it full screen, where ←/→ switches between Before and After. Images over 8 MiB show an error. In a remote PR review only the new side shows, because the old file is not available locally. The TUI is unchanged.

## What's Changed

### Features
- MCP: `pr_feedback_resolve` resolves a question or note thread. `er-respond` resolves a note once its change is made and replied to, so finished notes stop showing in the app. Findings stay the reviewer's to dismiss.

### Fixes
- Desktop and TUI: a change to `notes.json` made outside the app, such as an agent resolving a note, was not picked up until restart. Notes now reload like questions do.
- Desktop: a fresh install launched from Finder, with no repo and no saved project, exited before any window appeared. It now opens the welcome screen. The placeholder tab is never saved, so the next launch does not restore it.
- Desktop: App settings and Uninstall, opened from the welcome screen, were hidden behind it. The welcome screen now closes when you open them.
- Desktop: the line-number gutter was a fixed width, so four- and five-digit line numbers ran into the add/delete bar. It now widens to fit the largest line number in the diff.
- Desktop: the stack dropdown was cut off in a narrow right panel. It is now positioned to the button and kept inside the window, and it is hidden on PRs that are not in a stack.
- Desktop: file and hunk headers were measured a few pixels short, which put anything placed from row positions up to 11px off near the top of a file.
- Desktop: the welcome screen no longer shows the `b` annotate tip.

# Easy Review v0.5.4

## In plain terms

- **What changed.** The desktop app opens from Finder again when the repo it last had open has been moved or deleted. Before, it quit at once with no window and no error.
- **TL;DR.** A hotfix for the desktop app not opening from /Applications.

## What's Changed

### Fixes
- Desktop: a launch from Finder or the Dock starts outside any repo, so the app opens the active saved project. When that project's folder no longer existed, startup exited before a window appeared. It now uses the first saved project whose folder is still on disk.
- Docs: the install guide and README no longer describe self-signing or right-click opening, since the DMG ships notarized.

# Easy Review v0.5.3

## In plain terms

- **What changed.** The line count separates code from tests, lockfiles, generated files and docs, and stays the same when you filter the file list. Triage now says how far a change reaches into existing code, and whether a feature flag or config switch guards it. Markdown and text files in the desktop can switch from the diff to a preview of the whole document, mermaid diagrams included. Recently Merged pages past five PRs, the Local Branch | PR Diff switcher is always visible, and PR Diff works on a stacked PR whose base branch was deleted.
- **TL;DR.** A code-only line count, reach in the risk assessment, document previews with diagrams, and PR Diff on a deleted base.

## Highlights

- **Code-only line count.** The desktop header and the TUI top bar show `+1232 −324 · code +610 −140`. The `code` pair is hidden when it equals the total. The engine sums the whole diff, so a filter or search no longer shrinks the totals. Clicking the `code` pair filters the list to `kind:code`, the files the count sums. `kind:` is a new filter rule (`kind:test`, `-kind:generated`). A new per-repo `[file_kinds.<repo>]` table in the global config corrects the built-in classification for a project's own paths, with kinds `production`, `test`, `storybook`, `generated` and `docs`.
- **Reach in the risk assessment.** Review and triage runs write `change-facts.md`: new code files, edited or deleted existing files, and each one's declared importance. Triage records `reach` (`isolated`, `contained` or `broad`), the touch points in existing code, and an optional guard. A guard counts only when it comes with the `path:line` where it is checked. The general review weighs reach into each file's risk reason. The TUI triage panel and the desktop Triage card both show it. Older `triage.json` files load without a Reach block (ADR 0039).
- **Document previews.** Markdown and text files switch between Raw and Preview from the file header or the sticky header. Preview shows the complete resulting document, or the old one for a deleted file, in unified, split and Guide layouts. Each review remembers your choice per file through refreshes. Markdown renders with GFM and is sanitized: only HTTP(S) links and HTTPS images are kept. Reads are capped at 1 MiB, must be valid UTF-8, and stay inside the checkout.
- **Mermaid diagrams in previews.** A top-level ` ```mermaid ` block in a Markdown preview is drawn as a diagram in the app theme, using the same strict renderer as review diagrams. A block nested in a list or a quote stays code.

## What's Changed

### Features
- Desktop: Recently Merged shows five PRs and adds "Show more", up to 25.
- Desktop: the Local Branch | PR Diff switcher is always shown. A side you can't use is greyed out with the reason as a tooltip, and the active side stays highlighted.

### Fixes
- PR Diff failed on a stacked PR whose base branch was deleted after it merged (`couldn't find remote ref`). It now asks GitHub for the PR's base commit and pins it under `refs/er/pr/<n>/base`, and the base label still shows the branch name.
- Desktop and TUI: the line count no longer changes with the file filter.

# Easy Review v0.5.2

## In plain terms

- **What changed.** Stacked PRs show up where they were missing. My PRs lists every open layer of a stack, grouped and indented, and a remote PR tab shows its stack in both the TUI and the desktop. Saved and recent PRs that never finished loading now open. PR-list refreshes go back to one `gh` call in the common case.
- **TL;DR.** Stack fixes for My PRs and remote PR tabs, no more stuck "Loading diff…", and less pressure on the GitHub rate limit.

## Highlights

- **Every stack layer in My PRs.** The PR list was the newest 100 PRs in any state, so in a busy repo the oldest open PRs, often a stack's lower layers, dropped out. It now fetches every open PR (up to 200) plus the 50 newest closed or merged ones. My PRs groups stacks bottom layer first, each layer indented under the PR it is based on, built from refs the list already carries.
- **Stacks on remote PR tabs.** `gh stack view` only reads the checked-out branch, so a tab without a checkout showed no stack, and in the TUI hub the section vanished. Such a tab now rebuilds its stack from the repo's open PRs by following base and head links, feeding the same rows as `gh stack view`. With a checkout, `gh stack view` stays the source, since it knows merged layers and `needs rebase`.
- **Fewer `gh` calls per refresh.** The closed list is re-fetched only when an open PR has left the open list, when it has never been fetched, or after 15 minutes. A failed closed call keeps the cached entries, so only a failed open call fails a repo's refresh.

## What's Changed

### Fixes
- Desktop: saved and recent PRs opened as `pr/<N>` placeholder tabs stayed on "Loading diff…", because tabs were keyed by branch and the rename dropped every later poll. PR tabs are now keyed by PR number.
- Desktop: open stack layers missing from My PRs in repos with more than 100 recent PRs.
- TUI and desktop: remote PR tabs show their stack, and picking a layer on a remote tab opens it as a remote PR.
- TUI: pressing `o` on a remote PR tab before its head branch loaded showed "Not available" and never retried. The hub now shows "Loading stacked PRs…" and fills in once the head lands.
- A PR from `main`, `master`, `develop` or `dev` is never treated as a stack parent, so main-based PRs do not nest under a release PR.
- PR-list refreshes run one `gh pr list` per repo in the common case.

# Easy Review v0.5.1

## In plain terms

- **What changed.** The model pickers are current again. Claude offers Fable 5.1, Opus 5.5, Sonnet 5 and Haiku 4.5; Codex offers the GPT-6 family, and **Refresh models** now asks the Codex CLI what it has. Picking a provider, model or effort in desktop Settings keeps your place on the page. Settings is split across more tabs, so General no longer holds everything. Opening a PR from a notification is as fast as opening it from the sidebar. Lint is now a gate that only tightens, and paying its baseline down to zero fixed several panics on multi-byte and CRLF diffs.
- **TL;DR.** New Claude and Codex models, a Refresh that works for Codex, Settings that stays put, fast notification opens, and fewer crashes on unusual diffs.

## Highlights

- **Refresh models works for Codex.** Refresh only runs for a provider that has a command to list its models, and neither Claude nor Codex had one, so clicking it did nothing for the two providers most people use. Codex now lists through `codex debug models`: the models Codex hides from its own picker stay hidden, and each listed model keeps the effort levels Codex reports for it. The Claude CLI has no listing, so Claude's models are the ones the release ships, and Refresh says so instead of doing nothing.
- **Current Claude and Codex presets.** Claude gets Fable 5.1 and Opus 5.5 in place of Fable 5 and Opus 5. Codex gets GPT-6 Astra, Sol and Luna, keeps GPT-5.6 and GPT-5.5, and drops GPT-5.4, GPT-5.4 Mini and GPT-5.3 Codex Spark, which Codex itself no longer lists. Prices follow the providers' current rates: Fable was listed at half its real price, and the GPT-5.6 rows still carried launch prices.
- **Retired presets leave saved configs.** A saved config keeps every preset it ever merged, so dropping one from the catalog never reached existing users. Retired presets are now removed from the loaded config, and a default that pointed at one moves to its successor on the same tier (Fable 5 → Fable 5.1, Opus 5 → Opus 5.5, GPT-5.4 → GPT-5.6 Terra). Before, a retired default fell back to Sonnet 5.
- **Settings keeps your scroll position.** Every provider, model or effort pick reloaded the page through the loading skeleton, which rebuilt the scrolling area at the top and threw you back to the start of Settings. The skeleton now shows only on first open.
- **Settings tabs.** General, AI, Review, Projects and Terminal. AI holds the AI Hub card, the agent command and the concurrency caps; Review holds the review commands and file importance. A section without a tab lands on General, so a new setting cannot go missing. The TUI's settings are unchanged.
- **Notification opens take the sidebar's fast path.** Opening a PR from the inbox was often slow or broken while the same PR opened instantly from the sidebar. The PR list cache is keyed by the remote as written (`VilfredSikker/easy-review`) and inbox targets carry the lowercased slug, so every mixed-case repo missed the cache and fell back to `gh pr view` with `main` guessed as base. The lookup is now case-insensitive, remote-only projects open as remote PR tabs, and the open cache is warmed when the notification dialog opens.
- **Lint is a ratcheted gate** (ADR 0038). desktop-ui gains ESLint and Rust runs clippy's pedantic group through `er-lint-gate`, with per-file budgets that may only fall. Both baselines were then paid down to zero, and the rules found real bugs on the way, listed under Fixes.

## What's Changed

### Features
- Codex model discovery through `codex debug models`, with hidden models filtered and per-model effort levels kept. Codex's `ultra` effort is left out: it delegates to subtasks, so it means something different from the shared low → max scale.
- Claude presets: Fable 5.1 and Opus 5.5. Codex presets: GPT-6 Astra, Sol and Luna.
- Desktop Settings splits into General, AI, Review, Projects and Terminal tabs.
- The review card can validate general review findings as well as expert ones, and a stale checklist can rerun the review. Repeat runs are disabled while one is active.
- File risks sort accessibly and only navigate to files in the current diff.
- Inbox items prefetch when the notification dialog opens, reusing the sidebar's local and remote prefetch.

### Fixes
- Opening a PR from a notification now hits the PR cache for mixed-case repos, opens remote-only projects as remote PR tabs, and shows the same "Opening…" overlay as the sidebar.
- `parse_diff_headers` drifted on CRLF offsets, which panicked or silently dropped file sections.
- Arena stderr truncation, `diff --git` path parsing and the TUI's `parse_hex_color` panicked on multi-byte text.
- Custom diagrams were always rejected as missing their prompt, because `DiagramsCard` sent `custom_prompt` where the command expects `customPrompt`.
- Migrating a retired preset ID keeps a custom model configured for that provider.
- **Refresh models** reported nothing when it failed; each provider's failure now shows as a toast, and a provider with no listing says so.
- Picking a provider, model or effort in desktop Settings no longer scrolls the page to the top.
- Retired presets are removed from saved configs on load, and a retired default moves to its successor instead of the catalog default.
- Model prices: Fable 5.1 at $10 / $50 per million tokens (Fable was listed at half), and GPT-5.6 Sol, Terra and Luna at OpenAI's current rates.

# Easy Review v0.5.0

## In plain terms

- **What changed.** Expert findings get a second opinion. Triage picks the lenses and the experts run as before, then one arbiter pass reads the hunks those findings point at, merges the ones describing the same issue, regrades confidence, and drops the claims it judges wrong — for one agent call per pass, however many experts contributed. A finding now records which lens raised it separately from what kind of defect it is, so a row reads `reliability, security · correctness` instead of filing the defect kind under the producer's name. Stacked PRs are readable from the `gh stack` extension in both front ends. The comment composer sits under the lines you selected rather than floating over them. Behind the app, the internal documentation was rebuilt around why, after an audit found 39% of its checkable claims wrong.
- **TL;DR.** Arbiter-validated findings, stacked PRs, a composer that stays out of the way, internal docs that no longer restate the code.

## Highlights

- **An arbiter pass over the experts.** Five experts noticing the same missing check used to give you five rows, each carrying a confidence number it assigned to itself. Findings that share a content-addressed id now merge outright, and near-duplicates — same file, lines within 5, title Jaccard at or above 0.78 — collapse to one survivor. The survivor takes the worst severity in its group and records every raiser, so collapsing cannot quietly downgrade a claim, and the others stay as `merged_children` rather than being discarded.
- **The arbiter reads the code it is judging.** A prompt carrying only the findings asks it to rule on claims about code it cannot see, and dropping one on that basis is exactly that judgement. The hunks the findings anchor to now ride along. Cost stays proportional to the number of findings rather than the size of the diff: N findings anchor to at most N hunks whether the change is 50 lines or 5,000.
- **Verdicts apply on load.** They live in `arbiter.json` and are overlaid at load time, which keeps `review.json` at its three writers (ADR 0001) and makes a re-run idempotent. A verdict whose `diff_hash` is not the review's is ignored, because grading a diff that has since moved is the same theatre as gating on an unverified self-report. Drops, merges and regrades are counted under the findings header in the TUI and above the list in the desktop — a list that is quietly shorter is how people stop trusting it.
- **Lens and category are separate fields.** `Finding.category` had been holding a defect kind, a lens id, or a producer name depending on which loader wrote it, and the expert merge overwrote it with the expert id — so an expert that classified a finding as a correctness issue had that classification replaced by its own name. `lens` says who produced it; `category` says what kind of defect it is.
- **Stacked PRs.** Stack membership, order and per-layer state come from the `gh stack` extension rather than a PR chain re-derived from branch metadata. The TUI lists the layers in the Open hub; the desktop puts a stack control on the branch card and fetches the layers only when the dropdown opens. Because `gh stack view` reads the checked-out branch, the cache is dropped when the branch changes.
- **The composer moved below the lines.** It floated at a computed offset over the diff, covering the lines it was commenting on and everything after them, and on diffs with inline threads the offset drifted far enough to put the card above the selection. It now renders in flow under the row carrying the last selected line, with its measured height reserved in the row geometry so scroll math, jump-to-row and the container height stay in step.
- **Internal docs rebuilt around why.** An audit checked 1,009 claims and found 385 wrong or partly wrong. The failures clustered in enumerations, file tables, module inventories and type lists; the rationale sections held up. The prose that restated the code is gone — `CONTEXT.md` now defines 22 project terms, `docs/adr/` holds 30 decisions, and `CLAUDE.md` went from 194 lines to 100. `scripts/docs-check.sh`, wired into `just lint` and `just ci`, verifies that every file and symbol those docs cite still resolves.

## What's Changed

### Features
- **Validate findings.** One arbiter pass over the expert sidecars, merging duplicates and regrading confidence without running a debate. It returns nothing when the experts produced nothing, so the entry point can say so rather than start a run that would rule on an empty set. The arbiter waits for a global agent slot like any reviewer, so N seeded runs cannot start N arbiters at once.
- **A merged finding carries every lens that raised it.** `Finding.raised_by` is that set; `lens` still names the one the finding is filed under, and readers that need the producers ask `raisers()`, which falls back to `[lens]` for a finding written before the field existed. The desktop row says "raised by …" when more than one lens contributed.
- **Findings go stale individually**, from the text of the line they anchor to, rather than by whole file — editing one line no longer marks every finding in a 600-line file suspect. The file-level set stays; the two answer different questions and appear in different places.
- **Stacked PRs**, read from the `gh stack` extension — TUI Open hub rows and a desktop stack control on the branch card.
- **A cancellable agent-run primitive.** The child, its process group so grandchildren die too, and a cancel flag the worker polls so it never writes a result for a run the user stopped. Nothing calls it yet; the migrations, arena consolidation and the stop control come next.

### Performance
- Instrument the agent runner for wall-clock measurement, under `ER_AGENT_TIMING=1`. The marks themselves are unconditional, so an instrumented and an uninstrumented build cannot report different numbers, and slot waits are recorded inside `SlotPool::acquire`, which covers all six spawn paths by construction rather than at each spawn site.
- Skip annotating and hashing the diff when the artifacts are already current — the markers now record the raw hash they were derived from, so one hash proves both current. Removes a full string build and two SHA-256 passes from every AI command whose diff has not changed.
- Sort files by mtime from the refresh cache instead of statting twice per comparison, which was roughly 9,000 syscalls for a 500-file diff.
- Skip the AI sidecar reload when nothing relevant moved.

### Fixes
- **Subprocess output past the pipe buffer no longer deadlocks.** The bounded runner drained stdout and stderr only after the child exited, so a child writing more than the pipe buffer (~64 KB) blocked in `write`, never exited, and had a working command killed at the 10s budget. `gh pr diff` lost this race on every large PR and surfaced it as `Failed to run gh`. Both pipes are now drained on their own threads from the moment the child starts, and `model_discovery::run_models_command`, which carried the same loop, uses the shared runner.
- **Import the Developer ID certificate before signing the DMG.** The signed-DMG job had failed on every release since it was added: it passed `APPLE_SIGNING_IDENTITY` to a script that looks the identity up with `security find-identity`, and a fresh runner's keychain is empty. The build and CLI-install steps are now gated on the certificate secret, so a missing one publishes the TUI and MCP binaries instead of spending ten minutes compiling and then dying at the last step.
- **The comment composer renders below the selected lines.** Focus is requested once per selection through a store flag the card consumes, so a remount when the anchor row scrolls out of the render window no longer pulls the diff back to the comment.
- **Triage's two free-form risk strings become `RiskLevel`**, so an unexpected adjective degrades one value rather than discarding the whole verdict.
- Carried through the docs rebuild: four stale user-facing pages (a per-repo config file and a deep-merge that do not exist, a lazy-parse trigger given as ~5,000 lines when it is a byte threshold, a landing page naming the wrong settings key) and seven false statements inside ADRs, each verified against the tree before being corrected.

### Chores
- Remove `agent_runtime.rs` (1339 lines), which nothing in the workspace called, and the storage migration helpers that were reachable only from each other — the documented one-time migration from repo `.er/` never ran. Four tests went with their only caller; none was weakened or skipped.

# Easy Review v0.4.18

## In plain terms

- **What changed.** Drag-and-drop works again — reorder projects and sidebar sections, and drag tabs in the tab strip. Picking a subdirectory as a project no longer creates a phantom project that swallows the real repository's notifications. A failed signed DMG build no longer blocks a release.
- **TL;DR.** Dragging works, no phantom projects, releases publish without a DMG.

## Highlights

- **Drag-and-drop restored.** Tauri's OS drag-drop handler claimed every drag before the page could see it, so nothing in the window was draggable — the sidebar reordering shipped in v0.4.17 included. Handing drags back to the webview fixes project and section reordering and tab dragging together.
- **No phantom projects.** Folders register as the repository that contains them. A crate directory such as `crates/er-desktop` used to register under its own name, pick up the real repository's remote, and then collect that repository's PRs and notifications — whose **Open** failed with `Project not found`.
- **Releases survive a DMG failure.** A missing or failed signed DMG build no longer takes the release down; the TUI and MCP binaries publish either way.

## What's Changed

### Fixes
- Desktop: drag-and-drop works again anywhere in the window — reordering projects and sidebar sections, and dragging tabs in the tab strip. Tauri's OS drag-drop handler was claiming every drag, so the webview never saw one.
- Desktop: picking a subdirectory in the project folder picker no longer registers a phantom project. A crate directory such as `crates/er-desktop` was registered under its own name, picked up the real repository's remote, and then collected that repository's PRs and notifications — whose "Open" failed with `Project not found`. Folders now register as the repository that contains them, and a notification whose project has since been deleted reopens against the matching repository instead of erroring. Those notifications were also missing from the inbox's per-project filters, since they claimed a project no longer in the list.
- CI: a missing or failed signed DMG build no longer blocks the release, so the TUI and MCP binaries still publish.

# Easy Review v0.4.16 – v0.4.17

## In plain terms

- **What changed.** Two releases share this section: v0.4.16 brought the optimistic desktop actions, the cheaper comment writes, and the review-export handling rules; v0.4.17 added sidebar section reordering, diagram zoom and pan, the inbox PR-open fix, and a signed + notarized DMG in CI.
- **TL;DR.** Optimistic desktop actions and handling rules (v0.4.16); reorderable sidebar, zoomable diagrams, signed DMG (v0.4.17).

## Highlights

- **Reorderable sidebar.** Drag section headers (Saved, Tracked, My PRs, To Review, Recent, Recently Merged) to reorder. Order persists in localStorage across all projects and sessions. (Dragging itself only works from v0.4.18 — see above.)
- **Diagram zoom & pan.** Ctrl/Cmd+scroll zooms centered on cursor, drag pans, double-click resets. Floating zoom controls show current percentage (0.5x–3x).
- **Inbox PR open fix.** Opening a notification's PR builds a hint from the cached PR list, so it takes the same fast path as sidebar opens instead of stalling on the async-miss worker.
- **Signed + notarized DMG.** Release CI produces a signed and notarized macOS DMG via `tauri-sign-release.sh` using Apple signing secrets.

## What's Changed

### Features
- Desktop: inbox mark-read / clear, PR pin / unpin, PR ignore / unignore, and the finding-thread actions (remove thread, promote to comment, reply, delete AI response) now paint immediately and confirm in the background, rolling back only on error. Their handlers run off the main thread and answer with a chrome-only snapshot instead of rebuilding the whole diff.
- Desktop: deleting, editing, resolving and promoting comments, notes and questions no longer re-read every review sidecar; each write produces one snapshot instead of two, and GitHub deletions of pushed comments run off the app lock. A write attempted while a view switch is in flight now shows a toast instead of silently doing nothing.
- Open every markdown review export with a **Handling rules** preamble so a pasted export states how to act on each item type.
- Sidebar: drag-to-reorder sections with persisted order.
- Diagrams: add zoom and pan to expanded context diagrams.
- CI: sign + notarize the macOS DMG using GitHub secrets.

### Fixes
- Desktop: build a `PrOpenHint` from the PR cache when opening inbox items so the tab no longer stalls on "Loading diff…".

### Docs
- Resolve the current release branch from origin instead of hardcoding a version in `AGENTS.md` / `CLAUDE.md`.
- State the per-type action semantics in `er-respond`: a question stays discussion-only even when it recommends a code change.

# Easy Review v0.4.15

## In plain terms

- **What changed.** The AI model picker asks for a thinking/effort level
  before activating models that support it. The command palette no longer
  focuses search on open. Letter shortcuts jump to items until you press
  `/` (or choose Focus search) to type. In split view, comments, questions,
  notes, and findings sit in one pane next to the code, matching the composer.
  `er-respond` can now reply to feedback on the local checked-out branch, not
  just PRs. Desktop review-complete notifications show up even while the app
  is focused. New code-quality tooling: an in-repo CRAP metric (cyclomatic
  complexity × test coverage) with a CI gate, fixture-based negative tests,
  and mutation testing via cargo-mutants. The inbox popover lists every
  notification and can mark or clear a category at once. The GitHub repo
  also has product topics and a docs homepage for discovery, and the Herdr
  marketplace listing is documented.
- **TL;DR.** Model effort picker, local-branch MCP feedback, desktop
  notification fix, CRAP/mutation tooling, inbox improvements, GitHub/Herdr
  discovery.

## Highlights

- **Model picker.** Models with thinking/effort levels open those levels next.
  The model activates only after you choose a level.
- **Local branch feedback via MCP.** `pr_feedback_get`/`pr_feedback_reply`
  accept `bucket: "local"` to read and write the current checked-out
  branch's local bucket instead of the PR bucket; `er-respond local` uses it.
- **Desktop notifications.** Review-complete banners now use
  `UNUserNotificationCenter`, so they show up even while Easy Review is
  focused (`NSUserNotificationCenter` only fired in the background).
- **Split comments.** Posted threads, findings, and the composer use the same half-width grid. Unified view is unchanged.
- **Command palette.** Search starts unfocused. Letters jump to items. `/` or **Focus search** focuses the field so you can type. Escape clears the filter, then blurs, then closes.
- **CRAP metric.** An in-repo tool scored every Rust function from
  `cargo llvm-cov` coverage; two `just` recipes ran the metric and the
  tool's own tests (including negative fixtures where crappy code had to
  fail the gate).
- **Negative tests.** Documented convention (docs/quality-checks.md) plus
  error-path and gate-failure fixtures for the CRAP tooling.
- **Mutation testing.** `just mutants` runs cargo-mutants against
  er-engine on demand and records the date in `quality/mutants-last-run.txt`;
  `just mutants-stale` flags when the run log is old.
- **Inbox.** The popover no longer caps at 20 items. The list scrolls
  through every notification, and each category header has mark-read and
  clear-read actions.
- **GitHub topics.** `VilfredSikker/easy-review` is tagged for git, code-review, tui, tauri, MCP, and related search terms. `herdr-plugin` stays so the Herdr marketplace can index it.
- **Herdr marketplace.** Easy Review is listed at [herdr.dev/plugins](https://herdr.dev/plugins/). The GitHub repo keeps the `herdr-plugin` topic so Herdr's index can pick it up.

## What's Changed

### Features
- Ask for thinking/effort in the model picker before activating effort-capable models.
- Command palette letter shortcuts only run when search is not focused. `/` focuses the search field.
- Mark as read and clear read items from each inbox category header,
  including when a single category chip is selected.
- Make `er-respond` implement actionable review notes before replying to them.
- Support `bucket: "local"` on MCP feedback tools for the current checked-out branch.

### Fixes
- Pin split-view comments, questions, notes, and findings to one pane, matching the composer. (#197)
- Show the full inbox list and scroll through every category, including
  Merged / closed. Group trash only removes already-read items.
- Show review-complete banners with `UNUserNotificationCenter` so they appear while Easy Review is focused.

### Docs
- Record GitHub repo topics, description, and homepage for discovery.
- Document Herdr marketplace listing and the `herdr-plugin` GitHub topic.

# Easy Review v0.4.14

## In plain terms

- **What changed.** The inbox groups by category with new comment/reply/mention events and independent show vs notify settings. The title bar shows the active AI provider and model. A Herdr plugin opens `er` on the workspace branch. Collapsing side panels no longer freezes. GitHub comments survive context fold. Local PR tabs show branch identity and keep Local Branch distinct from PR Diff.
- **TL;DR.** Inbox overhaul, title-bar model chip, Herdr plugin, panel-collapse and comment-fold fixes.

## Highlights

- **Inbox.** Category chips, comment/reply/mention events, and quick filters. Show and OS notify can be toggled per kind. (#185, #187)
- **Title bar.** Active AI provider and model sit in the chrome. Click the chip to pick. Selection persists across relaunch. (#190)
- **Herdr plugin.** Review tab for the workspace checkout, auto-open on new worktrees, Ctrl-click GitHub PR links via `er --remote`. (#186)
- **Panel collapse.** `[`, `\`, and `]` paint immediately instead of waiting on a full snapshot. (#189)
- **Comments after fold.** GitHub comments stay attached when context is folded. (#188)
- **Local Branch.** PR tabs show head/base identity. Local Branch and PR Diff stay distinct. (#184)

## What's Changed

### Features
- Inbox categories, new events, and quick filters. (#185)
- Independent inbox show and notify settings. (#187)
- Show the active AI provider and model in the desktop title bar. (#190)
- Add Herdr plugin for workspace branch review, worktree auto-open, and PR link handling. (#186)

### Fixes
- Collapse repo, file, and right panels immediately instead of waiting on a full snapshot. (#189)
- Keep GitHub comments visible after context fold. (#188)
- Show branch identity and keep Local Branch distinct from PR Diff. (#184)
- Review the Herdr workspace checkout, not the plugin repo. (#186)

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.13...v0.4.14

# Easy Review v0.4.13

## In plain terms

- **What changed.** File-level risks show in their own card, even when a review has no line findings. Local GitHub comments no longer freeze, spin, or duplicate. Right-side panels stay bound to the active tab. Remote TUI reviews use the prepared PR diff. The embedded browser no longer crashes on external sites.
- **TL;DR.** File-risks card, comment/panel freeze fixes, TUI prepared-diff reviews, browser crash fix.

## Highlights

- **File risks.** Reviews with file-level risks show them in a dedicated card when there are no line findings. (#155)
- **Local comments.** Optimistic local GitHub writes no longer freeze the UI, spin forever, or duplicate inline. (#180)
- **Tab panels.** Right-side panels load from the active tab instead of mixing PR and branch state. (#178)
- **Remote TUI review.** `pr_open` feeds the prepared PR diff to remote review instead of `gh pr diff`. GitHub comments stay visible across lazy diffs. (#177)
- **Embedded browser.** External sites no longer crash the app. (#115)

## What's Changed

### Features
- Show file risks in their own card when a review has no line findings. (#155)

### Fixes
- Stop local GitHub comments from freezing, spinning, or duplicating. (#180)
- Bind right-side panels to the active tab. (#178)
- Count only unpushed local comments when pushing a review. (#181)
- Cap triage card height and truncate long paths. (#179)
- Feed remote TUI review the prepared PR diff; keep GitHub comments visible across lazy diffs. (#177)
- Show review summary when a run finds nothing. (#176)
- Stop the embedded browser from crashing the app on external sites. (#115)

### Chore
- Add CODEOWNERS so required reviews come from admins. (#182)

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.12...v0.4.13

# Easy Review v0.4.12

## In plain terms

- **What changed.** Drag sidebar projects to reorder them. The order sticks across restarts. GitHub releases now ship a macOS desktop `.dmg`. Docs match ⌘K AI shortcuts and the Context tab.
- **TL;DR.** Sidebar reorder, release DMG, docs sync.

## Highlights

- **Sidebar reorder.** Drag projects in the left sidebar. Order persists in `projects.json` and survives relaunch.
- **Release DMG.** CI attaches the macOS Apple Silicon desktop `.dmg` to GitHub releases.
- **Docs.** Guide and landing page use ⌘K for AI actions. Context tab and Mermaid diagram presets documented.

## What's Changed

### Features
- Drag to reorder sidebar repositories. (#175)

### Fixes
- Persist sidebar reorder by project id, not snapshot index. (#175)

### CI
- Attach macOS desktop DMG to GitHub releases.

### Docs
- Sync desktop AI hub shortcuts and document Context tab. (#174)

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.11...v0.4.12

# Easy Review v0.4.11

## In plain terms

- **What changed.** ⌘K AI actions no longer freeze the desktop UI. The Context tab can render Mermaid diagrams from an AI command. The TUI no longer spills `pr_open` debug output over the diff.
- **TL;DR.** ⌘K freeze fix, Mermaid Context tab, TUI pr_open noise fix.

## Highlights

- **⌘K AI actions.** Background review commands run off the main thread again so the palette stays responsive.
- **Mermaid in Context.** New AI command generates diagrams; Context tab renders them.
- **TUI pr_open.** Stops phase `eprintln` spillover corrupting the diff view during PR open.

## What's Changed

### Features
- Mermaid diagram AI command and Context tab rendering. (#172)

### Fixes
- Stop ⌘K AI actions from freezing the desktop UI. (#171)
- Stop `pr_open` phase eprintln spillover over the TUI diff. (#173)

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.10...v0.4.11

# Easy Review v0.4.10

## In plain terms

- **What changed.** Desktop ⌘K is now the single command hub — AI review actions moved into nested menus, ⌘A is free for select-all again, and PR/GitHub links respect each tab's own repo. The `@easy-review/skills` installer got an interactive wizard and reliable `bunx`/`npx` routing. A Herdr plugin opens `er` inside Herdr workspaces — Review tab for the checked-out branch, auto-open on new worktrees, and Ctrl-click GitHub PR links via `er --remote`.
- **TL;DR.** Nested ⌘K palette, per-tab PR repo fix, skills installer wizard + bunx fixes, and official Herdr plugin for branch review / worktree hooks / PR links.

## Highlights

- **Nested ⌘K command palette.** AI actions (triage, review, reviewers, professor, tour, validate, file scope, agent output, copy context, provider/model picker) live under nested menus with letter shortcuts, arrow navigation, and searchable submenus.
- **⌘A restored.** Native select-all works again in the embedded browser; the old AI action palette is removed.
- **Per-tab PR repo.** Local PR and branch tabs carry `remote_repo` so PR links, GitHub status, and approval resolve the correct repo when the same PR number exists in multiple projects.
- **`@easy-review/skills` wizard.** Interactive TTY installer (agents, skills, paths); `--yes`/`--force` for scripts. Fixes `bunx`/`npx` bin shadowing and non-interactive stdin.
- **Herdr plugin** (`tools/herdr-easy-review/`) — manifest + shell entrypoints; install with `herdr plugin install VilfredSikker/easy-review/tools/herdr-easy-review`.
- **Review tab** — `er` runs in the workspace cwd so the branch checkout is what you review.
- **worktree.created hook** — opens Review in the background (`--no-focus`) when Herdr creates a worktree.
- **GitHub PR link handler** — Ctrl-click `github.com/…/pull/N` → `er --remote <url>`.
- **Tests** — `just test-herdr-plugin` / `npm test` in `tools/herdr-easy-review` (mocked `herdr` + `er`).

## What's Changed

### Features
- Consolidate desktop command palette into nested ⌘K menus with AI review actions. (#170)
- Interactive skills installer wizard for `@easy-review/skills`.
- Add Herdr plugin for workspace branch review, worktree auto-open, and PR link handling.

### Fixes
- Key PR links and GitHub status to the tab's own repo. (#169)
- Route `bunx @easy-review/skills` to our CLI; TTY wizard under bunx.

### Docs
- New guide: `docs/guide/herdr.html`; nav + installation cross-links.

## Contributors

- @VilfredSikker

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.9...v0.4.10

# Easy Review v0.4.9

## In plain terms

- **What changed.** Agent skills install only via npm (`bunx @easy-review/skills`); sources live under `npm/skills/source/`. Bumps `easy-review-mcp` and `@easy-review/skills` to v0.4.9 for release CI npm publish (includes MCP 2026-07-28 upgrade from v0.4.8).
- **TL;DR.** npm-only skills installer + version bump for MCP/skills npm packages.

## Highlights

- **`@easy-review/skills`** — `bunx @easy-review/skills` installs all ER agent skills; repo-root `skills/er-*` removed (prompt canon `skills/REVIEW_*.md` kept).
- **Release CI** — publishes `@easy-review/skills` alongside `easy-review-mcp` on `v*` tags.

## What's Changed

### Features
- npm skills installer package with `source/` → bundled `skills/` sync and tests (`just test-skills-npm`).

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.8...v0.4.9

# Easy Review v0.4.8

## In plain terms

- **What this is.** Easy Review (`er`) is a fast diff reviewer for people who work with AI coding tools — a terminal UI and a desktop app that share the same review engine.
- **What changed.** The desktop sidebar now shows the installed app version above Settings, and a “New version available” pill when GitHub has a newer release (click opens the release page).
- **Why it matters.** You can see what you’re running without digging through About dialogs, and you’ll know when it’s time to grab a newer build.
- **TL;DR.** Sidebar version label + update pill.

## Highlights

- **Installed version in the sidebar.** Expanded rail shows `vX.Y.Z` above Settings; collapsed rail keeps Settings as-is with a small accent dot when an update exists.
- **Update check.** Desktop compares `CARGO_PKG_VERSION` to GitHub Releases latest (1h cache) and links the pill to the release URL.

## What's Changed

### Features
- Show app version above Settings and a “New version available” pill when a newer GitHub release exists.

## Contributors

- @VilfredSikker

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.7...v0.4.8

# Easy Review v0.4.7

## In plain terms

- **What this is.** Easy Review (`er`) is a fast diff reviewer for people who work with AI coding tools — a terminal UI and a desktop app that share the same review engine.
- **What changed.** AI Hub config now lives in managed storage with an editable provider editor and model discovery. Claude Opus 5 is in the catalog. Remote PR reviews run from your local checkout when it matches the PR repo (no filesystem hunts), agent logs are no longer truncated, selected-file reviews merge into existing findings instead of wiping them, and the desktop composer matches inline thread width.
- **Why it matters.** You can add custom providers and refresh model lists without hand-editing TOML; remote reviews stay in a real repo with a full audit trail; scoped reviews no longer drop prior findings; and writing comments looks the same as saved cards.
- **TL;DR.** Managed AI Hub config + provider editor, Opus 5, safer remote reviews with full logs, scoped-review merge, composer width fix.

## Highlights

- **Managed AI Hub config.** Config loads/saves under managed app storage (`<storage_root>/config.toml`, overridable via `ER_CONFIG_PATH`) with one-time migration from `~/.config/er/config.toml`. Catalog deletes use tombstones so presets stay gone. (#159)
- **Editable providers + model discovery.** Desktop Settings → AI Hub can add/edit/remove providers (including `family` and `models_command`); discovery populates model lists. TUI refreshes the same config live. (#159)
- **Claude Opus 5.** Shared catalog replaces Opus 4.8 with Opus 5; old ids are deprecated on load.
- **Remote reviews stay in the repo.** When a remote PR targets the same `origin` repo, agents run from the local checkout and fetch PR refs under `refs/er/*` instead of hunting `/tmp` checkouts. Shared `### Scope` prompt rules out `find /` and `git clone`. (#160)
- **Full agent logs.** Bash/Grep/assistant text are no longer truncated in TUI or desktop agent output; TUI log auto-scroll tracks wrapped lines. (#160)
- **Scoped-file review merge.** Selected-file AI reviews snapshot and merge into existing `review.json` / expert / professor sidecars so findings outside the scoped paths are preserved. (#158)
- **Composer width.** Diff composer and inline threads/findings span the full diff column (Guide rail aware). (#157)

## What's Changed

### Features
- Move AI Hub `config.toml` into managed storage with migration, tombstones, provider `family`, and `models_command`. (#159)
- Desktop AI provider editor plus model discovery for editable/custom providers; TUI config refresh parity. (#159)
- Update Claude catalog to Opus 5 (deprecate Opus 4.8 on load).

### Fixes
- Keep remote review agents in the matching local checkout; stop truncating agent logs. (#160)
- Merge selected-file review findings into existing review sidecars. (#158)
- Align desktop composer width with inline threads and findings. (#157)

## Contributors

- @VilfredSikker

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.6...v0.4.7

# Easy Review v0.4.6

## In plain terms

- **What this is.** Easy Review (`er`) is a fast diff reviewer for people who work with AI coding tools — a terminal UI and a desktop app that share the same review engine.
- **What changed.** OpenCode (`opencode` CLI) is now a first-class AI Hub provider alongside Claude, Codex, and Cursor. You can fully uninstall the TUI, Desktop app, and installer leftovers. The Guide stays on the review bucket it was opened from, Finder/Spotlight launches pick up CLI tools on `PATH` again, and macOS ships a Developer ID signed + notarized desktop release path (`just sign`).
- **Why it matters.** If you already use OpenCode as your coding agent, Easy Review can spawn the same CLI for reviews without a custom TOML provider; you can leave cleanly; Guide/tour context no longer jumps buckets; desktop launches from Finder work with your shell tools; and Gatekeeper-clean `.dmg` builds are one command.
- **TL;DR.** OpenCode provider, uninstall everywhere, Guide bucket fix, Finder PATH fix, and signed desktop release tooling.

## Highlights

- **OpenCode AI Hub provider.** Catalog presets (`Default`, Claude Sonnet/Opus 4.5, GPT-5.2, Gemini 3 Pro) invoke `opencode run --auto` with model args inserted before the positional prompt. (#153)
- **Managed storage for OpenCode.** Artifact-writing spawns set `OPENCODE_PERMISSION` (bare permission JSON) to deny other `external_directory` paths and allow only the active review bucket (OpenCode has no `--add-dir`). Card AI (Ask/Validate) uses a read-only permission object under `--auto` so edit/bash cannot mutate the worktree.
- **Effort via `--variant`.** Effort levels from model metadata map to OpenCode’s `--variant` flag.
- **MCP docs.** `docs/guide/mcp.html` documents OpenCode local MCP config for `easy-review-mcp`.
- **Uninstall.** Shared `er-engine::uninstall` plans and removes config, managed review storage (including Tauri bundle data dirs), legacy cache, `er` binaries, and `Easy Review.app` (symlink-safe; defers in-use binary/.app removal with PID + start-time checks). (#154)
- **TUI uninstall.** `er uninstall [--yes|--dry-run|--keep-data|--keep-config|--keep-apps]`.
- **Desktop uninstall.** Settings → General → Uninstall (preview + type-to-confirm); welcome empty state can jump to uninstall.
- **install.sh uninstall.** `install.sh --uninstall` forwards the same keep/dry-run/yes flags to `er uninstall`.
- **Guide stays on its origin bucket.** Opening Guide from Local branch vs PR Diff keeps the matching tour/review context. (#156)
- **Finder/Spotlight PATH fix.** Desktop launch no longer fuses adjacent `PATH` entries without a separator, so CLI tools resolve again when opened outside a shell.
- **Signed desktop releases.** Developer ID + notarization via `just sign` / `scripts/tauri-sign-release.sh`. (#151)

## What's Changed

### Features
- Add built-in `opencode` provider to `ai_hub_catalog.toml` with curated `provider/model` presets. (#153)
- Detect `CliFamily::OpenCode`; inject `--auto`, `--variant`, and storage permission env on TUI/Desktop/arena spawns. (#153)
- Document OpenCode in config reference, configuration guide, installation, and MCP setup. (#153)
- Uninstall support: shared engine module, TUI subcommand, Desktop Settings/welcome UI, and `install.sh --uninstall`. (#154)
- Add Developer ID signed desktop release script, docs, and `just sign` alias. (#151)
- Add Matt Pocock engineering skills as project-scoped Cursor skills. (#152)

### Fixes
- Keep Guide on the same review bucket as its origin view. (#156)
- Fix Finder/Spotlight launch: `init_cli_path` fused PATH entries without a separator.

## Contributors

- @VilfredSikker

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.5...v0.4.6

# Easy Review v0.4.5

## In plain terms

- **What this is.** Easy Review (`er`) is a fast diff reviewer for people who work with AI coding tools — a terminal UI and a desktop app that share the same review engine.
- **What changed.** After an agent uploads triage/review/tour sidecars via MCP, you can now bookmark that PR and list what was already reviewed. Separately, building the desktop app from a fresh clone used to fail with a cryptic `error: no such command: tauri` — the scripts now preflight the toolchain and the README lists prerequisites. `npx -y easy-review-mcp` often failed with "Failed to connect" because the launcher fetched the binary from GitHub Releases with Node's `fetch()`, which stalled on the release redirect; the binary now ships as a platform-specific npm package. The TUI also shows AI findings again on remote PR diffs, and running `er-mcp` in a terminal prints setup wiring instead of hanging silently.
- **Why it matters.** You can find agent-reviewed PRs again from MCP and see the same pins in the Desktop sidebar; new contributors get an actionable desktop setup path; MCP connects reliably; and TUI remote reviews show the findings you expect.
- **TL;DR.** MCP pin/list reviewed artifacts, reliable `easy-review-mcp` install, desktop build preflight, TUI remote findings fix, and MCP TTY setup hint.

## Highlights

- **MCP pin + list reviewed artifacts.** `pin_pr` / `unpin_pr` / `list_pinned_prs` write Desktop Saved PRs; `list_artifacts` scans managed `prs/pr-*` buckets for uploaded triage/review/tour and marks whether each is pinned. (#147)
- **Reliable `easy-review-mcp` install.** The npx launcher resolves the prebuilt `er-mcp` binary from a platform-specific optional dependency (`easy-review-mcp-<os>-<arch>`) instead of a flaky GitHub Releases `fetch()`. A hardened curl-first fallback remains when no matching optional dep is available. (#150)
- **Desktop build-from-source preflight.** Scripts check for the Tauri CLI / toolchain before failing with a cryptic error; README documents prerequisites. (#148)
- **TUI remote PR findings.** AI findings render again in the TUI when reviewing a remote PR diff. (#149)
- **MCP TTY setup hint.** Running `er-mcp` / `easy-review-mcp` interactively prints Cursor/Claude/Codex wiring instead of hanging on stdio. (#145)

## What's Changed

### Features
- MCP `pin_pr` / `unpin_pr` / `list_pinned_prs` write Desktop Saved PRs (`projects.json` `saved_prs`) with Value-preserving updates (`er-engine::projects_pins`). (#147)
- MCP `list_artifacts` scans managed `prs/pr-*` buckets for uploaded triage/review/tour and marks whether each is pinned. (#147)
- `er-review` skill documents pin + find-reviewed-work flow.

### Fixes
- **`easy-review-mcp` connects reliably.** The npx launcher now resolves the prebuilt `er-mcp` binary from a platform-specific optional dependency (`easy-review-mcp-<os>-<arch>`) that npm installs from the registry, replacing the on-serve Node `fetch()` from GitHub Releases that stalled on the redirect and left a broken half-cache. A hardened GitHub-download fallback (curl-first, with retries + a hard timeout) remains for hosts with no matching optional dependency. (#150)
- Preflight desktop build scripts for missing toolchain (`error: no such command: tauri`). (#148)
- Show AI findings in the TUI on remote PR diffs. (#149)
- Print MCP setup hint when run on a TTY instead of hanging silently; clear macOS quarantine on downloaded binaries. (#145)

## Contributors

- @VilfredSikker

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.4...v0.4.5

# Easy Review v0.4.4

## In plain terms

- **What this is.** Easy Review (`er`) is a fast diff reviewer for people who work with AI coding tools — a terminal UI and a desktop app that share the same review engine.
- **What changed.** v0.4.4 ships Easy Review MCP (`er-mcp`) with an `npx` launcher and an `er-review` agent skill so external agents can triage/review PRs and upload sidecars into the same storage Desktop/TUI already read. It also fixes AI agent access to managed review storage, Codex card AI prompts, and the Cursor Grok model slug.
- **Why it matters.** Agents can run “ER review” end-to-end without a custom integration, and AI Hub actions against managed storage and Cursor Grok behave reliably.
- **TL;DR.** MCP server + npm launcher + review skill, plus agent storage and Grok model fixes.

## Highlights

- **Easy Review MCP (`er-mcp`).** Stdio MCP server for PR queues and client-owned sidecar upload (`prepare_review` → author → `upload_artifacts`). Release CI ships `er-mcp-<triple>.tar.gz` assets alongside the TUI binary. (#143)
- **`easy-review-mcp` npm package.** `npx -y easy-review-mcp` downloads the platform binary from GitHub Releases on first run (`npm/er-mcp`). (#144)
- **`er-review` agent skill.** `npx skills add VilfredSikker/easy-review -s er-review` so agents can run “ER review” end-to-end. Source: `skills/er-review/SKILL.md`.
- **Safer AI agent managed storage.** Agents get `--add-dir` scoped to the active review/arena bucket instead of the global managed root; Codex Elaborate/Validate no longer receive Claude-only flags; session AI picks stay session-only. (#141)
- **Cursor Grok model slug.** Catalog and persisted configs that still used `grok-4.5` are repaired to `cursor-grok-4.5-high`. (#142)

## What's Changed

### Features
- Easy Review MCP stdio server for PR prepare/upload workflows (#143)
- `easy-review-mcp` npm launcher (`npx`) and release assets for `er-mcp` (#144)
- `er-review` agent skill for end-to-end MCP reviews
- Add Cursor Grok 4.5 to the AI Hub catalog (#142)

### Fixes
- Allow AI agents to use managed storage with scoped `--add-dir`; fix Codex card AI prompts and session AI selection (#141)
- Repair stale Cursor Grok `--model` slug to `cursor-grok-4.5-high`

## Contributors

- @VilfredSikker

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.3...v0.4.4

# Easy Review v0.4.3

## In plain terms

- **What this is.** Easy Review (`er`) is a fast diff reviewer for people who work with AI coding tools — a terminal UI and a desktop app that share the same review engine.
- **What changed.** v0.4.3 refreshes the AI Hub model catalog and makes model effort settings consistent across Desktop, TUI, action palettes, and Arena. It also fixes GPT reviews and makes the desktop worktree-copy action point at the actual linked checkout.
- **Why it matters.** Newer model choices are easier to configure, AI reviews behave more reliably, and copying a linked worktree now gives you the path you actually need.
- **TL;DR.** Refreshed AI models and effort controls, more reliable GPT reviews, and a linked-worktree path fix.

## AI Hub model refresh

- Refreshed the built-in catalog with Claude Fable 5, Opus 4.8, Sonnet 5, Haiku 4.5, the GPT-5.6 Sol/Terra/Luna family, GPT-5.5, GPT-5.4, GPT-5.4 Mini, GPT-5.3 Codex Spark, and Cursor Grok 4.5.
- Deprecated built-in entries are no longer advertised; deprecated Claude IDs are also removed from persisted model selections and reviewer assignments, while other user-defined models remain untouched.
- Added model metadata-driven effort/reasoning controls across Desktop, TUI, the action palette, and Arena. `Auto` omits provider overrides.
- Added atomic global persistence for provider, model, and effort selections, plus validation before Claude/Codex invocation.
- Added a triage-model picker in Desktop Settings, with a reset to the fastest available model.

## Highlights

- **Refreshed AI Hub models and effort controls.** The built-in catalog now includes the latest supported Claude and GPT families plus Cursor Grok 4.5, while deprecated built-in entries are no longer advertised. Effort and reasoning controls are metadata-driven and consistent across Desktop, TUI, the action palette, and Arena; `Auto` leaves provider-specific overrides unset.
- **Deprecated Claude selections are cleaned up.** Persisted selections for deprecated Claude models are removed, and a deprecated default automatically falls back to the current catalog default without affecting other custom models.
- **More reliable GPT reviews.** GPT review configuration and invocation paths now handle the refreshed model metadata and provider settings correctly.
- **Correct linked-worktree path copying (desktop).** The branch context bar now copies the filesystem path of the selected linked worktree rather than the project root.
- **Safer macOS DMG packaging.** The staged app is ad-hoc signed and stripped of quarantine metadata before the DMG is created, avoiding the harsher Gatekeeper “damaged” failure for unsigned bundles.

## What's Changed

### Features
- Refresh AI Hub models and effort controls across Desktop, TUI, and Arena (#137, #140)

### Fixes
- Fix GPT reviews
- Remove deprecated Claude models from persisted AI Hub selections
- Copy the selected linked worktree path from the desktop branch context bar (#138)
- Ad-hoc sign the app before bundling it into the release DMG

### Documentation
- Clarify that a notarized direct-download desktop DMG is not yet available.

## Contributors

- @VilfredSikker

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.2...v0.4.3

# Easy Review v0.4.2

## In plain terms

- **What this is.** Easy Review (`er`) is a fast diff reviewer for people who work with AI coding tools — a terminal UI and a desktop app that share the same review engine.
- **What changed.** v0.4.2 is a small follow-up to v0.4.1 with two fixes. In the desktop app, split-diff view now holds an exact 50/50 split with word wrap for long lines, instead of the widest line stretching the panel and forcing the whole diff to scroll sideways as one surface. Separately, a completed AI review no longer vanishes — showing "No findings written" with a stale "fresh" badge — when a model anchors a finding to a deleted line with a negative or invalid line number.
- **Why it matters.** A predictable split view for long lines, and AI reviews that reliably show their findings instead of silently disappearing.
- **TL;DR.** Exact 50/50 split view with word wrap (desktop), and a fix so completed AI reviews stop dropping their findings on a bad line anchor.

## Highlights

- **Fixed 50/50 split view + word wrap (desktop).** The diff row band is now always viewport-width, so split view holds an exact 50/50 no matter how long any line is, and unified view never exceeds the viewport. Long lines word-wrap by default (toggle in the diff view-settings dropdown) or pan horizontally inside their own panel — gutters stay pinned either way. (#136)
- **AI reviews no longer disappear on a negative line anchor.** The diff annotator tags deleted lines in a way that sometimes led a model to write a negative `line_start`, which failed the sidecar's parser and silently discarded the entire review. Invalid or negative anchors now degrade to a hunk-level anchor instead of failing the whole file, and a single malformed finding no longer takes the rest of the review down with it. (#135)

## What's Changed

### Features
- Exact 50/50 split view with word wrap and in-panel horizontal scroll for long lines (desktop) (#136)

### Fixes
- Don't drop an entire completed review when a finding has a negative or invalid line anchor (#135)

## Contributors

- @VilfredSikker

**Full Changelog**: https://github.com/VilfredSikker/easy-review/compare/v0.4.1...v0.4.2
