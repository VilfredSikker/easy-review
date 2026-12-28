# Sources for the browser view comparison

Status: needs-triage

Supports README.md. Pages read on 2026-12-05.

Each line names a page that was fetched and read, and what it supports. Lines
marked **[excerpt]** rest on search-result excerpts of a help article that now
serves only a retirement notice; they are weaker than the rest.

## ChatGPT Atlas (retired)

- https://help.openai.com/en/articles/12628371-browsing-the-web-with-chatgpt-atlas
  and https://help.openai.com/en/articles/12603091-chatgpt-atlas-for-enterprise:
  Atlas "has been retired and no longer receives updates". Browser memories are
  separate from ChatGPT memories.
- https://openai.com/index/introducing-chatgpt-atlas/: the "Ask ChatGPT" sidebar
  attaches website content to a chat; agent mode opens tabs and clicks in the
  browser (preview for Plus, Pro and Business); Atlas pauses on sensitive sites
  such as financial institutions so you can watch; the per-site "ChatGPT page
  visibility" toggle in the address bar; optional browser memories; logged-out
  agent mode; the agent cannot run code, download files, install extensions or
  reach the file system.
- https://openai.com/index/hardening-atlas-against-prompt-injection/: consequential
  actions ask for confirmation; a suspected prompt injection shows a warning in
  the assistant panel and asks how to go on; logged-out mode recommended when
  logged-in access is not needed.
- https://openai.com/index/introducing-chatgpt-agent/: ChatGPT agent (not
  Atlas-specific) can be interrupted, taken over, paused or stopped with partial
  results; Watch Mode for critical tasks.
- **[excerpt]** https://help.openai.com/en/articles/12628199-using-ask-chatgpt-sidebar-and-chatgpt-agent-on-atlas:
  the sidebar opens from a button at the top right and sits beside the page;
  agent mode is picked from a "+" menu and reports back in the panel; you can
  "pause, interrupt, or take over the browser at any time".

Not verified from a primary source: whether the sidebar resizes or hides, one
chat per tab or per window, any on-page cursor or glow while the agent acts,
select-text-and-ask, and how Watch Mode works in Atlas. Secondary guides
describe an agent cursor; they were not relied on.

## ChatGPT desktop in-app browser (not a public source)

- `internal-docs/browser-feature-refactor/reference/chatgpt-report-renderer.md`,
  `chatgpt-report-main.md` and `chatgpt-report-preload.md` on the
  `browser-implementation` branch: a static read of the shipped code of ChatGPT
  26.1007. Supports: browser tabs as workspace panel tabs beside the
  conversation; hidden tabs kept alive; the comment editor drawn in a separate
  OS popup window over the page; Annotate mode with click, drag-to-region and
  Hold Space; a floating "Annotating · n" toolbar with Send; saved comments sent
  only on Send or Cmd+Enter; the `# Browser comments:` prompt format and the
  ambient `<in-app-browser-context>` block.

This shows what the code does, not observed behaviour, and it is a different
product from Atlas.

## Claude in Chrome

- https://support.claude.com/en/articles/12012173-getting-started-with-claude-in-chrome:
  the side panel opens from the toolbar icon and stays visible while you browse;
  it reads the active tab; Claude's tabs go into a separate, differently
  coloured tab group; notifications when Claude needs permission or finishes;
  image upload and region capture.
- https://support.claude.com/en/articles/12902446-claude-in-chrome-permissions-guide:
  the approval modes; per-action and per-site prompts; plan approval in the
  classic panel; actions that are always blocked.
- https://support.claude.com/en/articles/12902428-use-claude-in-chrome-safely:
  Claude takes screenshots of the tabs it works in; advice to stop a task that
  looks wrong, without saying how.
- https://claude.com/claude-in-chrome: tab group, history that continues on
  desktop and mobile, permission modes.
- https://claude.com/resources/articles/cowork-chrome-side-panel: the side panel
  as a Cowork session with automatic approval.

Not documented: a stop or take-over control, any on-page indicator while Claude
acts, panel resizing, @-mentioning tabs.

## Claude desktop app and Claude Code

- https://code.claude.com/docs/en/desktop: the Browser pane is toggled with
  Cmd+Shift+B or from the session's pane buttons, can be dragged and resized,
  and can be minimised to float in a corner of the chat; it is a tabbed browser
  with a clean profile; Claude screenshots, inspects the DOM, clicks and fills
  forms; Cmd+Shift+S selects an element in the Browser; Esc stops Claude's
  response; per-site approval (deny, allow once, allow for the session, always
  allow) with no approval needed for local dev servers.
- https://claude.com/resources/articles/preview-review-and-merge-with-claude-code:
  select visual elements in the preview and send feedback to Claude; Claude reads
  console logs.
- https://claude.com/docs/third-party/claude-desktop/browser: site approval and
  redaction of password, one-time-code, card and ID fields (the page does not say which kinds of ID) from screenshots and
  page reads.
- https://support.claude.com/en/articles/16607400-use-the-built-in-browser-in-claude-cowork:
  the Cowork browser opens in a side panel next to the task; links in the
  transcript open in it.
- https://support.claude.com/en/articles/18442783-use-the-cloud-browser-in-claude:
  "Take control" pauses Claude; "Hand back to Claude" returns control.
- https://code.claude.com/docs/en/chrome: Claude Code drives a visible Chrome
  window, groups its tabs per session, and pauses for login pages and CAPTCHAs.

Not documented: what an element selection attaches to the prompt.
