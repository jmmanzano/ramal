//! The manual (F1, or the book in the title bar): what ramal does and its keyboard shortcuts.

use egui::{RichText, Ui};

use crate::theme::{self, Tokens};

mod situations;
pub use situations::{HelpState, help_window};

/// Navigation shared by the manual and the practical guides.
pub fn navigation(ui: &mut Ui, state: &mut HelpState) {
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut state.situations, false, crate::i18n::tr("Manual"));
        ui.selectable_value(
            &mut state.situations,
            true,
            crate::i18n::tr("Common situations"),
        );
    });
    ui.separator();
}

pub fn contents(ui: &mut Ui, state: &mut HelpState) {
    if state.situations {
        situations::ui(ui, state);
    } else {
        self::ui(ui);
    }
}

/// Ctrl, or Cmd on macOS, as the shortcuts are written.
fn command() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    }
}

/// What each part of the window does: (title, points).
const FEATURES: &[(&str, &[&str])] = &[
    (
        "Repositories and tabs",
        &[
            "Open, create or clone a repository from the start page; recent ones are listed there.",
            "On New tab, assign labels to recent repositories. Right-click a label heading to open or close all its repositories and choose a shared icon and colour. If several labels have a style, the first in label order takes precedence; without a styled label, the individual style is shown. Closing respects editor protection and skips busy repositories.",
            "One tab per repository. Changes made elsewhere (editor, terminal) show up by themselves.",
            "Right-click a tab to give it its own icon and highlight colour.",
            "Settings › Appearance › Themes: four code styles, or a VS Code theme imported from your VS Code, which colours the whole window. The palette icon switches between Dark, Medium Gray and Light.",
            "Settings and repository settings are organised into collapsible sections; open a section to change its options.",
            "Background fetch runs only in the visible tab. Other tabs fetch when they take focus, if their last fetch is older than the interval. Opening a group fetches each of its repositories, staggered. Manual fetch is unchanged.",
            "Settings › General › Updates: choose the stable channel or the latest channel, which also includes release candidates. Changing the channel checks again when updates are enabled.",
            "In Settings › Security, open an RPOL file and verify its public key fingerprint with your administrator. If the policy requires an email, enter it before working. The email is included in the local audit.",
            "An enterprise policy can allow only repositories with authorised remotes, or also allow repositories with no remotes. Ramal checks the effective fetch and push URLs periodically and blocks the repository when they no longer comply. These restrictions do not control Git outside Ramal.",
            "Enterprise security shows allowed and disabled features with icons. Open AI setup guide for installation and sign-in instructions for Codex, Copilot, Ollama or a company gateway.",
            "Import an RPOL file to load its signed policy and public key together. Company AI email patterns are checked against the signed-in Codex account. Repository tabs show the associated company.",
            "Export a local audit file in Enterprise security to review signed policy observations. The audit uses the local clock and cannot prove uninterrupted use.",
            "In Settings › General, use Add current resolution to save a zoom percentage for the monitor showing Ramal. Move the window to another monitor to add its resolution. Screens without a profile use Default zoom.",
            "Drag a tab along the strip to reorder the tabs.",
        ],
    ),
    (
        "Git, SSH and tasks",
        &[
            "The folder picker starts at the last location used to open, create or clone a repository, when that folder is available.",
            "WSL folders use their distribution's Git automatically; other folders use local Git. Use Git / SSH in the repository settings to override its environment, executable or SSH config, then restart ramal.",
            "In Settings › Git, edit the local system's global Git configuration in the integrated editor. Git validates the syntax before saving; external edits are detected. Included files and WSL Git configurations are not edited.",
            "In Settings, manage public SSH keys and edit SSH config for the local system or a WSL distribution. Key generation asks for a passphrase in the terminal.",
            "WSL Git uses its distribution's SSH configuration. Protected keys must be unlocked in an SSH agent available to WSL processes.",
            "In Settings › General › Import, export and reset, export or import portable global preferences as JSON, or restore global defaults. Repository settings has a separate reset for its styles, priorities, author colours, task link and Git/SSH overrides. Both resets ask for confirmation.",
            "In Settings › Branches › Task links, add a URL template and mark Default for repositories to use it in repositories that inherit the default. In Repository settings › Repository task links, choose Use default, a specific template or None, then save. Right-click a branch to open its task.",
        ],
    ),
    (
        "Graph",
        &[
            "When creating a branch, select a configured name or prefix. The suffix accepts ASCII letters, numbers and hyphens and cannot start with a hyphen. Configure the global list in Settings or override it in repository settings; the same rules apply when creating a worktree branch.",
            "In the branch timeline, background and line colours distinguish commits reachable from loaded remote-tracking refs from other local commits. This depends on the available history and the last fetch. Remote branches in the sidebar are collapsed by default.",
            "In Settings › Branches › Global branch priorities, order branch name patterns to choose which branch owns shared history in the branch timeline. In Repository settings › Repository branch priorities, enable and save a separate list to override the global one.",
            "A double line with a diamond connects branches pointing to the same commit; hover over the diamond to see the branch names.",
            "In the commit context menu, use Remote branches to check out a visible remote branch as a local branch.",
            "Use + and − to adjust branch graph spacing, and enable the hand to drag its background.",
            "A house marks the current commit. Use the floating house button to return to it when it is loaded.",
            "In the branch timeline, an extra ring marks commits with Git tags. Hover to see the tags and use the context menu to check one out. Branch names stay visible while scrolling along their lanes.",
            "In the branch timeline, each commit checked out in a worktree has a house badge beside it: filled for the worktree open in this tab, outlined for the others, named when there are at most four worktrees. Click an outlined badge to open that worktree in its own tab; hover for its name and path.",
            "In the branch timeline, loaded stashes appear in their own lanes; select one or use its context menu to apply, pop or drop it. Dashed accent-coloured lines mark recorded cherry-pick sources and error-coloured lines mark recorded reverts. These links require the original Git message reference and both commits to be loaded and visible.",
            "Click a connection to select it and its destination commit. Connected branches use separate rows.",
            "Hover over a merge, cherry-pick or revert connection to see its commits. Right-click the connection to navigate to the destination or a loaded and visible parent or source.",
            "In Repository settings › Repository author colours, enable Colour commits by author and choose colours for authors in the loaded history. Authors without a configured colour use the graph colour.",
            "Every branch with its pill on its latest commit: solid for the checked-out one, a laptop when it is local, a cloud when a remote has it.",
            "Double-click a pill to check that branch out; hover +N to see every branch of the commit, and right-click any of them.",
            "A pill too narrow for its name shows it whole while the pointer is on it.",
            "Drag the bars between the column headers to resize the columns; double-click the graph's bar to fit it to its lanes again.",
            "Double-click a branch's pill further on than the branch (its remote, say) to move the branch there: your uncommitted changes are stashed and brought back on top. When the two have diverged, the toolbar offers to rebase, merge or reset instead.",
            "Hover a branch in the left pane for its eye: hide it from the graph, or right-click it and Solo to draw only that one. The headers count the branches shown; the toolbar shows them all again.",
            "Right-click a commit or a pill for branches, tags, merge, rebase, cherry-pick, revert, reset and more.",
            "When cherry-picking a commit, keep “Include source commit reference” checked to append a link to the original commit. Clear it to omit the reference.",
            "Drag a commit onto a visible local branch tip to merge or cherry-pick it. Choose the destination if branches share the tip. Ramal requires a clean working tree and switches to the destination branch; it stays there if the operation fails. Choose “Prepare merge without committing” to review changes and resolve conflicts before committing or aborting. Turn off the hand tool to drag commits in the branch timeline. Cherry-picking merge commits is not available in this dialog. Right-click a branch and choose “Merge … with message” to write the merge message yourself, add messages from the branch’s commits or from earlier Ramal messages, and keep a merge commit even when Git could fast-forward.",
            "Search messages, authors and hashes, or switch to Code to find the commits that added or removed some text.",
            "Interactive rebase: reorder, reword, squash, fix up or drop commits, then start it.",
            "Right-click a commit of the checked-out branch to edit its message, move it up or down, or drop it, without the rebase screen.",
            "Stashes show in the graph as dashed boxes above the commit they were made on; click one to see it, right-click it to apply, pop or drop it.",
        ],
    ),
    (
        "Compare",
        &[
            "Ctrl+click a second commit to list the files that differ between the two (the changes row is the working tree).",
            "On a branch's menu, “Changes x adds to main” shows what it changed since they diverged, like a pull request; “Compare main with x” shows every difference.",
            "In a comparison, restore a file or apply selected lines or a hunk from either side to the working tree. Git rejects patches whose context does not match; the index stays unchanged.",
        ],
    ),
    (
        "Changes and commits",
        &[
            "Stage, unstage or discard whole files from the right pane. Select several files to stage or unstage them together, or confirm Discard all to discard unstaged changes and untracked files. Double-click a file to stage or unstage it.",
            "In a file's diff, stage, unstage or discard one hunk, or click the lines you want and act on only those.",
            "A diff shows only the changes or the whole file, unified or side by side, and remembers both. Drag over its lines to select text and Ctrl+C to copy it; the strip by the scrollbar marks where the changes are, and the arrows (Alt+Up / Alt+Down) jump between them.",
            "Use the open-in-new-window button in a diff to open an independent comparison, with file history on the left and commit files on the right. Open multiple windows and switch tabs without losing their selections. Close each window when finished.",
            "View changed files as a list of paths or a tree of folders using the switch above them.",
            "In the folder tree, use a folder's checkbox to select or clear all its files, including subfolders. Then use Stage selected or Unstage selected.",
            "Use the arrow beside Push or right-click Push to choose a remote and force-push the current branch to the same name. The confirmation defaults to force-with-lease. Forcing without the lease can overwrite others’ changes.",
            "The editor uses the selected code theme. Ctrl+F focuses search, Ctrl+H focuses replacement, F3 finds the next match and Shift+F3 the previous one (use Cmd on macOS).",
            "In All files, click a file to see its changes in the selected commit. Use its context menu to edit the current working-tree version; saving leaves the change unstaged.",
            "Choose Edit in Ramal from a working-tree file's menu to edit UTF-8 text. Use Find next, Replace next or Replace all in file, then save with Ctrl+S (Cmd+S on macOS).",
            "Find in files (Ctrl+Shift+F) opens in the central pane and searches tracked and non-ignored untracked files for literal text. Ctrl+F, Ctrl+H and Ctrl+L focus the search, replacement and path filter; Ctrl+Enter searches and Esc closes it (use Cmd on macOS). Open a result to edit, or confirm Replace in files to write the replacements to disk.",
            "Double-click a line of a diff (or right-click it) to open the file in your editor at that line; the <> button opens it at the first change. The editor is set in Settings.",
            "In Settings › Tools, choose the default editor and the editors that Open with… offers. In WSL, turn on Windows programs to open editors and files from Windows. File applications open a file type with the program you choose, by extension or MIME type; other files use the system's default app. In the conflict editor, External merge tool runs git mergetool in its own window.",
            "Enable AI commit messages in Settings and choose Ollama, Codex CLI, GitHub Copilot CLI or Claude Code CLI. Configure Ollama's server and model, or install and sign in to the chosen CLI. Click Refresh models to query the Codex or Copilot CLI and choose a model, or enter one manually. Click the sparkle beside Commit to generate a summary and description from staged changes; Ramal fills both fields directly and asks before replacing existing text. CLI providers run in a temporary empty directory with execution restricted; Claude Code runs in print mode with tools disabled; the staged diff is sent to the selected provider. Copilot CLI stores its local session history in its usual data directory.",
            "Before sending, review the diff and the list of excluded binary files. Confirm to send or cancel. In personal AI settings, set the maximum diff size in KiB; the default is 128.",
            "Write the summary and description and commit; reuse earlier messages from History; amend the last commit; pick the identity you commit as. In a company repository Ramal chooses a permitted email; when the identity does not fit, or a push would send company-email commits to a remote that is not the company's, Ramal asks first.",
            "Double-click a commit's message in the right pane to edit it (any commit of the checked-out branch with no merges after it).",
            "Undo and redo commits, merges, rebases, resets, checkouts, branches, tags and stashes.",
        ],
    ),
    (
        "Branches, remotes and more",
        &[
            "Left pane: local branches with ahead / behind counts, remotes, worktrees, stashes, pull requests and tags.",
            "Pull requests use gh for GitHub, glab for GitLab and gt for Gitea. Install and sign in to the corresponding CLI. For a custom Gitea host, sign in with gt auth login so Ramal can identify it. gt requires Gitea 28 or later. The origin remote is used, or the first remote if origin is absent.",
            "In Settings, open Forge CLI setup to check the tools, open official installation instructions and copy installation and sign-in commands. Run them in a terminal in the same environment as Ramal; restart Ramal if a newly installed CLI is not found.",
            "Forge CLI setup has a tab for each tool. Check authenticated accounts to see the host, user and authentication status. Enterprise policies can restrict the tools Ramal may run.",
            "For GitHub and Gitea, right-click a pull request and choose Pull request details to inspect its description, branches and status. Files and Comments show changed files and conversations with automatic pagination; GitHub limits the file list to 3000. Select a file in Files to view its diff. The diff is limited to 2 MiB. Request changes, publish a general comment or close an open request without merging, with confirmation. Closing keeps the branches. Merge an open request after choosing a method and confirming; check its state because the forge may queue it. Use the pull requests + button to create a request from published source and target remote branches without pushing. Approve an open request with an optional comment and confirmation using the signed-in CLI account. Gitea may also publish pending review comments. In enterprise mode, these details require the pull requests permission.",
            "Conflicts open in a three-pane editor with Ours, Theirs and Both for each conflict.",
            "Right-click a file for its history and blame.",
            "Context menu shortcuts act on the item whose menu is open.",
            "A terminal panel with tabs, in the repository's folder.",
            "The Git log button shows recent commands across repositories. Choose operations, queries or all commands; use Clear to empty the temporary history. The panel stays open across repositories and restarts until you close it.",
            "When ssh needs a password, a key's passphrase or to trust a new host, ramal asks in a dialog (macOS and Linux).",
        ],
    ),
];

