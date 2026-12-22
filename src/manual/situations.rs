//! Practical, read-only guides shown in the manual.
use crate::theme::{self, Tokens};
use egui::{RichText, Ui};
use std::collections::HashMap;

mod diagram;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HelpState {
    #[serde(skip)]
    pub situations: bool,
    #[serde(skip)]
    query: String,
    #[serde(skip)]
    selected: usize,
    completed: HashMap<String, Vec<bool>>,
}

const TOPICS: &[(&str, &[&str])] = &[
    (
        "Reset a branch to an earlier commit",
        &[
            "Check out the branch you want to move. Save uncommitted work in a stash or commit it first, especially before a hard reset.",
            "In the graph, right-click the commit you want the branch to point to. Choose Reset to here and select Soft, Mixed or Hard.",
            "Soft keeps the differences staged. Mixed keeps them in the working tree, unstaged. Hard discards tracked working-tree changes and moves the branch; review the confirmation carefully.",
            "If the commits were already shared, consider Revert commit to record an inverse change. Resetting published history may require a coordinated force push.",
        ],
    ),
    (
        "Resolve a pull request conflict locally",
        &[
            "Identify the pull request’s source and target branches and their remotes. Save uncommitted work and fetch the relevant remotes.",
            "Check out the source branch from the request. Verify it contains the latest source commits. For a fork, check the source remote explicitly before checking out or pushing.",
            "In the sidebar, right-click the target branch (or its remote-tracking branch) and choose Merge into the current branch. This brings the target into the source branch.",
            "Open each conflicted file in Changes. Choose or edit the result, then Save and mark resolved or use Mark resolved after editing externally. Review and commit the merge when all conflicts are resolved. Abort if you need to cancel the operation.",
            "Push the source branch to the correct remote and check the request again. If the target moved in the meantime, you may need to repeat the integration.",
        ],
    ),
    (
        "Resolve conflicts during a rebase",
        &[
            "Open each conflicted file, inspect both sides and edit the result. During a rebase, Ours is the branch being rebased onto and Theirs is the commit being replayed.",
            "Save and mark each file resolved, then use Continue rebase. Repeat if another commit conflicts. Abort cancels the rebase and returns to the original branch state.",
            "If you rebased published commits, coordinate with collaborators before pushing. If a force push is appropriate, prefer force-with-lease and verify the remote and branch.",
        ],
    ),
    (
        "Undo the last commit",
        &[
            "For a local commit, right-click its parent in the graph and use Reset to here. Choose Soft to keep changes staged or Mixed to keep them unstaged.",
            "For a published commit, use Revert commit on that commit to create a new commit that reverses its changes. Resolve any conflicts and review before pushing.",
        ],
    ),
    (
        "Move uncommitted changes to another branch",
        &[
            "In the sidebar, use + beside Stashes to stash your work. Include untracked files if you need them and check the selection before saving.",
            "Check out the destination branch. In Stashes, choose Apply to restore the changes while keeping the stash. Resolve conflicts if any, then verify the files before dropping the stash.",
        ],
    ),
    (
        "Push was rejected",
        &[
            "Fetch the remote and inspect the graph and the branch’s ahead/behind counts. Check that the selected remote and destination branch are correct.",
            "If the remote contains new commits, integrate them with merge or rebase according to your team’s workflow. Resolve conflicts, run your checks and push again. Avoid force pushing over others’ work.",
        ],
    ),
    (
        "Bring one commit onto the current branch",
        &[
            "Check out the destination branch with a clean working tree. Right-click the desired commit and choose Cherry-pick onto current branch.",
            "Review the result. If it conflicts, resolve and stage the files, then use the available action to continue. Abort if you want to cancel the cherry-pick.",
        ],
    ),
];

fn matches_topic(title: &str, steps: &[&str], query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || std::iter::once(title)
            .chain(steps.iter().copied())
            .any(|text| {
                text.to_lowercase().contains(&query)
                    || crate::i18n::tr(text).to_lowercase().contains(&query)
            })
}

