//! Smart practice queue engine (fixed mode & class mode), deterministic RNG,
//! drawn-history conflict detection, and queue editing helpers.

use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::id::FileId;
use crate::model::{ClassStage, LibraryItem, PlaybackOrder, Settings};

const SPLITMIX_INCREMENT: u64 = 0x9e37_79b9_7f4a_7c15;
const FALLBACK_SEED: u64 = 0x9e37_79b9_7f4a_7c15;
static CLOCK_SEED_COUNTER: AtomicU64 = AtomicU64::new(0);

/// One scheduled entry inside an active practice session queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionItem {
    /// Reference image assigned to this slot.
    pub file: LibraryItem,
    /// Slot duration in seconds.
    pub duration: u32,
    /// 1-based stage number in class mode, or `None` in fixed mode.
    pub stage_index: Option<usize>,
    /// Whether this item is the final entry of its class stage.
    pub is_last_in_stage: bool,
    /// Whether this item is the final entry of the entire queue.
    pub is_last_total: bool,
}

/// Lightweight deterministic SplitMix64 pseudo-random number generator.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Creates an RNG initialized with an explicit seed (remapping `0` to a non-zero constant).
    #[must_use]
    pub fn from_seed(seed: u64) -> Self {
        let state = if seed == 0 { FALLBACK_SEED } else { seed };
        Self { state }
    }

    /// Creates an RNG seeded from the current system clock mixed with a monotonic counter.
    #[must_use]
    pub fn from_clock() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0u128, |d| d.as_nanos());
        let lo = nanos as u64;
        let hi = (nanos >> 64) as u64;
        let seq = CLOCK_SEED_COUNTER.fetch_add(1, Ordering::Relaxed);
        let mixed = lo ^ hi.rotate_left(17) ^ seq.wrapping_mul(SPLITMIX_INCREMENT);
        Self::from_seed(mixed)
    }

    /// Returns the next pseudo-random `u64` value.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(SPLITMIX_INCREMENT);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Returns the next pseudo-random boolean value.
    pub fn next_bool(&mut self) -> bool {
        (self.next_u64() >> 63) == 1
    }

    /// Shuffles `slice` in place using Fisher-Yates.
    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        if slice.len() <= 1 {
            return;
        }
        for i in (1..slice.len()).rev() {
            let j = self.gen_range_usize(i + 1);
            slice.swap(i, j);
        }
    }

    fn gen_range_usize(&mut self, upper_exclusive: usize) -> usize {
        if upper_exclusive <= 1 {
            return 0;
        }
        let bound = upper_exclusive as u64;
        // Reject values in the partial leading remainder so `value % bound` is uniform.
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return (value % bound) as usize;
            }
        }
    }
}

enum PoolCursor<'a> {
    Ordered {
        pool: &'a [LibraryItem],
        next_index: usize,
    },
    Random {
        pool: &'a [LibraryItem],
        buffer: VecDeque<LibraryItem>,
        last_id: Option<FileId>,
        prefer_undrawn: bool,
    },
}

impl<'a> PoolCursor<'a> {
    fn new(pool: &'a [LibraryItem], settings: &Settings) -> Self {
        match settings.playback_order {
            PlaybackOrder::Ordered => Self::Ordered {
                pool,
                next_index: 0,
            },
            PlaybackOrder::Random => Self::Random {
                pool,
                buffer: VecDeque::new(),
                last_id: None,
                prefer_undrawn: settings.prefer_undrawn,
            },
        }
    }

    fn next_item(
        &mut self,
        drawn_history: &BTreeSet<FileId>,
        rng: &mut Rng,
    ) -> Option<LibraryItem> {
        match self {
            Self::Ordered { pool, next_index } => {
                let item = pool.get(*next_index)?.clone();
                *next_index = (*next_index + 1) % pool.len();
                Some(item)
            }
            Self::Random {
                pool,
                buffer,
                last_id,
                prefer_undrawn,
            } => {
                if pool.is_empty() {
                    return None;
                }
                if buffer.is_empty() {
                    let mut next_round =
                        build_preferred_pool(pool, drawn_history, *prefer_undrawn, rng);
                    if let Some(prev_id) = last_id.as_deref()
                        && next_round.len() > 1
                        && next_round.first().is_some_and(|item| item.id == prev_id)
                    {
                        next_round.rotate_left(1);
                    }
                    buffer.extend(next_round);
                }
                let item = buffer.pop_front()?;
                *last_id = Some(item.id.clone());
                Some(item)
            }
        }
    }
}