/// Keyboard and mouse shortcuts: (keys, what they do). `Cmd` stands for Ctrl outside macOS.
const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    (
        "Window",
        &[
            ("Cmd+T", "New tab"),
            ("Cmd+W", "Close the tab (or middle-click it)"),
            ("Cmd+Shift+T", "Reopen the tab closed last"),
            ("Cmd+P", "Command palette: every action and branch"),
            ("F5", "Reload the repository"),
            ("F1", "This manual"),
        ],
    ),
    (
        "Graph",
        &[
            ("↑ / ↓", "Previous / next commit"),
            ("Cmd+F", "Search commits"),
            (
                "Cmd+Shift+C",
                "Copy the selected branch name or commit hash",
            ),
            (
                "Cmd+Shift+N",
                "Create a branch at the selected commit, or HEAD",
            ),
            ("Enter / Shift+Enter", "Next / previous search result"),
            ("Cmd+click", "Compare with the selected commit"),
            (
                "Double-click a pill",
                "Check out that branch or tag, or move it there",
            ),
            ("Esc", "Close the diff, comparison or search"),
        ],
    ),
    (
        "Changes",
        &[
            ("Cmd+Enter", "Commit (from the message fields)"),
            ("Alt+1", "Focus the changed files list"),
            ("↑ / ↓", "Select a file, or scroll the focused diff"),
            ("Alt+2", "Focus the open diff"),
            ("Tab", "Switch between changed files and the diff"),
            ("Cmd+Shift+H", "Open the file history"),
            ("Cmd+Shift+B", "Open the file blame"),
            ("Alt+↑ / Alt+↓", "Previous / next change in a diff"),
            (
                "Click / Shift+click",
                "Pick lines in a diff, or a range of them",
            ),
            ("Cmd+Z", "Undo"),
            ("Cmd+Y / Cmd+Shift+Z", "Redo"),
        ],
    ),
    (
        "Context menus",
        &[
            (
                "Cmd+Shift+C",
                "Copy the selected item's name, path, hash or URL",
            ),
            (
                "Cmd+Shift+O",
                "Open the file or pull request, or check out the branch",
            ),
            ("Cmd+Shift+E", "Open the file in the editor"),
            ("Cmd+Shift+N", "Create a branch here"),
            ("Cmd+Shift+F", "Fetch the remote"),
            ("Cmd+Shift+H / B", "Open the file history or blame"),
        ],
    ),
    (
        "Terminal",
        &[
            (
                "Cmd+C",
                "Copy the selection (without one, it goes to the shell)",
            ),
            ("Cmd+Shift+C", "Copy the selection"),
        ],
    ),
];

