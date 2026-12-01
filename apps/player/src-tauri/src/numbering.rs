//! Which of TMDB's episodes a file is. Most files say so themselves; anime often counts through ("Show - 137"), where
//! TMDB has seasons. A file's own number is never changed: this only says where its name and picture come from.
//!
//! In this order: the season and number as they are; a show TMDB numbers through its seasons; counted through the
//! seasons; TMDB's own absolute order. Names the files give are compared: where most of them disagree, the files are
//! left as they are and the series is shown to the person.

use crate::online::Failure;
use crate::parse::name_key;
use crate::tmdb::{Episode, Title};
use std::collections::HashMap;

/// An episode's file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct File {
    pub id: i64,
    /// Nothing for a running number.
    pub season: Option<u32>,
    pub number: u32,
    /// The last one, for a file that holds several ("S01E01E02").
    pub last: Option<u32>,
    /// What its name calls it.
    pub title: Option<String>,
}

impl File {
    pub fn new(id: i64, season: u32, number: u32) -> File {
        File { id, season: Some(season), number, ..Default::default() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Same,
    Running,
    Counted,
    Group,
}

impl How {
    pub fn word(self) -> &'static str {
        match self {
            How::Same => "same",
            How::Running => "running",
            How::Counted => "counted",
            How::Group => "group",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub file: i64,
    pub season: u32,
    pub number: u32,
    pub how: How,
}

/// Where the answers come from; a season is asked for once.
pub trait Source {
    fn season(&mut self, number: u32) -> Result<Vec<Episode>, Failure>;
    fn absolute(&mut self) -> Result<Vec<Episode>, Failure>;
}

/// Whether the files' own names disagree with the episodes they would be: at least two are named, and fewer than half
/// of the named ones agree.
fn disagree(files: &[&File], names: &HashMap<i64, Option<String>>) -> bool {
    let named: Vec<bool> = files
        .iter()
        .filter_map(|f| {
            let (own, theirs) = (f.title.as_deref()?, names.get(&f.id)?.as_deref()?);
            Some(name_key(own) == name_key(theirs))
        })
        .collect();
    named.len() >= 2 && named.iter().filter(|agrees| **agrees).count() * 2 < named.len()
}

/// Places each file; those that can't be placed come second.
pub fn place(files: &[File], title: &Title, source: &mut impl Source) -> Result<(Vec<Placed>, Vec<i64>), Failure> {
    let mut regular: Vec<(u32, u32)> = title.seasons.iter().filter(|s| s.number > 0 && s.episodes > 0).map(|s| (s.number, s.episodes)).collect();
    regular.sort_unstable();
    let same = |f: &File, season: u32| Placed { file: f.id, season, number: f.number, how: How::Same };
    // Nothing is known of its seasons: the files' word is all there is.
    if regular.is_empty() {
        return Ok((files.iter().map(|f| same(f, f.season.unwrap_or(1))).collect(), vec![]));
    }
    let count = |season: u32| regular.iter().find(|s| s.0 == season).map(|s| s.1);
    let first = regular[0];
    let (mut placed, mut unplaced) = (vec![], vec![]);
    let mut running: Vec<&File> = vec![];
    // Files with no season, or with only season 1 as some name a running number, count through together.
    let only_first = files.iter().all(|f| matches!(f.season, None | Some(0) | Some(1)));
    let through = only_first && files.iter().any(|f| f.season != Some(0) && f.number > first.1);
    for f in files {
        match f.season {
            Some(0) => placed.push(same(f, 0)),
            None | Some(1) if through => running.push(f),
            None => placed.push(same(f, first.0)),
            Some(s) => {
                // A season of TMDB's can go on counting where the one before ended: then its own list has the number.
                if count(s).is_some_and(|n| f.number <= n) || (count(s).is_some() && source.season(s)?.iter().any(|e| e.number == f.number)) {
                    placed.push(same(f, s));
                } else {
                    unplaced.push(f.id);
                }
            }
        }
    }
    if running.is_empty() {
        return Ok((placed, unplaced));
    }
    let total: u32 = regular.iter().map(|s| s.1).sum();
    let counts_on = match regular.get(1) {
        Some(second) => source.season(second.0)?.iter().map(|e| e.number).min().is_some_and(|n| n > 1),
        None => false,
    };
    let mut found: HashMap<i64, (u32, u32)> = HashMap::new();
    let mut names: HashMap<i64, Option<String>> = HashMap::new();
    let how = if counts_on { How::Running } else { How::Counted };
    for f in &running {
        let at = if counts_on {
            let mut at = None;
            for (season, _) in &regular {
                if source.season(*season)?.iter().any(|e| e.number == f.number) {
                    at = Some((*season, f.number));
                    break;
                }
            }
            at
        } else if f.number <= total {
            let mut left = f.number;
            regular.iter().find_map(|(season, n)| {
                if left <= *n {
                    Some((*season, left))
                } else {
                    left -= n;
                    None
                }
            })
        } else {
            None
        };
        if let Some((season, number)) = at {
            names.insert(f.id, source.season(season)?.iter().find(|e| e.number == number).and_then(|e| e.name.clone()));
            found.insert(f.id, (season, number));
        }
    }
    // A file that names the very place it was found in is there as it says.
    let there = |f: &File, (season, number): (u32, u32)| Placed { file: f.id, season, number, how: if f.season == Some(season) && f.number == number { How::Same } else { how } };
    if found.len() == running.len() && !disagree(&running, &names) {
        placed.extend(running.iter().map(|f| there(f, found[&f.id])));
        return Ok((placed, unplaced));
    }
    // TMDB's own absolute order, when it has one that holds them all
    let order = source.absolute()?;
    let at = |f: &File| order.get((f.number as usize).checked_sub(1)?);
    let group: HashMap<i64, Option<String>> = running.iter().filter_map(|f| Some((f.id, at(f)?.name.clone()))).collect();
    if group.len() == running.len() && !disagree(&running, &group) {
        placed.extend(running.iter().filter_map(|f| at(f).map(|e| Placed { file: f.id, season: e.season, number: e.number, how: How::Group })));
        return Ok((placed, unplaced));
    }
    // What was found by counting is kept for those it fits, unless the names say it is wrong.
    if disagree(&running, &names) {
        unplaced.extend(running.iter().map(|f| f.id));
    } else {
        for f in running {
            match found.get(&f.id) {
                Some(at) => placed.push(there(f, *at)),
                None => unplaced.push(f.id),
            }
        }
    }
    Ok((placed, unplaced))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tmdb::Season;

    #[derive(Default)]
    struct Lists {
        seasons: HashMap<u32, Vec<Episode>>,
        absolute: Vec<Episode>,
        asked: usize,
    }

    impl Source for Lists {
        fn season(&mut self, number: u32) -> Result<Vec<Episode>, Failure> {
            self.asked += 1;
            Ok(self.seasons.get(&number).cloned().unwrap_or_default())
        }
        fn absolute(&mut self) -> Result<Vec<Episode>, Failure> {
            Ok(self.absolute.clone())
        }
    }

    fn episodes(season: u32, from: u32, to: u32) -> Vec<Episode> {
        (from..=to).map(|number| Episode { season, number, name: Some(format!("S{season} E{number}")), ..Default::default() }).collect()
    }

    fn show(seasons: &[(u32, u32)]) -> Title {
        Title { seasons: seasons.iter().map(|(number, episodes)| Season { number: *number, episodes: *episodes, ..Default::default() }).collect(), ..Default::default() }
    }

    fn file(id: i64, season: Option<u32>, number: u32) -> File {
        File { id, season, number, ..Default::default() }
    }

    fn where_(files: &[File], title: &Title, lists: &mut Lists) -> (Vec<(i64, u32, u32, How)>, Vec<i64>) {
        let (placed, not) = place(files, title, lists).unwrap();
        (placed.into_iter().map(|p| (p.file, p.season, p.number, p.how)).collect(), not)
    }

    #[test]
    fn files_that_say_where_they_belong_are_there_and_nothing_is_asked() {
        let title = show(&[(0, 4), (1, 10), (2, 8)]);
        let mut lists = Lists::default();
        let files = [file(1, Some(1), 10), file(2, Some(2), 1), file(3, Some(0), 2)];
        assert_eq!(where_(&files, &title, &mut lists).0, [(1, 1, 10, How::Same), (2, 2, 1, How::Same), (3, 0, 2, How::Same)]);
        assert_eq!(lists.asked, 0);
        // One season, no season marks
        assert_eq!(where_(&[file(1, None, 3)], &show(&[(1, 12)]), &mut lists).0, [(1, 1, 3, How::Same)]);
        // Nothing known of the show's seasons
        assert_eq!(where_(&[file(1, None, 30)], &show(&[]), &mut lists).0, [(1, 1, 30, How::Same)]);
    }

    #[test]
    fn a_running_number_is_counted_through_the_seasons() {
        let title = show(&[(0, 3), (1, 12), (2, 12), (3, 24)]);
        let mut lists = Lists { seasons: HashMap::from([(1, episodes(1, 1, 12)), (2, episodes(2, 1, 12)), (3, episodes(3, 1, 24))]), ..Default::default() };
        let files = [file(1, None, 5), file(2, None, 14), file(3, None, 25)];
        // 14 is season 2's second, not season 3's fourteenth
        assert_eq!(where_(&files, &title, &mut lists).0, [(1, 1, 5, How::Counted), (2, 2, 2, How::Counted), (3, 3, 1, How::Counted)]);
        // Some name a running number "S01E14"
        assert_eq!(where_(&[file(2, Some(1), 14)], &title, &mut lists).0, [(2, 2, 2, How::Counted)]);
        // Past the end of it
        assert_eq!(where_(&[file(4, None, 99), file(1, None, 13)], &title, &mut lists), (vec![(1, 2, 1, How::Counted)], vec![4]));
    }

    #[test]
    fn a_show_numbered_through_its_seasons_is_taken_at_its_word() {
        let title = show(&[(1, 12), (2, 12)]);
        let mut lists = Lists { seasons: HashMap::from([(1, episodes(1, 1, 12)), (2, episodes(2, 13, 24))]), ..Default::default() };
        assert_eq!(where_(&[file(1, None, 14)], &title, &mut lists).0, [(1, 2, 14, How::Running)]);
        assert_eq!(where_(&[file(1, Some(2), 14)], &title, &mut lists).0, [(1, 2, 14, How::Same)]);
    }

    #[test]
    fn tmdbs_absolute_order_is_used_when_counting_goes_wrong() {
        let title = show(&[(1, 12), (2, 12)]);
        let named = |id: i64, number: u32, name: &str| File { title: Some(name.into()), ..file(id, None, number) };
        // Broadcast in another order than the seasons list them
        let order: Vec<Episode> = episodes(2, 1, 12).into_iter().chain(episodes(1, 1, 12)).collect();
        let mut lists = Lists { seasons: HashMap::from([(1, episodes(1, 1, 12)), (2, episodes(2, 1, 12))]), absolute: order, ..Default::default() };
        let files = [named(1, 1, "S2 E1"), named(2, 2, "s2.e2"), named(3, 13, "S1 E1")];
        assert_eq!(where_(&files, &title, &mut lists).0, [(1, 2, 1, How::Group), (2, 2, 2, How::Group), (3, 1, 1, How::Group)]);
        // Neither fits the names: left as they are
        let wrong = [named(1, 1, "Alpha"), named(2, 13, "Beta")];
        assert_eq!(where_(&wrong, &title, &mut lists), (vec![], vec![1, 2]));
        // Counted further than the seasons go, and the absolute order knows
        let mut longer = Lists { seasons: HashMap::from([(1, episodes(1, 1, 12)), (2, episodes(2, 1, 12))]), absolute: episodes(1, 1, 30), ..Default::default() };
        assert_eq!(where_(&[file(1, None, 30)], &title, &mut longer).0, [(1, 1, 30, How::Group)]);
    }

    #[test]
    fn a_season_tmdb_does_not_have_is_shown_to_the_person() {
        // A second half TMDB keeps in season 1
        let title = show(&[(1, 24)]);
        assert_eq!(where_(&[file(1, Some(1), 3), file(2, Some(2), 1)], &title, &mut Lists::default()), (vec![(1, 1, 3, How::Same)], vec![2]));
    }
}
