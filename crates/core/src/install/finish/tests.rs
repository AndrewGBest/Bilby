use super::*;
use crate::model::{AppId, SourceKind};

fn summary() -> AppSummary {
    AppSummary::new(AppId::new(SourceKind::GitHub, "kestrel-sh/kestrel"), "kestrel")
}

fn placed(file: &str) -> Outcome {
    Outcome {
        message: format!("Installed to {file}"),
        file: Some(PathBuf::from(file)),
        store_managed: true,
        flatpak_app: None,
    }
}

fn done<'a>(summary: &'a AppSummary, outcome: &'a Outcome) -> Done<'a> {
    Done {
        summary,
        name: "Kestrel",
        version: "2.1.0",
        label: "AppImage · x86_64",
        file_name: "Kestrel-2.1.0-x86_64.AppImage",
        outcome,
        before: None,
        is_bilby: false,
        kept_at: None,
        seen: None,
        offered: None,
        now: 1_800_000_000,
    }
}

#[test]
fn who_keeps_what_an_install_puts_on_the_device() {
    assert_eq!(keeper(&Action::ShowCommand), Keeper::Nobody);
    assert_eq!(keeper(&Action::OpenStore), Keeper::Nobody);
    assert_eq!(keeper(&Action::Torrent), Keeper::Nobody);
    assert_eq!(keeper(&Action::RunCommand), Keeper::System);
    assert_eq!(keeper(&Action::BuildFromAur), Keeper::System);
    assert_eq!(keeper(&Action::PlaceAppImage), Keeper::Library);
}

#[test]
fn a_placed_app_goes_in_the_menu_and_its_old_file_goes() {
    let (summary, outcome) = (summary(), placed("/apps/Kestrel-2.1.0.AppImage"));
    let mut before = InstalledApp::new(&summary, "2.0.0", "AppImage", "Kestrel-2.0.0.AppImage", 1);
    before.store_managed = true;
    before.path = Some("/apps/Kestrel-2.0.0.AppImage".into());
    let finished = finish(Done { before: Some(&before), ..done(&summary, &outcome) });
    assert_eq!(finished.entry.name, "Kestrel", "the name the person saw");
    assert_eq!(finished.entry.path.as_deref(), Some("/apps/Kestrel-2.1.0.AppImage"));
    assert_eq!(
        finished.steps,
        [
            Step::MenuEntry {
                id: finished.entry.id.clone(),
                name: "Kestrel".into(),
                file: "/apps/Kestrel-2.1.0.AppImage".into()
            },
            Step::RemoveOld("/apps/Kestrel-2.0.0.AppImage".into()),
        ]
    );
    assert_eq!(finished.message.as_deref(), Some("Installed to /apps/Kestrel-2.1.0.AppImage. It is in your app menu."));
    assert_eq!(finished.update, UpdateStatus::UpToDate);
    // The same file again (a reinstall): nothing to take away.
    let mut same = before.clone();
    same.path = Some("/apps/Kestrel-2.1.0.AppImage".into());
    assert!(!finish(Done { before: Some(&same), ..done(&summary, &outcome) })
        .steps
        .iter()
        .any(|step| matches!(step, Step::RemoveOld(_))));
}

#[test]
fn bilby_itself_points_its_own_entry_at_the_new_copy() {
    let (summary, outcome) = (summary(), placed("/apps/Bilby-0.3.0.AppImage"));
    let finished = finish(Done { is_bilby: true, version: "0.3.0", ..done(&summary, &outcome) });
    assert_eq!(finished.steps, [Step::BecomeStore("/apps/Bilby-0.3.0.AppImage".into())], "no second menu entry");
    assert!(finished.message.unwrap().starts_with("Crumpet Store 0.3.0 is on this device."));
}

#[test]
fn an_app_found_on_the_computer_stays_where_the_person_keeps_it() {
    let (summary, outcome) = (summary(), placed("/apps/Kestrel.AppImage"));
    let kept = PathBuf::from("/home/someone/Apps/Kestrel.AppImage");
    let finished = finish(Done { kept_at: Some(kept.clone()), ..done(&summary, &outcome) });
    assert_eq!(finished.entry.path.as_deref(), Some("/home/someone/Apps/Kestrel.AppImage"));
    assert_eq!(finished.entry.found_at, "/home/someone/Apps/Kestrel.AppImage");
    assert!(!finished.entry.store_managed, "the person's file, not the store's to delete");
    assert!(finished.steps.is_empty(), "no menu entry of the store's for it");
}

#[test]
fn an_older_version_chosen_on_purpose_leaves_its_update_to_come() {
    let (summary, outcome) = (summary(), placed("/apps/Kestrel-2.1.0.AppImage"));
    let finished = finish(Done { offered: Some(("2.2.0", "AppImage".into())), ..done(&summary, &outcome) });
    assert_eq!(finished.update, UpdateStatus::Available { version: "2.2.0".into(), label: "AppImage".into() });
    let current = finish(Done { offered: Some(("2.1.0", "AppImage".into())), ..done(&summary, &outcome) });
    assert_eq!(current.update, UpdateStatus::UpToDate);
}

#[test]
fn who_published_it_is_kept_when_nothing_new_was_found_out() {
    let (summary, outcome) = (summary(), placed("/apps/Kestrel.AppImage"));
    let mut before = InstalledApp::new(&summary, "2.0.0", "AppImage", "x", 1);
    before.seen = Some(crate::guard::Seen::default());
    let finished = finish(Done { before: Some(&before), seen: None, ..done(&summary, &outcome) });
    assert_eq!(finished.entry.seen, before.seen);
}
