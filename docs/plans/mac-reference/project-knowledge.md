# Project Skills & Rules (Knowledge) checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `parity-git` at `1726 × 820`. [KnowledgeCatalogView](../../../Flotilla/Features/Projects/Knowledge/KnowledgeCatalogView.swift) · [LedgerDesign](../../../Flotilla/Features/Projects/Knowledge/LedgerDesign.swift) · [ProjectKnowledgeViewModel](../../../Flotilla/Features/Projects/Knowledge/ProjectKnowledgeViewModel.swift)

## Controls and order

Shared host (`ProjectSkills` / `ProjectRules` → `KnowledgeCatalogView` → `LedgerDesign`):
1. **Header bar:** Kind title (`Skills` / `Rules`) + count pill + `headerExtra` (e.g., `Knowledge.AddTemplate` for Rules) + `Knowledge.Refresh`.
2. **List pane (`minWidth: 360, ideal: 520`):**
   - `KnowledgeListControls`: `Knowledge.SearchField`, `Knowledge.ScopeFilter` (`All`, `Project`, `Global`), `Knowledge.SortMenu`.
   - `Knowledge.Ledger.Table`: grouped by `Project` then `Global` sticky headers; rows `Knowledge.Item-<title>`; Up/Down arrow keys move selection.
3. **Detail inspector (`minWidth: inspectorMin, ideal: 620`, hidden when `selected == nil`):**
   - Header: `Knowledge.Detail.Edit` / `Knowledge.Detail.Save` + `Knowledge.Detail.SaveStatus`.
   - Body: `Knowledge.Detail.Reader` (rendered Markdown) or `Knowledge.Detail.Editor` (raw text editor).

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Press `ProjectToolRail.Skills` (`⇧⌘K`). | Opens `ProjectSkills` with `Knowledge.Ledger.Table` populated from project + global skill directories. First item auto-selects. | `ProjectSkills`, `Knowledge.SearchField`, `Knowledge.ScopeFilter`, `Knowledge.SortMenu`, `Knowledge.Item-<title>` | `project-skills` |
| Press `ProjectToolRail.Rules` (`⇧⌘I`). | Opens `ProjectRules` showing `CLAUDE.md`, `.claude/rules/swift.md`, and global `~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`, `~/.gemini/GEMINI.md`. | `ProjectRules`, `Knowledge.Detail.Reader`, `Knowledge.Detail.Edit` | `project-rules` |
| Click `Knowledge.Detail.Edit`, modify text, and click `Knowledge.Detail.Save`. | Switches to `Knowledge.Detail.Editor`, writes file to disk, updates `Knowledge.Detail.SaveStatus`, and returns to reader. | `Knowledge.Detail.Editor`, `Knowledge.Detail.Save`, `Knowledge.Detail.SaveStatus` | `project-knowledge-detail` |

## `flotilla-core` Service Contract (`ProjectKnowledgeViewModel`)

- `scan_knowledge(kind: Skills | Rules, project_root) -> Vec<KnowledgeItem>` (discovers project & global `CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, `.claude/rules/*.md`, and `~/.agents/skills/*/SKILL.md` + project skills).
- `read_knowledge_item(path) -> Result<String, IoError>` and `write_knowledge_item(path, contents) -> Result<(), IoError>`.

## Verification

Captured on `parity-git`: [Skills PNG](captures/parity-git.skills.dark.1726x820@1x.mac.png) · [Skills AX](captures/parity-git.skills.dark.1726x820@1x.mac.ax.json) · [Rules PNG](captures/parity-git.rules.dark.1726x820@1x.mac.png) · [Rules AX](captures/parity-git.rules.dark.1726x820@1x.mac.ax.json).
