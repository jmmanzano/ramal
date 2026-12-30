<p align="center"><img src="assets/app-icon/ramal-256.png" width="128" alt="Ramal"></p>

# Ramal

**Language / Idioma:** [🇪🇸 Español](README.md) · [🇬🇧 English](README.en.md)

Ramal is a visual Git client and an independent fork of [Gitcraft](https://github.com/Vancete/gitcraft), by Vancete. The fork started from version **0.4.1**, at commit [`49d275c248a7ce6d4a152de7173163f4d39a51ee`](https://github.com/Vancete/gitcraft/commit/49d275c248a7ce6d4a152de7173163f4d39a51ee).

It is written in Rust with [egui/eframe](https://github.com/emilk/egui), the same technical foundation as the ArtCraft suite. It runs on Windows, Linux and macOS and uses the installed `git` command, so your usual configuration, credentials and hooks apply.

**User guide:** read the [complete Spanish manual](docs/manual-usuario.md) or press **F1** in the application.

## Versioning

From the repository root, run `scripts/bump-version.sh fix`, replacing `fix` with `minor` or `major` as needed. On Windows use `./scripts/bump-version.ps1 fix`. Python 3 is required. Add `--dry-run` to preview the change. The scripts update Cargo.toml, Cargo.lock and the Windows installer. They do not create commits or tags.

Run `scripts/bump-version.sh rc` to prepare a release candidate for the next major version, or to increment an existing candidate. Run `scripts/bump-version.sh release` to promote a candidate to its stable version. On Windows, pass the same arguments to the PowerShell script. The RPM version uses `~rc.N` so the candidate sorts before the final release.

In Settings → General → Update channel, choose **Stable** (the default) or **Latest**, which also includes candidates published on GitHub. Changing the channel starts a new check when updates are enabled. Candidates are marked as prereleases and, once the APT repository is configured, go to the `unstable` distribution, not `stable`.

## Screenshots

Commit history, branch graph and commit details:

![Commit history and branch graph in Ramal](assets/screenshots/historial-en.png)

Experimental horizontal branch view:

![Experimental branch view in Ramal](assets/screenshots/historial-ramas-en.png)

Drag a commit onto a branch tip to choose merge or cherry-pick, or prepare the merge without committing:

![Dialog for applying a commit to a branch](assets/screenshots/arrastrar-commit-en.png)

File history, showing the commits that changed it:

![File revision history in Ramal](assets/screenshots/historial-archivo-en.png)

Side-by-side file comparison with commit details on the right. Diffs can also be opened in an independent window:

![File comparison in Ramal](assets/screenshots/comparacion-en.png)

## Ramal highlights

- **Spanish and English interface:** choose a language in Settings → General → Language. Your choice is saved for future sessions.
- **Customisable graph:** enable coloured commit-row backgrounds and add rules by branch name or pattern, such as `main` or `feature/*`, to choose colour, line width and line style. Rules can be global or repository-specific.
- **Experimental branch view:** enable it in Settings → Appearance → Branch view and switch between the usual graph and a horizontal branch timeline. The view is remembered per repository in the common Git directory. The X axis shows author dates by day without times, with subtle alternating backgrounds. Commits retain their order and are spaced within each day, and each lane follows first parents until it reaches shared history. Additional merge parents are connected between lanes with solid green lines and arrows pointing to the merge commit’s edge. Branches with non-overlapping intervals share a row, with a shaded band marking each interval. A tracking remote is grouped with its local branch and a circle marks its tip. Remote branches with the same name and tip share that lane too. Without an upstream, one same-named remote is grouped when its tip matches or is a loaded first-parent ancestor. The background and line distinguish commits reachable from loaded remote-tracking refs from other local commits. This indication depends on the locally available history and refs after the last fetch; incomplete history can leave remote presence undetermined. An extra circle marks commits with Git tags; hover to see them and use the context menu to check one out. Branch names stay visible above their lanes while scrolling. Shared history is assigned using the ordered patterns in **Settings → Global branch priorities**; by default `main`/`master`, `develop`/`development`, then `release/` have priority. In **Repository settings → Repository branch priorities**, enable and save a separate list to override the global list. `*` matches any text, including `/`; unmatched branches come last. The local list is saved in `ramal/branch-priorities.json` in the common Git directory. Selecting a branch in the left pane scrolls to its tip when it is loaded and visible. The wheel scrolls horizontally; left and right move through a branch's commits, while up and down follow merge and first-parent connections between branches. In **Repository settings → Repository author colours**, enable **Colour commits by author** and assign colours to loaded authors by email (or name when no email is available). Colours are saved in `ramal/author-colors.json` in the common Git directory. Authors without a configured colour use the graph colour. Uncommitted changes appear at the end of the active branch with a dashed marker and open the changes pane. Commits use two circles, with an extra centre on merges; their context menu offers the same actions as the history view.
- **Visual branch references:** branches created in Ramal store their base commit and local creation time. On opening a repository, the first observed tip and commit date are also kept for existing branches. This data is stored in `.git/ramal/branch-history.json` (or a worktree's common Git directory); it is not a Git reference and is not synchronised by push or fetch. A detected date is not the actual branch creation date.
- **Commit messages:** the commit panel offers **History** with the messages written earlier in that repository, stored locally under `ramal/` in the common Git directory and not synchronised. **Merge … with message…** in a branch menu lets you write the merge message and add messages from the commits the branch brings in or from the history; it creates a merge commit even when Git could fast-forward, unless you turn that off.
- **Patches:** create and apply `.patch` files from selected changes, including binary and untracked files, without changing the index during export or application.
- **Git and SSH for Windows and WSL:** folders in a WSL distribution automatically use its Git and SSH configuration. Each repository can choose another environment, Git executable or SSH configuration file. Settings can also manage keys and SSH files in available environments.
- **Task links:** define URL templates and browsers, assign them per repository, and open a task such as `NPH-12536` from a branch.
- **Organised repositories:** assign labels to recent repositories to group them on the home screen.

Stashes whose base is loaded have their own lanes and context menu. Connections have arrows pointing to the destination commit. Dashed accent-coloured lines connect cherry-picks to their sources and error-coloured lines connect reverts to the reverted commits when their messages contain the reference and both commits are loaded and visible. Hover over a merge, cherry-pick or revert connection to see its commits; its context menu navigates to the destination and available parents or source.

The commit context menu offers visible remote branches pointing to it for checkout as local branches. If a local branch with the same name already exists, it is checked out. Connected branches use separate rows, and clicking a connection selects it and its destination commit. A double line with a diamond connects branches pointing to the same commit; hover over the diamond to see their names. The + and − buttons adjust branch graph spacing; enable the hand to drag its background. A house marks the current commit; the floating house button returns to it in either graph view when it is loaded.

### Limits of the experimental branch view

- Assigning commits to lanes is a visual representation: Git does not record an owning branch for each commit. The view follows first parents and applies the configured visual priority; inferred origins can be ambiguous.
- Only loaded commits are shown. Use **Load older commits…** to expand the history; the app loads up to 100,000 commits. Parents or origins that are not available cannot be connected.
- Horizontal spacing is uniform: dates are author dates, and distance does not represent elapsed time. Dates may not follow history order.
- Origin references and colours are saved locally in the common Git directory and are not synchronised by `push` or `fetch`. Dates detected for existing branches are commit dates, not creation dates. External renames or deleted branches can leave stale metadata.
- Fast-forward merges do not create a merge commit and therefore have no merge connection. Cherry-picks and reverts are connected only when the message contains Git's original source reference and both commits are loaded and visible; relationships are not inferred from content.

## Features

**Repositories and tabs**

- Home page checks whether `git` is installed, and lets you open, create (`git init`) or clone repositories and access recent ones.
- On **New tab**, add one or more labels to each recent repository. Repositories with multiple labels appear in each matching group. Right-click a label heading and choose **Open all repositories in this tag**, **Close all repositories in this tag**, or configure its icon and colour under **Tag appearance**. If a repository has multiple styled labels, the first one in its label order takes precedence; without a styled label, its individual style is shown. Closing respects editor protection and skips busy repositories.
- Browser-style tabs, one per repository: Ctrl+T, Ctrl+W and middle-click; Ctrl+Shift+T reopens the most recently closed tab. Open tabs, recent repositories, theme and settings are remembered.
- Changes made in the editor, terminal or other programs appear automatically through folder watching.

**Graph**

- Every branch, with coloured lanes and ↑/↓ navigation. History loads 1,500 commits at a time as you scroll.
- In Settings → Appearance → Commit rows, enable **Colour row backgrounds** to distinguish graph rows. This is off by default and uses different colours to make lanes easier to follow.
- Branch styles: add ordered global rules in Settings and repository rules from the palette button in the repository toolbar. Patterns such as `main` and `feature/*` match local and remote branch names. Choose an optional colour, a width multiplier and a solid line or one of seven dashed or dotted patterns. Repository rules are stored in `ramal/branch-styles.json` in Git's common directory and take precedence over global rules. In shared history the first matching rule wins; styles follow the first-parent history of each identified branch. Deleted branches cannot be identified.
- Branch and tag labels appear in a column left of the graph, only at their latest commit and connected to it. They show white text, a laptop for a local branch, a cloud when a remote branch points to that commit (`x` and `origin/x` share a label), a pull request icon when one is open, and `+N` when more references point there. Author avatars and commit age are also shown. Author, date and hash columns are optional. Drag the separators between column headers to resize them without overlap; double-click the graph separator to fit it to its lanes. Hover over a label to see its full name when it does not fit.
- The active branch label has a solid colour; other labels are darker. Double-click a label to check out its branch or tag. Hover over `+N` to see the commit's references and double-click the one you want.
- Double-click a label further ahead than its branch, such as the remote label, to move the branch there and check it out if needed. Uncommitted changes are temporarily stashed and reapplied; if there are conflicts, they are left to resolve and the stash is kept. If branches have diverged, the toolbar offers rebase, merge or reset.
- Hide or solo branches from the left pane: hover over the eye to hide a branch and its commits; choose *Solo* from its menu to show only isolated branches. Headers show the visible count (`4/5`), and the toolbar can restore all branches. The choice is saved per repository.
- Stashes appear in the graph above the commit they were created on, with their icon.
- Each commit shows its summary and the rest of its message, dimmed and clipped to fit. A row appears above the history when there are uncommitted changes.
- Ctrl+F searches messages, authors and hashes across the full history. Switch to *Code* to find commits that added or removed text in a file (`git log -S`). Enter and Shift+Enter move through results and load older history as needed.
- Right-click a commit on the active branch to edit its message, move it or drop it without opening the interactive rebase editor. Ctrl+Z undoes each operation.
- A commit's menu can create a branch or tag, check out, interactive rebase, cherry-pick, revert or reset the current branch to that commit (soft, mixed or hard, with confirmation). It also offers menus for branches at that commit and lets you copy the hash, message or branch name. A branch label's menu offers checkout, fast-forward, merge, rebase and interactive rebase onto it.
- To apply a commit to the current branch, choose *Cherry-pick onto current branch* from its menu. In the dialog, *Include source commit reference* is checked by default and adds Git's standard reference to the original commit to the message; clear it to omit the reference. You can follow the reference from the details if the commit is accessible in history within the loading limit. If conflicts occur, resolve them and finish the cherry-pick from the commit box or abort it from the banner.
- Drag a commit onto a visible local branch tip in the graph or branch timeline to choose merge or cherry-pick. If several branches share the tip, select the destination. Ramal requires a clean working tree and switches to that branch when necessary; it stays there if the operation fails. *Prepare merge without committing* changes the index and files but leaves the merge pending for review, conflict resolution, commit or abort. Turn off the hand tool to drag commits in the branch timeline. Cherry-picking merge commits is unavailable in this dialog.
- **Compare:** Ctrl-click a second commit, or choose *Compare with…* from its menu, to show differing files and open each diff. The changes row represents the working tree. On a branch, *Changes x adds to main* shows changes since divergence, like a pull request; *Compare main with x* shows every difference. A checkbox switches between these views, and the right pane shows each side's exclusive commit count.
- **Interactive rebase:** commits to rewrite appear newest first. Move them and mark them pick, reword (edit the message), squash, fixup or drop before starting the rebase. Ctrl+Z undoes changes.

**Branches, remotes, worktrees, stashes and tags** (left)

When creating branches, choose a configured exact name or prefix. Names accept ASCII letters, digits and hyphens, and cannot begin with a hyphen. Configure the global list in Settings or override it in repository settings. Repository rules are stored in `ramal/branch-names.json` in the common Git directory. The selection also applies to branches created with a worktree. Existing branches keep their names.

Branches are grouped by their first name component (such as `feature/` or `release/`). Groups can be collapsed, and remote branches are grouped within each remote. Open a group header’s context menu to delete the group. The confirmation shows the number of branches. Local branches checked out in worktrees are skipped. Local deletion checks whether branches are merged and offers a force option. Successful local deletions can be undone even if some branches could not be deleted. Remote groups can be deleted from the server with confirmation.

- Local branches show ahead and behind counts. Their menus can check out (including in another worktree), fast-forward, merge or rebase onto the current branch, push, create a pull request, rename or delete.
- Remotes: add one, edit its name or URL, fetch one remote or remove it. Remote branches appear underneath, collapsed by default for each remote. A branch menu lets you choose its push remote. The Push button behaves as usual; if there is no upstream and several remotes exist, it lets you choose one. Its context menu also lists all destinations. Pushing to another remote keeps the existing upstream. The arrow beside Push and each branch’s context menu offer force push to a remote. The confirmation defaults to `--force-with-lease` and offers unprotected force with a warning.
- Worktrees: add one with an existing or new branch, open it in a tab or terminal, lock it, remove it or prune its references.
- Stashes: save all files or a selection, with a message and optional untracked files; inspect their contents including untracked files, apply, pop or delete a stash. Git includes all staged files in a partial stash, so the selection must include them. Saving one side of a renamed file currently requires selecting all files.
- GitHub pull requests through `gh`, Gitea pull requests through `gt`, and GitLab merge requests through `glab`: list, open in a browser, check out or create one from a branch. This flow uses the default remote (`origin`, or the first remote if there is no `origin`); the list and details use that remote. The pull requests **+** button creates a request using selected source and target remotes and already published branches, without pushing. Forks must use the same host and repository name.
- For GitHub and Gitea, a pull request menu opens its details, including branches, description and status. The **Files** and **Comments** tabs show changed files and general and inline comments and review summaries. Select a file in **Files** to view its diff. The diff query is limited to 2 MiB. Data is paginated automatically; GitHub limits the file list to 3,000. An open request can be approved with an optional comment and confirmation. You can also request changes or publish a general comment after confirmation. Requesting changes leaves the PR open. An open request can also be closed without merging or submitted for merge, squash or rebase after confirmation. Merging checks the source commit and does not request branch deletion. The forge may queue the merge; check the request status. Approval publishes a review using the CLI account and requires forge permissions. In Gitea, pending review comments may also be published.
- Tags: create lightweight or annotated tags, choose a remote when publishing, and push or delete them on any remote from their menu.

**Patches**

- Use the repository toolbar's patch menu to create or apply a `.patch` file. Choose one or more changed files; the patch captures their current contents relative to HEAD, including staged, unstaged, untracked, binary and renamed files, without changing the index. Files with conflicts and submodules cannot be exported. Applying a patch checks it first and leaves the index untouched; it needs a compatible base and reports conflicts without partially applying changes.

In **Settings → General → Import, export and reset**, export or import a JSON file with portable global preferences, including appearance, language, branch styles and priorities, task links and commit message options. Machine-specific paths, Git identities and repository settings are excluded; AI instructions and task URLs may be included. Import replaces these preferences after confirmation. Resetting global settings restores defaults while retaining repository settings. Repository settings can separately reset styles, priorities, author colours, task link selection and Git/SSH overrides to inherit global defaults. Restart Ramal for Git/SSH changes to take effect.

Repository settings appear in the central pane and group Git and SSH settings, task links, branch styles and author colours into collapsible sections. Global settings also use collapsible sections.

In **Repository author colours**, click an author's colour swatch to choose from the tab palette or set a custom colour.

**Changes and commits** (right)

- File lists for conflicts, unstaged and staged changes, with buttons to stage, unstage, discard and mark resolved, plus *Stage all* and *Unstage all*. Select several files with their checkboxes to stage or unstage them together. *Discard all* asks for confirmation before removing unstaged changes and untracked files. Switch between a path list and folder tree. In the tree, a folder checkbox selects all its files and subfolders for staging or unstaging together. A file menu can open a file, edit it, show its folder, view its history or blame, or ignore it by file, extension or folder through `.gitignore`; a tracked file is then no longer tracked.
- Stage, unstage or discard a diff hunk, or select specific lines (Shift-click for a range) and apply an action only to them. Discards can be undone with Ctrl+Z.
- Commit box with Ctrl+Enter (if nothing is staged, it stages everything), an option to amend the last commit with a warning if it was pushed, current identity and saved identities for changing repository configuration. In a company repository, Ramal uses an email the policy permits without changing Git's configuration; if the identity does not fit, it asks before committing, and also before pushing company-email commits to a remote that is not the company's.
- Undo and redo with Ctrl+Z and Ctrl+Y for commits, amends, merges, rebases, pulls, resets, cherry-picks, reverts, checkouts, and branch, tag and stash creation, renaming or deletion.

**AI commit messages**

[Enterprise mode](docs/modo-empresa.md) lets users import a JSON policy with allowed features, branch names and approved company AI providers. The [HTML generator](docs/generador-empresa.html) creates that file. Choose Codex CLI, GitHub Copilot CLI, or Ollama. Ramal checks Git remotes and identity, and asks for confirmation before sending the diff. The setup guide is in Spanish.

- Enable the feature in Settings → AI and choose Ollama, Codex CLI, GitHub Copilot CLI or Claude Code CLI. For Ollama, configure the URL and an installed model; the app queries models on that server, or you can enter a model name manually. For Codex and Copilot, install and sign in to the corresponding CLI. Click **Refresh models** to query available models from the Codex or Copilot CLI and choose one in the picker; if no model is configured, Ramal selects the default returned by the CLI. If the list cannot be loaded, you can enter a model manually. Choose a language, format, instructions and timeout.
- Stage changes first, then click the sparkle icon beside **Commit**. AI generates the summary and description and fills both fields directly; if either contains text, Ramal asks before replacing it. The staged diff is sent to the selected provider, which may be remote. Generation does not commit or change the index. If staged changes change during generation, the result is rejected.
- The AI diff and excluded binary files are shown for confirmation before sending. Ramal omits blank context lines and index hashes while preserving indentation and changed lines. Configure the size limit in Settings → AI; it defaults to 128 KiB. Paths whose names may indicate secrets or keys are rejected. This detection is limited and does not replace reviewing the content before sending it. Cancellation immediately discards the result; an HTTP request already sent may continue on the server until it completes or times out.
- Claude Code runs with `claude --print`, without tools, without saving a session, in an empty temporary directory; it receives only the staged diff on stdin. Leave the model empty to use Claude Code's default or enter an alias such as `sonnet`.
- Codex and Copilot run non-interactively in an empty temporary directory and receive only the staged diff on stdin. Codex uses a read-only sandbox, does not load user configuration and runs an ephemeral session. Copilot disables custom instructions, extensions and built-in MCP, and receives an empty list of available tools; its CLI stores local session history in its usual data directory. Claude Code is not integrated. See the [`codex exec` reference](https://developers.openai.com/codex/cli/reference), [Copilot CLI programmatic guide](https://docs.github.com/en/copilot/how-tos/copilot-cli/automate-copilot-cli/run-cli-programmatically) and [Copilot session data documentation](https://docs.github.com/en/copilot/concepts/security-governance-and-network-settings/session-data). Ollama integration uses `/api/tags` and `/api/generate`, without streaming or a reasoning request.
- Codex provides the models available to the account through its app-server; Copilot uses an ACP session without sending a prompt. See the [Codex model picker documentation](https://learn.chatgpt.com/docs/app-server#models).

**Diffs and conflicts** (centre)

- Unified or side-by-side view, syntax colours for bat's languages (TypeScript, Vue, TOML, Dockerfile and others), changed parts of lines highlighted, optional whitespace changes and before/after image comparison. Esc closes the view.
- Show only changes or the whole file, unified or side by side; both choices are remembered. A strip beside the scrollbar marks changes. Click it or use Alt+↑ and Alt+↓ to move between them. Drag across lines to select text and copy with Ctrl+C or right-click.
- A commit's files can be shown as a path list or folder tree using the switch above them.
- When viewing a commit's files, filter by filename without case sensitivity. In *All files*, click a file to see its differences in that commit, or use its context menu to edit the current working-tree version; saving leaves the change unstaged. If a historical file no longer exists in the working tree, the editor reports an error. File history follows renames.
- In a comparison, the restore button applies the version from the left or right revision to the working tree, after confirmation. You can also apply selected hunks or lines from either side; Git rejects a patch if the current content does not match. Staged changes stay in the index, and applying hunks or lines can be undone. Binary, added, deleted, renamed files and comparisons that ignore whitespace only support restoring the whole file.
- Code colours: four Ramal styles, derived from CodeCraft, or a theme installed in VS Code, Insiders or VSCodium, imported from Settings → Appearance → Themes. The imported theme also colours the window.
- Choose **Edit in Ramal** from a working-tree file or diff context menu. Edit text, find the next match, and replace one or all matches in the file. Save with **Save** or Ctrl+S (Cmd+S on macOS). The editor uses the configured code theme and supports Ctrl+F to search, Ctrl+H to open replacement, F3 for the next match and Shift+F3 for the previous one (Cmd on macOS).
- Open **Find in files** in the central pane from the toolbar or with Ctrl+Shift+F (Cmd+Shift+F on macOS). Ctrl+F focuses the text, Ctrl+H the replacement, Ctrl+L the path filter, Ctrl+Enter searches and Esc closes it (use Cmd on macOS). Search for literal, case-sensitive text in tracked files and non-ignored new files. The path filter matches a case-insensitive part of a path. Use the filter alone to locate a file by path.
- Open a result to edit it, or confirm **Replace in files** to save replacements in matching files. Search shows up to 500 results; narrow the search if it exceeds this limit and you need to replace across files. Ramal supports UTF-8 text up to 2 MiB and checks whether a file changed on disk before saving. Edited files remain in the working tree for review and staging.
- Double-click or right-click a diff line to open the file in the editor at that line.
- Settings are grouped in tabs: General, Appearance, Branches, Git, Tools, AI and Security. **Settings → Tools** holds the default editor and the list offered by **Open with…** (VS Code, Cursor, Zed, Sublime Text and Notepad++ to begin with). Inside WSL you can start Windows programs. *File applications* open a type (by extension or MIME, such as `docx` or `application/pdf`) with the program you choose; other files use the system's default app. In the conflict editor, *External merge tool* runs `git mergetool` in its own window.
- Conflicts open in a three-pane editor: each side has *Ours*, *Theirs* and *Both* buttons, with an editable result below. You can also choose one side for the whole file.
- A merge, rebase, cherry-pick or revert paused by conflicts shows a banner with an abort option. The commit box finishes the operation or continues the rebase.
- File history lists every commit that changed the file, following renames; select one to see its diff. Blame shows who last changed each line, highlights newer changes and lets you open the commit.
- In a diff opened from file history, use the header arrows to move to the previous or next commit that changed the file without returning to the list. The counter shows its position in the history.
- The diff view can also open in an external window, with file history, comparison and commit details in separate panes. You can open multiple independent comparisons and keep them open when switching or closing tabs. Select a commit in the history to see its changes.

**Toolbar, terminal and app**

- Undo, redo, fetch, pull and push with incoming and outgoing commit counts; create a branch or stash; open a terminal, search, folder in the file manager or editor; refresh with F5.
- Background fetch every few minutes, configurable in Settings; 0 disables it. Only the visible tab fetches periodically; other tabs wait until they take focus, then fetch if their last fetch is older than the interval. Opening a group fetches each repository, staggered. Worktrees of one repository share the time of the last fetch.
- HTTPS authentication: if a remote requests a username and password or token and no credential helper supplies them, a dialog appears and the operation is retried. Credentials stay in memory for that tab; Git's credential helper can save them. Cloning works the same way.
- The **Git log** button next to the terminal shows Git commands issued by Ramal during the session, across all repositories. The panel is an app-wide setting: once you open it in a repository it stays open when you switch tabs and after restarting Ramal, until you close it. The filter shows common actions by default, including checkout, commit, merge, reset, revert, staging and synchronization; it can also include queries or all internal commands, including Git configuration. Temporary history is limited to 2,000 entries per level and can be cleared. URL credentials and configuration values are redacted; commands typed in the terminal and Git or hook subprocesses are not shown.
- Terminal panel with tabs: PowerShell, cmd, Git Bash and WSL on Windows, and available shells on other systems. It uses a real pseudo-terminal (ConPTY on Windows) with colours, scrollback, mouse selection and copy with Ctrl+C when selected, Ctrl+Shift+C or right-click.
- Command palette with Ctrl+P to fuzzy-search actions and branches.
- Navigate changed files with Alt+1 and ↑/↓; Alt+2 focuses the diff, where ↑/↓ scrolls its contents; Tab switches between the panes. Ctrl+Shift+H opens history and Ctrl+Shift+B opens blame; use Cmd on macOS.
- Ctrl+Shift+N opens branch creation at the selected commit; if the changes row is selected or nothing is selected, it uses HEAD. Ctrl+Shift+C copies the last branch selected in the sidebar or the hash of the commit selected in the graph. Context menu shortcuts act on the item whose menu is open. Use Cmd on macOS.
- Manual with F1 or the book icon in the title bar, with an explanation of each part and all shortcuts.
- The manual’s **Common situations** tab offers step-by-step guides for resets, pull request conflicts and other operations. It is also available from the command palette.
- Each guide includes a diagram and saved progress checkboxes. Open it in a separate window while working.
- Avatars: GitHub accounts for GitHub repositories (through `gh` when installed, otherwise the API), the GitLab server's avatar API, or Gravatar using an email hash. Cached on disk and can be disabled.
- Settings include English or Spanish (Spain), zoom, branch column width, graph columns and backgrounds, avatars, notifications, update checks, code themes, background fetch, editor command, default shell, terminal font size and saved identities.
- Under **Settings → General → Zoom by resolution**, select **Add current resolution**, adjust the percentage and click **Apply**. Move Ramal to another monitor to add its resolution. The app applies the percentage automatically when it switches monitors and multiplies it by the system scale. Screens without a profile use **Default zoom**. In WSL, detection depends on which outputs WSLg or the display server exposes.
- Task links: add named URL templates in Settings, such as `https://company.atlassian.net/browse/{task}`, and choose a browser for each. Mark a template **Default for repositories** to apply it to repositories that inherit the default, including those already open. Under **Repository settings → Repository task links**, choose **Use default**, a specific template or **None**, then click **Save repository task template**. Existing repository selections are retained; replace a deleted template manually. A branch menu extracts an uppercase Jira-style key such as `NPH-12536` and opens it with the configured browser or another browser selected from the menu. A custom browser must be an executable name or path.
- In **Settings → Git**, edit the local system's global Git configuration in the integrated editor. It uses `GIT_CONFIG_GLOBAL` when set, otherwise `~/.gitconfig` or the XDG configuration when appropriate. Git validates syntax before saving, and Ramal refuses to overwrite a file changed since it was opened. Included files and WSL Git configuration are not edited here.
- When opening, creating or cloning a repository, the folder picker remembers the last location used when it is still available, including with WSL desktop integration.
- SSH management in **Settings → Git → SSH management**: list and copy public keys, interactively create an RSA 4096-bit key with `ssh-keygen`, and edit the selected environment's SSH configuration. On Windows, WSL distributions can be found to manage their Linux SSH directories. Key creation asks for a passphrase in the integrated terminal and refuses to overwrite an existing filename. Before saving SSH configuration, Ramal checks whether it changed on disk. Windows folders use local Git; WSL folders automatically use that distribution's Git and SSH configuration. In each repository's settings, **Git / SSH** can select a different environment, Git executable or SSH configuration file; restart to apply changes. Before remote operations, unlock protected keys in an SSH agent available to WSL processes.
- On macOS and Linux, SSH questions (password, key passphrase or trust for a new host) appear in a dialog: Ramal acts as `SSH_ASKPASS`.
- Checks GitHub every 12 hours for new versions and shows a download notice; this can be disabled.
- Toasts and a desktop notification when a long operation finishes while the window is in the background.
- Dark, Medium Gray and Light themes based on PhotoCraft's Pro palettes.

## Download

Windows and Linux packages are published on the [releases page](https://github.com/jmmanzano/ramal/releases). Git must be installed. To install a downloaded Debian package:

```bash
sudo apt install ./ramal-linux-amd64.deb
```

On an RPM-based distribution, install `ramal-linux-x86_64.rpm` with `sudo dnf install ./ramal-linux-x86_64.rpm`. AppImage generation is pending in the current workflow.

On WSLg, Ramal uses XWayland so double-clicking the title bar maximizes or restores the window and Windows can show its taskbar icon. To launch it with Wayland, run `RAMAL_WSLG_WAYLAND=1 ramal` from the distribution.

The GitHub workflow builds the Windows executable and installer, and Linux Debian and RPM packages. A tag made from `v` plus the version in `Cargo.toml` publishes a release; a manual workflow run only creates downloadable artifacts.

## Build and run

```bash
cargo run --release                   # start
cargo run --release -- path/to/repo   # open a repository directly
cargo test
```

Linux needs the usual eframe system packages, such as `libxkbcommon-dev`, `libgtk-3-dev` for file dialogs and `libdbus-1-dev` for notifications. Pull requests require the GitHub CLI (`gh`), GitLab CLI (`glab`) or Gitea CLI (`gt`) with an active session. `gt` requires Gitea 28 or later. For Gitea servers on custom domains, sign in with `gt auth login`: Ramal identifies the server from the accounts configured in `gt`. Settings → Forge CLI setup offers a guide to check the tools, open the official instructions, and copy installation and sign-in commands. Run the commands in a terminal in the same environment as Ramal; restart the application if a newly installed CLI is not detected.

When running the Linux app inside WSL, enable **Settings → General → WSL → Use Linux desktop integration in WSL** if the folder picker or links do not use the Linux desktop. This option uses `zenity` to select folders and `xdg-open` to open links; install them inside the Linux distribution and configure its default browser. It is disabled by default. If the Linux browser association points to a Windows launcher such as `wslview`, also change the Linux default browser.

### Inspect the UI without a window

`examples/ui_shot.rs` drives the app without opening a window, using egui_kittest, and saves PNGs:

```bash
cargo run --example ui_shot -- path/to/repo /tmp/shot click:500,266 shot key:Escape shot
```

Available steps: `click:x,y`, `dclick:x,y`, `rclick:x,y`, `cclick:x,y` (Ctrl/Cmd), `sclick:x,y` (Shift), `drag:x1,y1,x2,y2`, `hover:x,y`, `wheel:x,y,dy` (negative scrolls down), `leave`, `open:path` (another repository in a new tab), `key:Name`, `ckey:Name` (Ctrl/Cmd), `type:text`, `wait:ms` and `shot`. The README screenshots were made this way using the light theme and a demo repository.

## Layout

| File | Job |
| --- | --- |
| `src/git.rs` | `git` CLI adapter and parsing for references, history, status, stashes, remotes and searches. |
| `src/branch_styles.rs` | Graph branch colour, width and line pattern rules. |
| `src/graph.rs` | Commit graph lane layout. |
| `src/forge.rs` | Pull and merge requests through `gh`, `glab` and `gt`. |
| `src/avatars.rs` | GitHub, GitLab or Gravatar avatars, cached on disk. |
| `src/update.rs` | New version checks. |
| `src/desktop_entry.rs` | AppImage applications menu entry. |
| `src/shell_path.rs` | On macOS, the login shell PATH for commands Ramal starts. |
| `src/settings.rs` | User settings and their form. |
| `src/i18n.rs` and `src/i18n/es-ES.tsv` | Language selection and Spanish translation catalogue. |
| `src/ssh_manager.rs` | Local or WSL SSH key and configuration management. |
| `src/task_links.rs` | Task URL templates and browser selection. |
| `src/manual.rs` | Feature and keyboard shortcut manual, available with F1. |
| `src/theme.rs` | egui colours, fonts and style based on PhotoCraft Pro themes. |
| `src/icons.rs` | Embedded, tinted Lucide SVG icons. |
| `src/terminal.rs` | Integrated terminal: pty, VT parsing (`vt100`), drawing, keys and selection. |
| `src/repo/mod.rs` | Repository tab: state, background Git operations, undo/redo and toolbar. |
| `src/repo/sidebar.rs` | Branches, remotes, worktrees, stashes, pull requests and tags. |
| `src/repo/branch_filter.rs` | Branches hidden from or isolated in the graph. |
| `src/repo/columns.rs` | Graph column widths and resizing. |
| `src/repo/graph_view.rs` | Commit graph, labels, search and commit menus. |
| `src/repo/detail.rs` | Commit and stash details, changes and commit box. |
| `src/repo/diff.rs` | Loading and display of unified, split and image diffs. |
| `src/repo/patch.rs` | Patch creation and application. |
| `src/repo/highlight.rs` | Syntax colours with syntect and bat syntax definitions via `two-face`. |
| `src/vscode/` | Finding and reading VS Code themes for code and the window. |
| `src/code_theme.rs` | Ramal code styles and active theme. |
| `src/askpass.rs` | SSH questions shown in the window through `SSH_ASKPASS`. |
| `src/repo/conflict.rs` | Three-pane conflict editor. |
| `src/repo/rebase.rs` | Interactive rebase editor and operation list. |
| `src/repo/file_view.rs` | File history and blame. |
| `src/repo/dialogs.rs` | Branch, tag, stash, remote, worktree, pull request and confirmation dialogs. |
| `src/repo/widgets.rs` | Shared UI components: panel headers, file rows, avatars and tabs. |
| `src/app.rs` | Main window, tabs, home page, cloning, palette, settings and notices. |

Assets and their licences: [ATTRIBUTION.md](ATTRIBUTION.md).

## Licence

MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).
