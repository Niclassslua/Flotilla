# Session sharing — the feature as a user meets it (2026-11-11)

Judged from the sheets' code and copy plus the 2026-11-07 captures in
`Ideas/multiplayer/verification/ui-redesign/`. Those predate the PR picker and
viewer search highlight; those two were judged from code. The app was not run.

**Verdict:** this is a good *handoff* feature and a weak *sharing* feature.
Taking over a colleague's session works and feels finished. Showing a reviewer
how a PR came together — the need the feature was started for — mostly doesn't
happen.

## Where it falls down

1. **Nothing the sender gets can be sent to anyone.** The success screen and
   the context menu hand over a "share name" such as
   `refs/flotilla/shares/alice/fix-terminal-margins-8f3a91c2` with a Copy
   button. No field in Flotilla accepts it. There is no link. The sender has
   to explain in chat which menu to open.
2. **The PR comment is a dead end.** It shows the same ref and one line of
   prose. A reviewer on GitHub can't click anything and sees none of the
   conversation. To read it they need Flotilla, the project added, the
   project's context menu, then a hunt through a list that doesn't show which
   PR a share belongs to.
3. **The recipient is never told.** No notification, no badge, no count. A
   share exists only for people who go looking.
4. **A reader gets the tail, not the story.** The transcript is cut at the
   last compaction — right for resuming, wrong for review. The branch's own
   measurement: 635 entries became 96. The viewer marks it with a small
   "since last compaction" chip.
5. **Shares go stale silently.** A share is a snapshot. Keep working and the
   "Shared" badge still says Shared; the PR comment still points at the old
   state. Updating is manual and nothing reminds you.
6. **Take-over is invisible to the sender.** It is a copy, and nobody is told.
   Two people can continue the same work without knowing.
7. **After a take-over you land in a bare terminal.** The conversation is
   resumed but nothing says where things stand or what to type next.
8. **The "Secrets: None found" row promises more than it delivers**, and the
   sender can see neither the outgoing conversation nor which files travel —
   only counts.
9. **Three names for one place.** Menu: "Import Shared Session…". Sheet:
   "Shared Sessions". Palette: also "Open shared session…", which is the same
   list for another repository but view-only. "Import" lists; it imports
   nothing.
10. **Opening a share by repository is view-only with no explanation.** The
    Take Over button is simply absent.
11. **Deleting a shared session** tells you to cancel, unshare from the menu
    and come back, instead of offering to unshare as part of the delete.
12. **Entry points are hidden**: session context menu, project context menu,
    command palette. Nothing in the session's own header.
13. **"Collaborative Project"** sounds like a mode; it only turns on one
    banner.

## What works

- **Take-over.** One sheet, two decisions (agent, branch), plain-language notes
  about keys and uncommitted changes, and you get the other person's exact
  state including work they never committed. Switching agent on the way is a
  real differentiator.
- **The viewer.** A proper read-only window: tool calls grouped, edits as
  diffs, search, a clear "Read-only" marker, Take Over one click away.
- **The share sheet's structure.** "What's included" / "Who can see it" is the
  right frame; the public-repository warning and "Share Publicly" button are
  well judged.
- **Zero setup.** No account, no server, no invite. If you can push to the
  repo you can share; if you can read it you can open.
- **Sidebar badges** ("Shared", "from @alice") make the state visible later.

## What would change the verdict

1. A link. `flotilla://` deep link in the PR comment and on the clipboard that
   opens the viewer directly.
2. Put something readable on the PR itself — at least the prompts — so a
   reviewer without Flotilla gets value.
3. Share the full conversation for reading; slice at compaction only when
   taking over.
4. Show staleness on the badge ("Shared · 12 prompts behind") and offer to
   update on push.
5. Tell the sender when a share is taken over.