/// Builds one shuffled round from `pool`, placing undrawn items ahead of drawn items
/// when `prefer_undrawn` is enabled.
#[must_use]
pub fn build_preferred_pool(
    pool: &[LibraryItem],
    drawn_history: &BTreeSet<FileId>,
    prefer_undrawn: bool,
    rng: &mut Rng,
) -> Vec<LibraryItem> {
    if !prefer_undrawn {
        let mut shuffled = pool.to_vec();
        rng.shuffle(&mut shuffled);
        return shuffled;
    }

    let mut undrawn = Vec::new();
    let mut drawn = Vec::new();
    for item in pool {
        if drawn_history.contains(&item.id) {
            drawn.push(item.clone());
        } else {
            undrawn.push(item.clone());
        }
    }
    rng.shuffle(&mut undrawn);
    rng.shuffle(&mut drawn);
    undrawn.extend(drawn);
    undrawn
}

/// Builds a `count`-length sequence from `pool` obeying `settings.playback_order`,
/// `settings.prefer_undrawn`, and cross-round anti-adjacent duplicate rotation.
#[must_use]
pub fn build_sequence(
    pool: &[LibraryItem],
    count: usize,
    settings: &Settings,
    drawn_history: &BTreeSet<FileId>,
    rng: &mut Rng,
) -> Vec<LibraryItem> {
    if pool.is_empty() || count == 0 {
        return Vec::new();
    }

    let mut cursor = PoolCursor::new(pool, settings);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let Some(item) = cursor.next_item(drawn_history, rng) else {
            break;
        };
        out.push(item);
    }
    out
}

/// Generates a full practice session queue for either class mode or fixed mode.
#[must_use]
pub fn generate_session_queue(
    global_files: &[LibraryItem],
    class_stages: &[ClassStage],
    settings: &Settings,
    drawn_history: &BTreeSet<FileId>,
    rng: &mut Rng,
) -> Vec<SessionItem> {
    let mut queue = Vec::new();

    if settings.is_class_mode {
        let mut global_cursor = PoolCursor::new(global_files, settings);
        for (idx, stage) in class_stages.iter().enumerate() {
            let stage_count = stage.count as usize;
            if stage_count == 0 {
                continue;
            }
            let stage_items = if !stage.stage_files.is_empty() {
                build_sequence(
                    &stage.stage_files,
                    stage_count,
                    settings,
                    drawn_history,
                    rng,
                )
            } else if !global_files.is_empty() {
                let mut items = Vec::with_capacity(stage_count);
                for _ in 0..stage_count {
                    let Some(item) = global_cursor.next_item(drawn_history, rng) else {
                        break;
                    };
                    items.push(item);
                }
                items
            } else {
                continue;
            };

            let item_len = stage_items.len();
            for (i, file) in stage_items.into_iter().enumerate() {
                queue.push(SessionItem {
                    file,
                    duration: stage.duration,
                    stage_index: Some(idx + 1),
                    is_last_in_stage: i + 1 == item_len,
                    is_last_total: false,
                });
            }
        }
    } else {
        let target_count = if settings.count > 0 {
            settings.count as usize
        } else {
            global_files.len()
        };
        let items = build_sequence(global_files, target_count, settings, drawn_history, rng);
        for file in items {
            queue.push(SessionItem {
                file,
                duration: settings.duration,
                stage_index: None,
                is_last_in_stage: false,
                is_last_total: false,
            });
        }
    }

    if let Some(last) = queue.last_mut() {
        last.is_last_total = true;
    }

    queue
}

/// Recomputes `is_last_in_stage` and `is_last_total` across `queue`.
pub fn recompute_queue_flags(queue: &mut [SessionItem]) {
    let len = queue.len();
    for i in 0..len {
        let stage_index = queue[i].stage_index;
        let next_stage = queue.get(i + 1).and_then(|item| item.stage_index);
        queue[i].is_last_in_stage = stage_index.is_some() && next_stage != stage_index;
        queue[i].is_last_total = i + 1 == len;
    }
}

/// Returns indices of queued items whose `file.id` is present in `drawn_history`.
#[must_use]
pub fn find_drawn_indices(queue: &[SessionItem], drawn_history: &BTreeSet<FileId>) -> Vec<usize> {
    queue
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| drawn_history.contains(&item.file.id).then_some(idx))
        .collect()
}