pub fn ui(ui: &mut Ui, state: &mut HelpState) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(6.0);
    ui.label(RichText::new(crate::i18n::tr("Step-by-step guides")).font(theme::semibold(15.0)));
    ui.add(
        egui::TextEdit::singleline(&mut state.query)
            .hint_text(crate::i18n::tr("Search situations…"))
            .desired_width(f32::INFINITY),
    );
    let matches: Vec<usize> = TOPICS
        .iter()
        .enumerate()
        .filter(|(_, (title, steps))| matches_topic(title, steps, &state.query))
        .map(|(index, _)| index)
        .collect();
    if matches.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("No matching situations.")).color(t.text_dim));
        return;
    }
    if !matches.contains(&state.selected) {
        state.selected = matches[0];
    }
    ui.add_space(8.0);
    let (title, _) = TOPICS[state.selected];
    egui::ComboBox::from_id_salt("help-topic-select")
        .selected_text(crate::i18n::tr(title))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for index in matches {
                ui.selectable_value(&mut state.selected, index, crate::i18n::tr(TOPICS[index].0));
            }
        });
    let (title, steps) = TOPICS[state.selected];
    ui.add_space(8.0);
    let progress = state.completed.get(title).cloned().unwrap_or_default();
    diagram::ui(ui, state.selected, &progress);
    ui.add_space(8.0);
    ui.separator();
    let completed = state
        .completed
        .entry(title.to_owned())
        .or_insert_with(|| vec![false; steps.len()]);
    completed.resize(steps.len(), false);
    let done = completed.iter().filter(|&&checked| checked).count();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(crate::i18n::tr("Steps")).font(theme::semibold(14.0)));
        ui.label(format!("{done}/{}", steps.len()));
        if ui
            .add_enabled(
                done > 0,
                egui::Button::new(crate::i18n::tr("Clear progress")),
            )
            .clicked()
        {
            completed.fill(false);
        }
    });
    for (index, step) in steps.iter().enumerate() {
        ui.add_space(5.0);
        ui.checkbox(
            &mut completed[index],
            format!("{}. {}", index + 1, crate::i18n::tr(step)),
        );
    }
}

/// A non-modal native viewport sharing the same guide and progress as the manual.
pub fn help_window(ctx: &egui::Context, state: &mut HelpState, open: &mut bool) -> bool {
    if !*open {
        return false;
    }
    let mut dock = false;
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("ramal-help-window"),
        egui::ViewportBuilder::default()
            .with_title(format!("Ramal — {}", crate::i18n::tr("Common situations")))
            .with_inner_size([560.0, 680.0])
            .with_min_inner_size([360.0, 300.0]),
        |ctx, _| {
            if ctx.input(|i| i.viewport().close_requested()) {
                *open = false;
                return;
            }
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(crate::i18n::tr("Common situations"))
                            .font(theme::semibold(16.0)),
                    );
                    if ui.button(crate::i18n::tr("Return to manual")).clicked() {
                        dock = true;
                        *open = false;
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self::ui(ui, state));
            });
        },
    );
    dock
}

#[cfg(test)]
mod tests {
    use super::{HelpState, TOPICS, matches_topic};

    #[test]
    fn progress_round_trips_without_reopening_the_window() -> Result<(), serde_json::Error> {
        let mut state = HelpState::default();
        state.situations = true;
        state
            .completed
            .insert(TOPICS[0].0.to_owned(), vec![true, false]);
        let restored: HelpState = serde_json::from_str(&serde_json::to_string(&state)?)?;
        assert!(!restored.situations);
        assert_eq!(
            restored.completed.get(TOPICS[0].0),
            Some(&vec![true, false])
        );
        Ok(())
    }

    #[test]
    fn search_matches_titles_and_steps() {
        assert!(matches_topic("Reset", &["Keep staged changes"], " reset "));
        assert!(matches_topic("Reset", &["Keep staged changes"], "STAGED"));
        assert!(!matches_topic("Reset", &["Keep staged changes"], "remote"));
        assert!(matches_topic("Reset", &[], ""));
    }

    #[test]
    fn spanish_catalog_covers_guides() {
        let catalog: std::collections::HashSet<&str> = include_str!("../i18n/es-ES.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t').map(|(key, _)| key))
            .collect();
        for (title, steps) in TOPICS {
            assert!(catalog.contains(title), "Missing translation: {title}");
            assert!(!steps.is_empty(), "Empty guide: {title}");
            for step in *steps {
                assert!(catalog.contains(step), "Missing translation: {step}");
            }
        }
        for label in [
            "Common situations",
            "Search situations…",
            "No matching situations.",
            "Step-by-step guides",
        ] {
            assert!(catalog.contains(label), "Missing translation: {label}");
        }
    }
}
