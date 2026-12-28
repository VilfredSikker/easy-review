# Quitting stops the agents, and prompts stay private

- **Quitting er stops its agents.** Closing the desktop app, leaving the
  terminal UI, closing its terminal window, or pressing Ctrl+C on `er review`
  and `er setup` ends the agents er started. A review that was running can be
  finished later from where it stopped.
- **Prompts no longer show in the process list.** Claude, Codex and OpenCode
  now receive the prompt on standard input, so another user of the same
  machine cannot read your diff there. Cursor and custom commands still
  receive it as an argument.
- **What you need to do.** Nothing, unless you wrapped one of the three CLIs in
  a script of your own: the script must pass its standard input on.
