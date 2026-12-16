//! A single owner reports each child independently. Register the group before
//! starting work so the denominator cannot shrink or grow during execution.
use crate::{Measurement, ToolError, WorkUnit};
use serde::{Deserialize, Serialize};

const MAX_SAFE: u64 = (1 << 53) - 1;
const MAX_CHILDREN: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ChildProgress {
    pub id: u32,
    pub title: String,
    pub weight: u32,
    pub work: Option<WorkCount>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkCount {
    pub completed: u64,
    pub total: Option<u64>,
    pub unit: WorkUnit,
}

impl WorkCount {
    pub fn percent(value: u8) -> Self {
        Self {
            completed: u64::from(value),
            total: Some(100),
            unit: WorkUnit::Percent,
        }
    }

    fn validate(self, previous: Option<Self>) -> Result<(), ToolError> {
        if self.completed > MAX_SAFE
            || self
                .total
                .is_some_and(|total| total == 0 || total > MAX_SAFE || self.completed > total)
            || matches!(self.unit, WorkUnit::Packages | WorkUnit::Tasks)
            || (self.unit == WorkUnit::Percent && self.total != Some(100))
        {
            return Err(ToolError::InvalidInput);
        }
        if previous.is_some_and(|p| {
            p.unit != self.unit
                || (p.total.is_some() && p.total != self.total)
                || p.completed > self.completed
        }) {
            return Err(ToolError::RevisionConflict);
        }
        Ok(())
    }

    pub fn percentage(self) -> Option<u8> {
        self.total
            .map(|total| (u128::from(self.completed) * 100 / u128::from(total)) as u8)
    }
}

// One task uses either a single counter or a fixed, ordered group of counters.
#[derive(Clone, Debug)]
pub enum ExtensionProgress {
    Direct(WorkCount),
    Register { id: u32, title: String, weight: u32 },
    Report { id: u32, work: WorkCount },
}

impl ExtensionProgress {
    pub fn measure(self, previous: Option<&Measurement>) -> Result<Measurement, ToolError> {
        let mut children = previous.map(|p| p.children.clone()).unwrap_or_default();
        let (unit, completed, total, percent) = match self {
            Self::Direct(work) => {
                if !children.is_empty() {
                    return Err(ToolError::RevisionConflict);
                }
                work.validate(previous.map(|m| WorkCount {
                    completed: m.completed,
                    total: m.total,
                    unit: m.unit,
                }))?;
                (
                    work.unit,
                    work.completed,
                    work.total,
                    work.percentage().unwrap_or(0),
                )
            }
            change => {
                if previous.is_some_and(|m| m.unit != WorkUnit::Tasks) {
                    return Err(ToolError::RevisionConflict);
                }
                match change {
                    Self::Register { id, title, weight } => {
                        if id == 0
                            || id as usize > MAX_CHILDREN
                            || !(1..=1_000_000).contains(&weight)
                            || title.chars().count() > 128
                            || !crate::operation_logs::valid_extension_summary(&title)
                        {
                            return Err(ToolError::InvalidInput);
                        }
                        if let Some(existing) = children.iter().find(|c| c.id == id) {
                            if existing.title != title || existing.weight != weight {
                                return Err(ToolError::RevisionConflict);
                            }
                        } else {
                            if children.iter().any(|c| c.work.is_some()) {
                                return Err(ToolError::RevisionConflict);
                            }
                            children.push(ChildProgress {
                                id,
                                title,
                                weight,
                                work: None,
                            });
                            children.sort_unstable_by_key(|c| c.id);
                        }
                    }
                    Self::Report { id, work } => {
                        let child = children
                            .iter_mut()
                            .find(|c| c.id == id)
                            .ok_or(ToolError::InvalidInput)?;
                        work.validate(child.work)?;
                        child.work = Some(work);
                    }
                    Self::Direct(_) => unreachable!(),
                }
                let done = children
                    .iter()
                    .filter_map(|child| child.work)
                    .filter(|work| Some(work.completed) == work.total)
                    .count() as u64;
                (
                    WorkUnit::Tasks,
                    done,
                    Some(children.len() as u64),
                    weighted_percent(&children),
                )
            }
        };
        Ok(Measurement {
            percent,
            unit,
            completed,
            total,
            waiting: None,
            activity: None,
            items: vec![],
            children,
        })
    }
}

// Floor the combined percentage once. Rounding each child down would turn
// two equally weighted counters at 1/3 and 2/3 into 49% instead of 50%.
fn weighted_percent(children: &[ChildProgress]) -> u8 {
    let mut weights = 0;
    let mut whole = 0;
    let mut fractions = Vec::new();
    for child in children {
        let weight = u128::from(child.weight);
        weights += weight;
        if let Some(work) = child.work
            && let Some(total) = work.total
        {
            let numerator = 100 * weight * u128::from(work.completed);
            let total = u128::from(total);
            whole += numerator / total;
            if numerator % total != 0 {
                fractions.push((numerator % total, total));
            }
        }
    }
    let floor = (whole / weights) as u8;
    let mut gap = weights - whole % weights;
    let count = fractions.len() as u128;
    // Each remainder contributes less than one, each weight at least one.
    // Only a single percentage boundary can still be in doubt. Compare the
    // remainders to it by long division, without multiplying denominators.
    for _ in 0..count {
        if gap >= count {
            return floor;
        }
        gap <<= 64;
        let mut digits = 0;
        for (remainder, total) in &mut fractions {
            let scaled = *remainder << 64;
            digits += scaled / *total;
            *remainder = scaled % *total;
        }
        if digits >= gap {
            return floor + 1;
        }
        gap -= digits;
    }
    // With n denominators below 2^53 a nonzero difference is at least
    // 2^(-53n). After 64n bits any remaining overlap must be exact equality.
    floor + u8::from(gap < count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighted_progress_rounds_only_after_combining_exact_counts() {
        let child = |id, completed, total| ChildProgress {
            id,
            title: format!("Part {id}"),
            weight: 1,
            work: Some(WorkCount {
                completed,
                total: Some(total),
                unit: WorkUnit::Bytes,
            }),
        };
        assert_eq!(weighted_percent(&[child(1, 1, 3), child(2, 2, 3)]), 50);
        let half = MAX_SAFE / 2;
        assert_eq!(
            weighted_percent(&[child(1, half, MAX_SAFE), child(2, 1, 2)]),
            49
        );
        assert_eq!(
            weighted_percent(&[child(1, half + 1, MAX_SAFE), child(2, 1, 2)]),
            50
        );
        assert_eq!(weighted_percent(&[child(1, 7, 7), child(2, 1, 1)]), 100);
    }
}