/// Returns `true` if any queued item has already been recorded in `drawn_history`.
#[must_use]
pub fn has_drawn_conflict(queue: &[SessionItem], drawn_history: &BTreeSet<FileId>) -> bool {
    queue
        .iter()
        .any(|item| drawn_history.contains(&item.file.id))
}

/// Removes all queued items present in `drawn_history`, recomputes flags, and returns
/// how many items were removed.
pub fn remove_drawn_from_queue(
    queue: &mut Vec<SessionItem>,
    drawn_history: &BTreeSet<FileId>,
) -> usize {
    let before = queue.len();
    queue.retain(|item| !drawn_history.contains(&item.file.id));
    let removed = before - queue.len();
    recompute_queue_flags(queue);
    removed
}

/// Removes and returns the item at `index` if in bounds, recomputing queue flags.
pub fn remove_queue_item(queue: &mut Vec<SessionItem>, index: usize) -> Option<SessionItem> {
    if index >= queue.len() {
        return None;
    }
    let removed = queue.remove(index);
    recompute_queue_flags(queue);
    Some(removed)
}

/// Moves the item at `from` to `to` if both indices are in bounds, differ, and the span
/// stays within a single `stage_index`. Recomputes queue flags on success.
pub fn move_queue_item_within_stage(queue: &mut [SessionItem], from: usize, to: usize) -> bool {
    if from >= queue.len() || to >= queue.len() || from == to {
        return false;
    }
    let stage = queue[from].stage_index;
    let (start, end) = if from < to { (from, to) } else { (to, from) };
    if queue[start..=end]
        .iter()
        .any(|item| item.stage_index != stage)
    {
        return false;
    }
    if from < to {
        queue[from..=to].rotate_left(1);
    } else {
        queue[to..=from].rotate_right(1);
    }
    recompute_queue_flags(queue);
    true
}

/// Inserts `item` at `index` (clamped to `queue.len()`) and recomputes queue flags.
pub fn insert_queue_item(queue: &mut Vec<SessionItem>, index: usize, item: SessionItem) {
    let clamped = index.min(queue.len());
    queue.insert(clamped, item);
    recompute_queue_flags(queue);
}

/// Replaces `queue[index].file` with a random item from `pool` whose `id` differs from the
/// current slot's `id`. Returns `false` if `index` is out of bounds or no alternative exists.
pub fn replace_with_random_other(
    queue: &mut [SessionItem],
    index: usize,
    pool: &[LibraryItem],
    rng: &mut Rng,
) -> bool {
    let Some(current_id) = queue.get(index).map(|slot| slot.file.id.as_str()) else {
        return false;
    };
    let candidates: Vec<&LibraryItem> = pool.iter().filter(|item| item.id != current_id).collect();
    if candidates.is_empty() {
        return false;
    }
    let pick = rng.gen_range_usize(candidates.len());
    let Some(&chosen) = candidates.get(pick) else {
        return false;
    };
    let replacement = chosen.clone();
    if let Some(slot) = queue.get_mut(index) {
        slot.file = replacement;
        true
    } else {
        false
    }
}

