# Project Files checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `parity-git` at `1726 × 820`. [FileBrowserView](../../../Flotilla/Features/FileBrowser/FileBrowserView.swift) · [FileBrowserViewModel](../../../Flotilla/Features/FileBrowser/FileBrowserViewModel.swift)

## Controls and order

`HSplitView` inside `FileBrowser`:
1. **File tree pane (`minWidth: 220, ideal: 260, max: 360`):**
   - Header controls: `FileBrowser.NewFileButton`, `FileBrowser.RefreshButton`, search field.
   - Tree list (`FileBrowser.List`): rows `FileBrowser.Row-<name>` (expandable folders + files with `MaterialFileIcon`). Context menu: New File, New Folder, Rename, Delete (moves to Trash).
2. **Editor pane (`minWidth: 400`):**
   - Header: file path + dirty indicator, Markdown `Preview` / `Edit` toggle (for `.md`), `FileBrowser.SaveButton`.
   - Content: `FileBrowser.Editor` (Monaco on Mac) or `FileBrowser.MarkdownEditor` (when editing/previewing Markdown), image preview for images, or binary/unavailable placeholder.

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Press `ProjectToolRail.Files` (or `⇧⌘F`). | Opens `FileBrowser` scoped to project root. Lists `.claude`, `CLAUDE.md`, `README.md`. | `FileBrowser.List`, `FileBrowser.Row-README.md` | `project-files` |
| Select `FileBrowser.Row-README.md`, edit, and press `FileBrowser.SaveButton` (or `⌘S`). | Dirty indicator clears on save and file contents persist on disk. | `FileBrowser.SaveButton`, `FileBrowser.MarkdownEditor`, `FileBrowser.Editor` | `project-files` |
| Create, rename, or delete a file; attempt to open a missing/unreadable file. | File tree refreshes; IO errors surface inline without crashing the pane. | `FileBrowser.NewFileButton`, `FileBrowser.RefreshButton` | `project-files` |

## `flotilla-core` Service Contract (`WorkspaceFileServicing`)

- `list_directory(root, rel_path) -> Result<Vec<FileEntry>, IoError>` (sorted: directories first, then alphabetical; respects `.git` exclusion).
- `read_file(path) -> Result<FileContent, IoError>` (UTF-8 text, image metadata, or `Binary` marker).
- `write_file(path, contents) -> Result<(), IoError>`.
- `create_file(path) / create_directory(path) / rename_item(from, to) / trash_item(path) -> Result<(), IoError>`.

## Verification

Captured on `parity-git`: [Files PNG](captures/parity-git.files.dark.1726x820@1x.mac.png) · [Files AX](captures/parity-git.files.dark.1726x820@1x.mac.ax.json).
