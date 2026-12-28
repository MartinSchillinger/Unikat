//! Judging duplicates one after the other, always between two copies.
//!
//! If there are more than two, the copy that was chosen meets the next one,
//! until all were seen. Only then the duplicate is decided. What is decided
//! here is the same as anywhere else: nothing is deleted before the plan is
//! carried out.

use super::{By, Comparison, FileId, State};

/// What the user says about the two copies they see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Left,
    Right,
    /// Every copy stays, also those that were not shown yet.
    All,
    /// The duplicate stays undecided, so nothing of it is deleted.
    Skip,
}

/// How a duplicate was judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Only this copy stays.
    One(FileId),
    All,
    Open,
}

/// Which copies are shown, as positions in the current duplicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pair {
    left: usize,
    right: usize,
}

const FIRST: Pair = Pair { left: 0, right: 1 };

struct Step {
    pair: Pair,
    /// What was decided about the duplicate before, if this step changed it.
    before: Option<State>,
}

/// Goes through duplicates one by one.
///
/// It knows them by their copies and not by their position, because that
/// changes with [`Comparison::confirm`].
pub struct Judging {
    duplicates: Vec<Vec<FileId>>,
    /// One for each duplicate that is done, in order.
    verdicts: Vec<Verdict>,
    pair: Pair,
    /// For going back.
    steps: Vec<Step>,
}

impl Judging {
    /// Starts to judge those of these duplicates that can be decided. They are
    /// given by their positions in [`Comparison::duplicates`].
    pub fn new(comparison: &Comparison, duplicates: impl IntoIterator<Item = usize>) -> Self {
        let duplicates = duplicates.into_iter().filter_map(|i| comparison.duplicates().get(i));
        let decidable = duplicates.filter(|duplicate| duplicate.is_decidable());
        Self {
            duplicates: decidable.map(|duplicate| duplicate.copies().to_vec()).collect(),
            verdicts: Vec::new(),
            pair: FIRST,
            steps: Vec::new(),
        }
    }

    /// All duplicates that are judged here, each with its copies.
    pub fn duplicates(&self) -> &[Vec<FileId>] {
        &self.duplicates
    }

    /// The verdicts so far, in the order of [`Self::duplicates`].
    pub fn verdicts(&self) -> &[Verdict] {
        &self.verdicts
    }

    /// The copies of the duplicate that is to be judged now. `None` when all
    /// are done.
    pub fn current(&self) -> Option<&[FileId]> {
        self.duplicates.get(self.verdicts.len()).map(Vec::as_slice)
    }

    /// The copy on the left and the one on the right.
    pub fn pair(&self) -> Option<[FileId; 2]> {
        let copies = self.current()?;
        Some([copies[self.pair.left], copies[self.pair.right]])
    }

    /// How many copies of the current duplicate were not shown yet.
    pub fn to_come(&self) -> usize {
        self.current().map_or(0, |copies| copies.len() - 1 - self.pair.right)
    }

    /// Whether the copy on the left was chosen over another one already.
    pub fn has_chosen(&self) -> bool {
        self.pair.right > 1
    }

    pub fn can_go_back(&self) -> bool {
        !self.steps.is_empty()
    }

    /// Judges the two copies that are shown. Says `false` and changes nothing
    /// if there is nothing to judge or it cannot be decided any more.
    #[must_use]
    pub fn judge(&mut self, choice: Choice, comparison: &mut Comparison) -> bool {
        let (Some(copies), Some([left, right])) = (self.current(), self.pair()) else { return false };
        let chosen = match choice {
            Choice::Left => Some((self.pair.left, left)),
            Choice::Right => Some((self.pair.right, right)),
            Choice::All | Choice::Skip => None,
        };
        if let Some((position, _)) = chosen
            && self.to_come() > 0
        {
            self.steps.push(Step { pair: self.pair, before: None });
            self.pair = Pair { left: position, right: self.pair.right + 1 };
            return true;
        }
        let Some(duplicate) = comparison.position(copies) else { return false };
        let before = comparison.duplicates[duplicate].state.clone();
        let (verdict, done) = match (choice, chosen) {
            (_, Some((_, copy))) => (Verdict::One(copy), comparison.decide(duplicate, &[copy])),
            (Choice::All, _) => (Verdict::All, comparison.decide(duplicate, copies)),
            _ => {
                comparison.leave_open(duplicate);
                (Verdict::Open, comparison.duplicates[duplicate].state == State::Open)
            }
        };
        if done {
            self.steps.push(Step { pair: self.pair, before: Some(before) });
            self.verdicts.push(verdict);
            self.pair = FIRST;
        }
        done
    }

    /// Takes back the last choice. If it decided a duplicate, that is as it
    /// was before. Says `false` if there is nothing to take back.
    pub fn go_back(&mut self, comparison: &mut Comparison) -> bool {
        let Some(step) = self.steps.pop() else { return false };
        self.pair = step.pair;
        if let Some(before) = step.before {
            self.verdicts.pop();
            if let Some(duplicate) = self.current().and_then(|copies| comparison.position(copies)) {
                comparison.put_back(duplicate, &before);
            }
        }
        true
    }
}

impl Comparison {
    fn position(&self, copies: &[FileId]) -> Option<usize> {
        self.duplicates.iter().position(|duplicate| duplicate.copies == copies)
    }

    /// Makes a duplicate as it was `before`.
    fn put_back(&mut self, duplicate: usize, before: &State) {
        match before {
            State::Keep { copies, by: By::User } => {
                let done = self.decide(duplicate, copies);
                debug_assert!(done, "it could be decided like this before");
            }
            State::Keep { by: By::Rule, .. } => self.reset(duplicate),
            State::Open | State::SameFile | State::Unconfirmed => self.leave_open(duplicate),
        }
    }
}