/// Computes total estimated practice time in seconds across `class_stages` (saturating).
#[must_use]
pub fn estimated_total_seconds(class_stages: &[ClassStage]) -> u64 {
    class_stages.iter().fold(0u64, |acc, stage| {
        acc.saturating_add(u64::from(stage.duration).saturating_mul(u64::from(stage.count)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_item(id: &str) -> LibraryItem {
        let mut item = LibraryItem::from_path(format!("C:/refs/{id}.png"));
        item.id = id.to_string();
        item.name = format!("{id}.png");
        item
    }

    fn make_pool(ids: &[&str]) -> Vec<LibraryItem> {
        ids.iter().map(|id| make_item(id)).collect()
    }

    fn history_of(ids: &[&str]) -> BTreeSet<FileId> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    fn ids_of(items: &[LibraryItem]) -> Vec<&str> {
        items.iter().map(|item| item.id.as_str()).collect()
    }

    fn queue_ids(queue: &[SessionItem]) -> Vec<&str> {
        queue.iter().map(|item| item.file.id.as_str()).collect()
    }

    #[test]
    fn rng_determinism_zero_seed_and_bool() {
        let mut a = Rng::from_seed(0);
        let mut b = Rng::from_seed(0);
        assert_eq!(a.next_u64(), b.next_u64());
        assert_eq!(a.next_u64(), b.next_u64());

        let mut c = Rng::from_seed(42);
        let trues = (0..200).filter(|_| c.next_bool()).count();
        assert!(trues > 40 && trues < 160);

        let mut clk1 = Rng::from_clock();
        let mut clk2 = Rng::from_clock();
        assert_ne!(clk1.next_u64(), clk2.next_u64());
    }

    #[test]
    fn random_sequence_no_replacement_per_round_and_no_adjacent_duplicate_over_20_rounds() {
        let pool = make_pool(&["a", "b", "c", "d", "e"]);
        let settings = Settings {
            playback_order: PlaybackOrder::Random,
            prefer_undrawn: false,
            ..Settings::default()
        };
        let history = BTreeSet::new();
        let rounds = 20;
        let mut rng = Rng::from_seed(12345);

        let seq = build_sequence(&pool, pool.len() * rounds, &settings, &history, &mut rng);
        assert_eq!(seq.len(), pool.len() * rounds);

        let expected: BTreeSet<&str> = ["a", "b", "c", "d", "e"].into_iter().collect();
        for chunk in seq.chunks(pool.len()) {
            let chunk_ids: BTreeSet<&str> = ids_of(chunk).into_iter().collect();
            assert_eq!(chunk_ids, expected);
        }

        for pair in seq.windows(2) {
            assert_ne!(pair[0].id, pair[1].id, "adjacent duplicate found");
        }
    }

    #[test]
    fn random_sequence_rotates_cross_round_collision_even_for_two_item_pool() {
        let pool = make_pool(&["x", "y"]);
        let settings = Settings {
            playback_order: PlaybackOrder::Random,
            ..Settings::default()
        };
        let history = BTreeSet::new();
        let mut rng = Rng::from_seed(999);

        let seq = build_sequence(&pool, 40, &settings, &history, &mut rng);
        assert_eq!(seq.len(), 40);
        for pair in seq.windows(2) {
            assert_ne!(pair[0].id, pair[1].id);
        }
    }

    #[test]
    fn ordered_sequence_wraps_cyclically() {
        let pool = make_pool(&["p1", "p2", "p3"]);
        let settings = Settings {
            playback_order: PlaybackOrder::Ordered,
            ..Settings::default()
        };
        let history = BTreeSet::new();
        let mut rng = Rng::from_seed(7);

        let seq = build_sequence(&pool, 8, &settings, &history, &mut rng);
        assert_eq!(
            ids_of(&seq),
            vec!["p1", "p2", "p3", "p1", "p2", "p3", "p1", "p2"]
        );
    }

    #[test]
    fn build_sequence_empty_or_zero_count_returns_empty() {
        let pool = make_pool(&["a"]);
        let settings = Settings::default();
        let history = BTreeSet::new();
        let mut rng = Rng::from_seed(1);

        assert!(build_sequence(&[], 5, &settings, &history, &mut rng).is_empty());
        assert!(build_sequence(&pool, 0, &settings, &history, &mut rng).is_empty());
    }

    #[test]
    fn prefer_undrawn_places_all_undrawn_before_drawn() {
        let pool = make_pool(&["d1", "u1", "d2", "u2", "u3", "d3"]);
        let history = history_of(&["d1", "d2", "d3"]);
        let mut rng = Rng::from_seed(77);

        let ordered_pool = build_preferred_pool(&pool, &history, true, &mut rng);
        assert_eq!(ordered_pool.len(), 6);

        let first_three: BTreeSet<&str> = ids_of(&ordered_pool[..3]).into_iter().collect();
        let last_three: BTreeSet<&str> = ids_of(&ordered_pool[3..]).into_iter().collect();
        assert_eq!(first_three, ["u1", "u2", "u3"].into_iter().collect());
        assert_eq!(last_three, ["d1", "d2", "d3"].into_iter().collect());
    }

    #[test]
    fn fixed_mode_zero_count_produces_exactly_one_full_round() {
        let pool = make_pool(&["a", "b", "c", "d"]);
        let settings = Settings {
            duration: 90,
            is_class_mode: false,
            count: 0,
            playback_order: PlaybackOrder::Random,
            ..Settings::default()
        };
        let history = BTreeSet::new();
        let mut rng = Rng::from_seed(314);

        let queue = generate_session_queue(&pool, &[], &settings, &history, &mut rng);
        assert_eq!(queue.len(), 4);
        let unique: BTreeSet<&str> = queue_ids(&queue).into_iter().collect();
        assert_eq!(unique.len(), 4);
        for (i, item) in queue.iter().enumerate() {
            assert_eq!(item.duration, 90);
            assert_eq!(item.stage_index, None);
            assert!(!item.is_last_in_stage);
            assert_eq!(item.is_last_total, i == 3);
        }
    }

    #[test]
    fn class_mode_shares_global_pool_isolates_stage_files_and_sets_flags() {
        let global = make_pool(&["g1", "g2", "g3", "g4", "g5"]);
        let stage2_only = make_pool(&["s1", "s2"]);
        let stages = vec![
            ClassStage {
                duration: 30,
                count: 3,
                stage_files: Vec::new(),
                folder_name: None,
            },
            ClassStage {
                duration: 60,
                count: 3,
                stage_files: stage2_only,
                folder_name: Some("special".to_string()),
            },
            ClassStage {
                duration: 120,
                count: 2,
                stage_files: Vec::new(),
                folder_name: None,
            },
        ];
        let settings = Settings {
            is_class_mode: true,
            playback_order: PlaybackOrder::Random,
            ..Settings::default()
        };
        let history = BTreeSet::new();
        let mut rng = Rng::from_seed(2026);

        let queue = generate_session_queue(&global, &stages, &settings, &history, &mut rng);
        assert_eq!(queue.len(), 8);

        let stage1_ids: BTreeSet<&str> = queue_ids(&queue[0..3]).into_iter().collect();
        let stage2_ids: BTreeSet<&str> = queue_ids(&queue[3..6]).into_iter().collect();
        let stage3_ids: BTreeSet<&str> = queue_ids(&queue[6..8]).into_iter().collect();

        // Stages 1 and 3 draw without repetition from the same 5-item global round.
        assert_eq!(stage1_ids.len(), 3);
        assert_eq!(stage3_ids.len(), 2);
        assert!(stage1_ids.is_disjoint(&stage3_ids));
        let combined_global: BTreeSet<&str> = stage1_ids.union(&stage3_ids).copied().collect();
        assert_eq!(
            combined_global,
            ["g1", "g2", "g3", "g4", "g5"].into_iter().collect()
        );

        // Stage 2 uses only its dedicated stage_files.
        let allowed_stage2: BTreeSet<&str> = ["s1", "s2"].into_iter().collect();
        assert!(stage2_ids.is_subset(&allowed_stage2));

        let expected_meta = [
            (30, Some(1), false, false),
            (30, Some(1), false, false),
            (30, Some(1), true, false),
            (60, Some(2), false, false),
            (60, Some(2), false, false),
            (60, Some(2), true, false),
            (120, Some(3), false, false),
            (120, Some(3), true, true),
        ];
        for (item, (dur, st, last_st, last_tot)) in queue.iter().zip(expected_meta) {
            assert_eq!(item.duration, dur);
            assert_eq!(item.stage_index, st);
            assert_eq!(item.is_last_in_stage, last_st);
            assert_eq!(item.is_last_total, last_tot);
        }
    }

    #[test]
    fn class_mode_skips_empty_pool_and_zero_count_stages() {
        let stages = vec![
            ClassStage {
                duration: 30,
                count: 2,
                stage_files: Vec::new(),
                folder_name: None,
            },
            ClassStage {
                duration: 45,
                count: 0,
                stage_files: make_pool(&["x"]),
                folder_name: None,
            },
            ClassStage {
                duration: 60,
                count: 2,
                stage_files: make_pool(&["a", "b"]),
                folder_name: None,
            },
        ];
        let settings = Settings {
            is_class_mode: true,
            playback_order: PlaybackOrder::Ordered,
            ..Settings::default()
        };
        let history = BTreeSet::new();
        let mut rng = Rng::from_seed(5);

        let queue = generate_session_queue(&[], &stages, &settings, &history, &mut rng);
        assert_eq!(queue_ids(&queue), vec!["a", "b"]);
        assert_eq!(queue[0].stage_index, Some(3));
        assert!(!queue[0].is_last_in_stage);
        assert!(!queue[0].is_last_total);
        assert_eq!(queue[1].stage_index, Some(3));
        assert!(queue[1].is_last_in_stage);
        assert!(queue[1].is_last_total);
    }

    #[test]
    fn conflict_detection_and_queue_edits() {
        let make_slot = |id: &str, stage_index: Option<usize>| SessionItem {
            file: make_item(id),
            duration: 30,
            stage_index,
            is_last_in_stage: false,
            is_last_total: false,
        };

        let mut queue = vec![
            make_slot("a", Some(1)),
            make_slot("b", Some(1)),
            make_slot("c", Some(2)),
            make_slot("d", Some(2)),
        ];
        recompute_queue_flags(&mut queue);

        let history = history_of(&["b", "c"]);
        assert!(has_drawn_conflict(&queue, &history));
        assert_eq!(find_drawn_indices(&queue, &history), vec![1, 2]);

        let removed_count = remove_drawn_from_queue(&mut queue, &history);
        assert_eq!(removed_count, 2);
        assert_eq!(queue_ids(&queue), vec!["a", "d"]);
        assert!(!has_drawn_conflict(&queue, &history));
        assert!(queue[0].is_last_in_stage);
        assert!(!queue[0].is_last_total);
        assert!(queue[1].is_last_in_stage);
        assert!(queue[1].is_last_total);

        // Insert into stage 1 and stage 2, then test intra-stage vs cross-stage moves.
        insert_queue_item(&mut queue, 1, make_slot("e", Some(1)));
        insert_queue_item(&mut queue, 99, make_slot("f", Some(2)));
        assert_eq!(queue_ids(&queue), vec!["a", "e", "d", "f"]);
        assert!(!queue[0].is_last_in_stage);
        assert!(queue[1].is_last_in_stage);
        assert!(!queue[2].is_last_in_stage);
        assert!(queue[3].is_last_in_stage);
        assert!(queue[3].is_last_total);

        assert!(move_queue_item_within_stage(&mut queue, 0, 1));
        assert_eq!(queue_ids(&queue), vec!["e", "a", "d", "f"]);
        assert!(move_queue_item_within_stage(&mut queue, 3, 2));
        assert_eq!(queue_ids(&queue), vec!["e", "a", "f", "d"]);

        assert!(!move_queue_item_within_stage(&mut queue, 1, 2));
        assert!(!move_queue_item_within_stage(&mut queue, 0, 0));
        assert!(!move_queue_item_within_stage(&mut queue, 0, 10));
        assert!(!move_queue_item_within_stage(&mut queue, 10, 0));
        assert_eq!(queue_ids(&queue), vec!["e", "a", "f", "d"]);

        assert!(remove_queue_item(&mut queue, 10).is_none());
        let removed = remove_queue_item(&mut queue, 3);
        assert_eq!(removed.map(|item| item.file.id), Some("d".to_string()));
        assert_eq!(queue_ids(&queue), vec!["e", "a", "f"]);
        assert!(queue[2].is_last_in_stage);
        assert!(queue[2].is_last_total);
    }

    #[test]
    fn replace_with_random_other_handles_alternatives_and_edge_cases() {
        let mut queue = vec![SessionItem {
            file: make_item("a"),
            duration: 30,
            stage_index: None,
            is_last_in_stage: false,
            is_last_total: true,
        }];
        let mut rng = Rng::from_seed(55);

        assert!(!replace_with_random_other(&mut queue, 0, &[], &mut rng));
        assert!(!replace_with_random_other(
            &mut queue,
            0,
            &make_pool(&["a"]),
            &mut rng
        ));
        assert!(!replace_with_random_other(
            &mut queue,
            5,
            &make_pool(&["a", "b"]),
            &mut rng
        ));

        let pool = make_pool(&["a", "b", "c"]);
        for _ in 0..20 {
            let prev = queue[0].file.id.clone();
            assert!(replace_with_random_other(&mut queue, 0, &pool, &mut rng));
            assert_ne!(queue[0].file.id, prev);
        }
    }

    #[test]
    fn estimated_total_seconds_sums_and_saturates() {
        let stages = vec![
            ClassStage {
                duration: 30,
                count: 5,
                stage_files: Vec::new(),
                folder_name: None,
            },
            ClassStage {
                duration: 60,
                count: 5,
                stage_files: Vec::new(),
                folder_name: None,
            },
            ClassStage {
                duration: 300,
                count: 2,
                stage_files: Vec::new(),
                folder_name: None,
            },
        ];
        assert_eq!(estimated_total_seconds(&stages), 1050);
        assert_eq!(estimated_total_seconds(&[]), 0);

        let extreme = vec![
            ClassStage {
                duration: u32::MAX,
                count: u32::MAX,
                stage_files: Vec::new(),
                folder_name: None,
            },
            ClassStage {
                duration: u32::MAX,
                count: u32::MAX,
                stage_files: Vec::new(),
                folder_name: None,
            },
        ];
        assert_eq!(estimated_total_seconds(&extreme), u64::MAX);
    }
}
