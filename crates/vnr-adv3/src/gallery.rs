//! The gallery and the music list of the extras.
//!
//! The original's gallery (`sys d1`, table at `0x44d8c8`) is out of reach
//! and names pictures the game does not have (`EV01a`), so the gallery is
//! built from the event pictures of the pack: `EVnnNNx.evd`, one entry per
//! number `nn`, one variant per letter `x`. The `EVnnHNx` pictures are
//! left out: `lib.obj` shows them only with flags 42-48 set, and no script
//! sets those. The music is the `srNNN` tracks of the sound pack; the
//! original's music room (`sys d0`, never called) has no titles but
//! pictures, so they are numbered.

/// Gallery entries: the variants of each event picture, by name without
/// extension, in order.
pub fn pictures(names: &[String]) -> Vec<Vec<String>> {
    let mut found: Vec<String> = names
        .iter()
        .filter_map(|n| {
            let upper = n.to_ascii_uppercase();
            let stem = upper.strip_suffix(".EVD")?;
            let b = stem.as_bytes();
            let ours = b.len() == 7
                && stem.starts_with("EV")
                && b[2].is_ascii_digit()
                && b[3].is_ascii_digit()
                && &stem[4..6] == "NN"
                && b[6].is_ascii_uppercase();
            // Keep the pack's spelling (`EV01NNa`).
            ours.then(|| n[..n.len() - 4].to_string())
        })
        .collect();
    found.sort_by_key(|n| n.to_ascii_uppercase());
    found.dedup_by_key(|n| n.to_ascii_uppercase());
    let mut entries: Vec<Vec<String>> = Vec::new();
    for name in found {
        match entries.last_mut() {
            Some(e) if e[0][..4].eq_ignore_ascii_case(&name[..4]) => e.push(name),
            _ => entries.push(vec![name]),
        }
    }
    entries
}

/// Music tracks: the numbers of the `srNNN.ADPS` of the sound pack.
pub fn tracks(names: &[String]) -> Vec<i32> {
    let mut tracks: Vec<i32> = names
        .iter()
        .filter_map(|n| {
            let upper = n.to_ascii_uppercase();
            let digits = upper.strip_prefix("SR")?.strip_suffix(".ADPS")?;
            (digits.len() == 3).then(|| digits.parse().ok())?
        })
        .collect();
    tracks.sort_unstable();
    tracks.dedup();
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pictures_group_by_number() {
        let found = pictures(&names(&[
            "EV09NNb.EVD",
            "EV09NNa.EVD",
            "EV09HNa.EVD",
            "EV09NNa.ANM",
            "EV10NNa.EVD",
            "BG01a.EVD",
            "EV01NNa.EVD",
        ]));
        assert_eq!(
            found,
            vec![
                vec!["EV01NNa".to_string()],
                vec!["EV09NNa".to_string(), "EV09NNb".to_string()],
                vec!["EV10NNa".to_string()],
            ]
        );
    }

    #[test]
    fn tracks_are_numbered() {
        let found = tracks(&names(&[
            "sr002.ADPS",
            "se001.ADPS",
            "sr001.ADPS",
            "sr01.ADPS",
        ]));
        assert_eq!(found, vec![1, 2]);
    }
}