/// Draws the manual's contents.
pub fn ui(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let heading = |ui: &mut Ui, text: &str| {
        ui.add_space(10.0);
        ui.label(
            RichText::new(crate::i18n::tr(text).to_uppercase())
                .font(theme::semibold(10.5))
                .color(t.text_faint),
        );
        ui.add_space(2.0);
    };

    for (title, points) in FEATURES {
        heading(ui, title);
        for point in *points {
            // The bullet on the left, the text wrapping beside it.
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new("•").color(t.text_faint));
                ui.add(
                    egui::Label::new(
                        RichText::new(crate::i18n::tr(point).replace("Ctrl", command()))
                            .color(t.text_dim),
                    )
                    .wrap(),
                );
            });
        }
    }

    ui.add_space(8.0);
    ui.separator();
    for (title, keys) in SHORTCUTS {
        heading(
            ui,
            &if crate::i18n::is_spanish() {
                format!("Atajos: {}", crate::i18n::tr(title))
            } else {
                format!("{title} shortcuts")
            },
        );
        egui::Grid::new(("manual_keys", *title))
            .num_columns(2)
            .spacing([16.0, 6.0])
            .min_col_width(170.0)
            .show(ui, |ui| {
                for (combo, what) in *keys {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (n, part) in crate::i18n::tr(combo).split(" / ").enumerate() {
                            if n > 0 {
                                ui.label(RichText::new("/").color(t.text_faint));
                            }
                            key_chip(ui, &part.replace("Cmd", command()));
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr(what)).color(t.text_dim));
                    ui.end_row();
                }
            });
    }
}

/// A key combination drawn like a keycap.
fn key_chip(ui: &mut Ui, keys: &str) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::new()
        .fill(t.field)
        .stroke(egui::Stroke::new(1.0, t.field_border))
        .corner_radius(t.radius_sm)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(keys).font(theme::mono(11.5)).color(t.text));
        });
}

#[cfg(test)]
mod tests {
    use super::{FEATURES, SHORTCUTS};

    #[test]
    fn spanish_catalog_covers_the_manual() {
        let catalog: std::collections::HashSet<&str> = include_str!("i18n/es-ES.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t').map(|(key, _)| key))
            .collect();
        for (title, points) in FEATURES {
            assert!(catalog.contains(title), "Missing manual section: {title}");
            for point in *points {
                assert!(
                    catalog.contains(point),
                    "Missing manual translation: {point}"
                );
            }
        }
        for (title, shortcuts) in SHORTCUTS {
            assert!(catalog.contains(title), "Missing shortcut section: {title}");
            for (_, description) in *shortcuts {
                assert!(
                    catalog.contains(description),
                    "Missing shortcut translation: {description}"
                );
            }
        }
    }
}
