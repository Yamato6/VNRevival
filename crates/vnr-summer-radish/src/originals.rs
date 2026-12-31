//! The games saved with the original program, `SAVE\\LOCALnnnn.DAT`, to go
//! on with them here. Nothing is written there.
//!
//! The list is that of the original's load dialog (`SaveMenu_ListSlots`
//! `0x10003530`): the quick save, then slots 0 to 49, with the title and
//! comment that the game's profile (`SMRADISH.INI`, `SummerRadish2.INI`)
//! keeps for each.

use std::path::{Path, PathBuf};

use overflow_mainsystem::ini::Profile;
use overflow_mainsystem::xml_save::{LocalData, Record, Value, slots as original};
use vnr_core::OriginalSave;
use vnr_core::saves::SlotSummary;

fn path(root: &Path, slot: u32) -> Option<PathBuf> {
    vnr_core::resolve_ci(root, &format!("SAVE/LOCAL{slot:04}.DAT")).filter(|p| p.is_file())
}

/// The slots with a file, in the order of the original's list.
pub fn slots(root: &Path) -> Vec<u32> {
    std::iter::once(original::QUICK)
        .chain(0..original::SLOTS)
        .filter(|&slot| path(root, slot).is_some())
        .collect()
}

/// The recorded steps of a save.
pub fn read(root: &Path, slot: u32) -> Result<Vec<Record>, String> {
    let path = path(root, slot).ok_or("this save is no longer there")?;
    let data = std::fs::read(&path).map_err(|e| e.to_string())?;
    let data = LocalData::parse(&data).map_err(|e| format!("this save cannot be read: {e}"))?;
    Ok(data.records)
}

/// The date of a title as VNRevival writes it, and what follows it, from
/// `2004年 8月15日(日)  9時 5分　プロローグ`; Summer Radish 2's titles
/// (`EasySaveLoad.sdll`) are the date alone.
fn split_title(title: &str) -> Option<(String, &str)> {
    let (date, progress) = title.split_once('\u{3000}').unwrap_or((title, ""));
    let numbers: Vec<u32> = (date.split(|c: char| !c.is_ascii_digit()))
        .filter_map(|n| n.parse().ok())
        .collect();
    let [year, month, day, hour, minute] = numbers[..] else {
        return None;
    };
    let date = format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}");
    Some((date, progress))
}

/// The saves of the original, whose titles are in `profile` (`CONFIG.INI`
/// `ProfileName`). `last_line` gives the last text of some steps, with
/// the names of the save; `progress` says whether titles name the
/// progress (`進行状況`, Ver1.1).
pub fn list(
    root: &Path,
    profile: Option<&str>,
    progress: bool,
    last_line: impl Fn(&[Record], &dyn Fn(usize) -> Option<String>) -> Option<String>,
) -> Vec<OriginalSave> {
    let profile = profile
        .and_then(|profile| vnr_core::resolve_ci(root, profile))
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|data| overflow_mainsystem::ini::read_profile(&data).ok());
    slots(root)
        .into_iter()
        .map(|slot| OriginalSave {
            id: slot,
            label: if slot == original::QUICK {
                "Q".into()
            } else {
                format!("{:02}", slot + 1)
            },
            summary: summary(root, slot, profile.as_ref(), progress, &last_line),
        })
        .collect()
}

fn summary(
    root: &Path,
    slot: u32,
    profile: Option<&Profile>,
    progress: bool,
    last_line: impl Fn(&[Record], &dyn Fn(usize) -> Option<String>) -> Option<String>,
) -> SlotSummary {
    let kept = |what: &str| {
        let text = profile?.get("SaveData", &format!("{what}{slot:03}"))?;
        (!text.is_empty()).then(|| text.to_string())
    };
    let steps = match read(root, slot) {
        Ok(steps) => steps,
        Err(e) => {
            return SlotSummary {
                saved_at: String::new(),
                chapter: kept("Title").unwrap_or_default(),
                excerpt: format!("({e})"),
            };
        }
    };
    let data = LocalData { records: steps };
    let locals = data.last_checkpoint().map(|(_, l)| l).unwrap_or_default();
    let text = |name: &str| match locals.get(name) {
        Some(Value::Str(text)) => Some(text.as_str()),
        _ => None,
    };
    let title = kept("Title");
    let (saved_at, chapter) = match title.as_deref().map(|t| (t, split_title(t))) {
        Some((_, Some((date, progress)))) => (date, progress.to_string()),
        Some((title, None)) => (String::new(), title.to_string()),
        None if progress => {
            let progress = original::progress(text(original::PROGRESS));
            (String::new(), progress.to_string())
        }
        None => Default::default(),
    };
    let name = |n: usize| text(&format!("PlayerName{n:02}")).map(str::to_string);
    SlotSummary {
        saved_at,
        chapter,
        excerpt: kept("Comment")
            .or_else(|| last_line(&data.records, &name))
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_have_a_date_and_a_chapter() {
        let title = original::title(2004, 8, 15, 0, 9, 5, "プロローグ");
        let (date, progress) = split_title(&title).unwrap();
        assert_eq!(
            (date.as_str(), progress),
            ("2004-08-15 09:05", "プロローグ")
        );
        assert_eq!(split_title("名前"), None);
        let (date, progress) = split_title("2026年12月30日(水) 21時58分").unwrap();
        assert_eq!((date.as_str(), progress), ("2026-12-30 21:58", ""));
        assert_eq!(split_title("2004年\u{3000}名前"), None);
    }
}
