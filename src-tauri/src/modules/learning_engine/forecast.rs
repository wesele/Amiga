use chrono::{Datelike, Duration, NaiveDate};
use std::collections::HashMap;

use super::ability::{
    compute_skill_ability, continuous_to_theta, fuse_coverage_and_irt, irt_practice_prob,
    item_mastery_credit, procedural_transfer_factor, task_irt_weight, theta_to_continuous,
    update_irt_theta_for_task, LEVEL_MASTERY_THRESHOLD,
};
use super::fsrs::{
    daily_encoding_efficiency, fatigue_efficiency, initial_difficulty, initial_stability,
    next_difficulty, next_forget_stability, next_recall_stability, next_same_day_stability,
    retrievability,
};
use super::scheduler::{allowed_task_types, daily_new_item_budget, DUE_RETRIEVABILITY_THRESHOLD};
use super::types::{
    ChannelForecast, EngineItem, ForecastCurvePoint, ForecastResult, ItemMemoryState, SkillChannel,
    TaskBankEntry, TaskType, UserEngineParams, SECONDS_PER_DAY,
};

const MONTE_CARLO_ROLLOUTS: usize = 48;

struct Xorshift64 {
    state: u64,
}

impl Xorshift64 {
    fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1_u64 << 53) as f64)
    }

    fn next_normal(&mut self) -> f64 {
        let u1 = self.next_f64().clamp(1e-9, 1.0 - 1e-9);
        let u2 = self.next_f64();
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
    }
}

#[derive(Clone, Copy)]
struct SimMem {
    stability: f64,
    difficulty: f64,
    last_day: i32,
    same_day_reps: u32,
}

struct SimItemMeta {
    cefr_idx: usize,
    weight: f64,
}

struct SimWorkspace {
    metas: Vec<SimItemMeta>,
    base_mems: [Vec<Option<SimMem>>; 2],
    base_seen: [Vec<usize>; 2],
    level_buckets: [Vec<usize>; 6],
    level_weights: [f64; 6],
}

fn build_sim_working_set(
    items: &[EngineItem],
    states: &HashMap<(String, SkillChannel), ItemMemoryState>,
    now_ts: i64,
) -> SimWorkspace {
    let mut level_weights = [0.0_f64; 6];
    let mut level_buckets: [Vec<usize>; 6] = Default::default();
    let mut metas = Vec::with_capacity(items.len());
    let mut mem_listen = Vec::with_capacity(items.len());
    let mut mem_speak = Vec::with_capacity(items.len());
    let mut seen_listen = Vec::new();
    let mut seen_speak = Vec::new();

    for (idx, it) in items.iter().enumerate() {
        let lvl = it.cefr_level.index();
        let w = if it.weight <= 0.0 {
            0.0
        } else {
            it.weight.max(0.05)
        };
        if w > 0.0 {
            level_weights[lvl] += w;
            level_buckets[lvl].push(idx);
        }
        metas.push(SimItemMeta {
            cefr_idx: lvl,
            weight: w,
        });

        let to_sim = |ch: SkillChannel| -> Option<SimMem> {
            states.get(&(it.id.clone(), ch)).map(|st| {
                let elapsed_days = ((now_ts - st.last_review_ts).max(0) as f64) / SECONDS_PER_DAY;
                let last_day = -(elapsed_days.round() as i32);
                SimMem {
                    stability: st.stability,
                    difficulty: st.difficulty,
                    last_day,
                    same_day_reps: st.same_day_reps,
                }
            })
        };
        let ml = to_sim(SkillChannel::Listen);
        if ml.is_some() {
            seen_listen.push(idx);
        }
        mem_listen.push(ml);

        let ms = to_sim(SkillChannel::Speak);
        if ms.is_some() {
            seen_speak.push(idx);
        }
        mem_speak.push(ms);
    }

    for bucket in &mut level_buckets {
        bucket.sort_by(|&a, &b| {
            metas[b]
                .weight
                .partial_cmp(&metas[a].weight)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    SimWorkspace {
        metas,
        base_mems: [mem_listen, mem_speak],
        base_seen: [seen_listen, seen_speak],
        level_buckets,
        level_weights,
    }
}

/// FSRS-6 single-step review update inside the Monte Carlo simulator (aligned with `fsrs.rs`).
#[allow(clippy::too_many_arguments)]
fn sim_apply_review(
    prev: Option<SimMem>,
    other_ch_prev: Option<SimMem>,
    ch_idx: usize,
    _item_cefr_idx: usize,
    grade: u8,
    day: i32,
    stab_scale: f64,
    decay_scale: f64,
    eff: f64,
    enc_eff: f64,
) -> SimMem {
    let g = grade.clamp(1, 4);
    let eff = eff.clamp(0.35, 1.0);
    let enc = enc_eff.clamp(0.45, 1.0);

    let Some(p) = prev else {
        let other_r = other_ch_prev.map_or(0.0, |ost| {
            retrievability(
                (day - ost.last_day).max(0) as f64,
                ost.stability,
                decay_scale,
            )
        });
        let scaffold_s_mult = if ch_idx == 1 {
            1.0 + 0.35 * other_r
        } else {
            1.0 + 0.55 * other_r
        };
        let scaffold_d_relief = if ch_idx == 1 {
            0.75 * other_r
        } else {
            1.10 * other_r
        };
        let s0 = initial_stability(g, stab_scale) * (0.75 + 0.25 * eff) * enc * scaffold_s_mult;
        let d0 = (initial_difficulty(g) - scaffold_d_relief + 0.8 * (1.0 - enc)).clamp(1.0, 10.0);
        return SimMem {
            stability: s0.clamp(0.15, 3650.0),
            difficulty: d0,
            last_day: day,
            same_day_reps: 1,
        };
    };

    let elapsed = (day - p.last_day).max(0) as f64;
    let r_before = retrievability(elapsed, p.stability, decay_scale);
    let is_same_day = p.last_day == day;
    let same_day_reps = if is_same_day {
        p.same_day_reps.saturating_add(1)
    } else {
        1
    };

    let next_d = next_difficulty(p.difficulty, g);
    let next_s = if is_same_day {
        let base_s = next_same_day_stability(p.stability, g, p.same_day_reps.max(1));
        if g >= 3 {
            p.stability + (base_s - p.stability) * (0.75 + 0.25 * eff)
        } else {
            base_s
        }
    } else if g == 1 {
        next_forget_stability(p.difficulty, p.stability, r_before, stab_scale)
    } else {
        let raw_s = next_recall_stability(p.difficulty, p.stability, r_before, g, stab_scale);
        p.stability + (raw_s - p.stability) * (0.70 + 0.30 * eff)
    };

    SimMem {
        stability: next_s.clamp(0.15, 3650.0),
        difficulty: next_d,
        last_day: day,
        same_day_reps,
    }
}

/// Asymmetric cross-modal reinforcement inside the simulator (mirrors `fsrs::cross_modal_reinforcement`).
#[allow(clippy::too_many_arguments)]
fn sim_apply_cross_modal(
    source_ch: usize,
    source_grade: u8,
    item_idx: usize,
    day: i32,
    stab_scale: f64,
    decay_scale: f64,
    mems: &mut [Vec<Option<SimMem>>; 2],
    seen_indices: &mut [Vec<usize>; 2],
) {
    if source_grade < 3 {
        return;
    }
    let target_ch = 1 - source_ch;
    let existing = mems[target_ch][item_idx];
    match (source_ch, existing) {
        // Speak -> Listen: creates lightweight initial familiarity trace if unseen
        (1, None) => {
            mems[0][item_idx] = Some(SimMem {
                stability: (initial_stability(2, stab_scale) * 0.55).clamp(0.15, 3650.0),
                difficulty: (initial_difficulty(2) + 0.5).clamp(1.0, 10.0),
                last_day: day,
                same_day_reps: 1,
            });
            seen_indices[0].push(item_idx);
        }
        // Speak -> Listen on existing spaced trace
        (1, Some(prev)) => {
            let el = (day - prev.last_day).max(0) as f64;
            if el >= 1.0 {
                let r_before = retrievability(el, prev.stability, decay_scale);
                let full_s =
                    next_recall_stability(prev.difficulty, prev.stability, r_before, 3, stab_scale);
                let transferred_s = prev.stability + 0.28 * (full_s - prev.stability);
                mems[0][item_idx] = Some(SimMem {
                    stability: transferred_s.clamp(0.15, 3650.0),
                    last_day: day,
                    same_day_reps: 1,
                    ..prev
                });
            }
        }
        // Listen -> Speak on existing spaced trace
        (0, Some(prev)) => {
            let el = (day - prev.last_day).max(0) as f64;
            if el >= 1.0 {
                let r_before = retrievability(el, prev.stability, decay_scale);
                let full_s =
                    next_recall_stability(prev.difficulty, prev.stability, r_before, 3, stab_scale);
                let transferred_s = prev.stability + 0.10 * (full_s - prev.stability);
                mems[1][item_idx] = Some(SimMem {
                    stability: transferred_s.clamp(0.15, 3650.0),
                    last_day: day,
                    same_day_reps: 1,
                    ..prev
                });
            }
        }
        _ => {}
    }
}

/// Compute consolidated FSRS-6 coverage level in [0.0, 6.0] and observed count.
fn sim_coverage_level(
    metas: &[SimItemMeta],
    mems: &[Option<SimMem>],
    seen_indices: &[usize],
    level_weights: &[f64; 6],
    decay_scale: f64,
    day: i32,
) -> (f64, usize) {
    let mut recalled_sum = [0.0_f64; 6];
    let mut observed = 0usize;

    for &idx in seen_indices {
        if let Some(mem) = mems[idx] {
            observed += 1;
            let elapsed = (day - mem.last_day).max(0) as f64;
            let r = retrievability(elapsed, mem.stability, decay_scale);
            recalled_sum[metas[idx].cefr_idx] +=
                metas[idx].weight * item_mastery_credit(r, mem.stability);
        }
    }

    let mut cov_level = 0.0_f64;
    let mut prev_eff = 1.0_f64;
    for idx in 0..6 {
        if level_weights[idx] == 0.0 {
            break;
        }
        let cov = (recalled_sum[idx] / level_weights[idx]).clamp(0.0, 1.0);
        let raw_p = (cov / LEVEL_MASTERY_THRESHOLD).clamp(0.0, 1.0);
        let gate = if idx == 0 {
            1.0
        } else {
            0.15 + 0.85 * prev_eff
        };
        let eff = raw_p * gate;
        cov_level += eff;
        prev_eff = eff;
    }
    (cov_level.clamp(0.0, 6.0), observed)
}

#[allow(clippy::too_many_arguments)]
fn sim_channel_ability(
    cov_level: f64,
    observed: usize,
    total_items: usize,
    theta: f64,
    sigma: f64,
    day: i32,
    last_active_day: Option<i32>,
    placement_completed: bool,
) -> f64 {
    let idle_days = last_active_day.map_or(0.0, |ld| (day - ld).max(0) as f64);
    let eff_idle = (idle_days - 3.0).max(0.0);
    let eff_irt_sigma = (sigma.powi(2) + 0.015 * eff_idle).sqrt().clamp(0.12, 2.0);
    let drift_alpha = 1.0 - (-eff_idle / 24.0).exp();
    let eff_theta =
        theta * (1.0 - 0.80 * drift_alpha) + continuous_to_theta(cov_level) * (0.80 * drift_alpha);
    let irt_level = theta_to_continuous(eff_theta);

    let (fused, _) = fuse_coverage_and_irt(
        cov_level,
        observed,
        total_items,
        irt_level,
        eff_irt_sigma,
        placement_completed,
    );
    fused
}

/// Task cadence aligned with `TaskType::default_duration_sec()` in `types.rs`
/// and real interactive bundle sizes.
/// Returns `(avg_task_mins, avg_bundle, rep_task_type, interactive_share)`.
fn sim_task_cadence(allowed: &[TaskType], ch_idx: usize) -> (f64, usize, TaskType, f64) {
    let channel = if ch_idx == 0 {
        SkillChannel::Listen
    } else {
        SkillChannel::Speak
    };
    let mut dur_sum = 0.0;
    let mut bundle_sum = 0.0;
    let mut count = 0usize;
    let mut interactive_count = 0usize;
    let mut rep_type = None;

    for &t in allowed {
        if t.default_channel() != channel && t != TaskType::Flashcard {
            continue;
        }
        if t != TaskType::Flashcard {
            interactive_count += 1;
            if rep_type.is_none() {
                rep_type = Some(t);
            }
        }
        let mins = (t.default_duration_sec() as f64) / 60.0;
        let bundle = match t {
            TaskType::Flashcard => 4.0,
            TaskType::ListeningComp => 3.5,
            TaskType::Dictation => 2.5,
            TaskType::Shadowing => 2.5,
            TaskType::SituationalQa => 3.0,
        };
        dur_sum += mins;
        bundle_sum += bundle;
        count += 1;
    }
    let final_rep = rep_type
        .or_else(|| allowed.first().copied())
        .unwrap_or(TaskType::Flashcard);
    if count == 0 {
        return (0.90, 3, final_rep, 0.0);
    }
    let avg_mins = (dur_sum / count as f64).clamp(0.45, 1.50);
    let avg_bundle = (bundle_sum / count as f64).round().clamp(2.0, 4.0) as usize;
    // In interactive mode, scheduler favors deeper comprehension/production tasks (~80%)
    // over isolated flashcards (~20%) via `pedagogical_depth`.
    let interactive_share = if interactive_count == 0 {
        0.0
    } else if interactive_count == count {
        1.0
    } else {
        0.80
    };
    (avg_mins, avg_bundle, final_rep, interactive_share)
}

fn pick_next_unseen_item(
    ws: &SimWorkspace,
    mems: &[Option<SimMem>],
    cursors: &mut [usize; 6],
    target_lvl_est: f64,
) -> Option<usize> {
    let mut level_order: [usize; 6] = [0, 1, 2, 3, 4, 5];
    let target = target_lvl_est.clamp(0.0, 5.0);
    // Prioritize lowest unexhausted levels near the learner's frontier so A1 prerequisites
    // are systematically mastered before jumping into B1.
    level_order.sort_by(|&a, &b| {
        let da = ((a as f64) - target).abs() + if (a as f64) > target + 0.55 { 0.9 } else { 0.0 };
        let db = ((b as f64) - target).abs() + if (b as f64) > target + 0.55 { 0.9 } else { 0.0 };
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });

    for lvl in level_order {
        let bucket = &ws.level_buckets[lvl];
        while cursors[lvl] < bucket.len() {
            let idx = bucket[cursors[lvl]];
            cursors[lvl] += 1;
            if mems[idx].is_none() {
                return Some(idx);
            }
        }
    }
    None
}

/// Structural generative true proficiency level in [0.0, 6.0]:
/// Combines FSRS-consolidated curriculum knowledge (scaled by modality procedural transfer)
/// with any unobserved prior knowledge (e.g. from placement), without double-counting.
#[inline]
fn structural_true_level(
    cov_level: f64,
    proc_transfer: f64,
    init_theta_lvl: f64,
    idle_days: f64,
) -> f64 {
    let acquired = cov_level * proc_transfer;
    let eff_idle = (idle_days - 3.0).max(0.0);
    let prior_retention = (-eff_idle / 40.0).exp();
    let unobserved_prior = (init_theta_lvl - acquired).max(0.0) * prior_retention;
    (acquired + unobserved_prior).clamp(0.0, 6.0)
}

#[allow(clippy::too_many_arguments)]
fn simulate_single_trajectory(
    ws: &SimWorkspace,
    base_params: &UserEngineParams,
    allowed: &[TaskType],
    daily_minutes: u32,
    horizon_days: u32,
    init_listen_val: f64,
    init_speak_val: f64,
    init_last_listen_day: Option<i32>,
    init_last_speak_day: Option<i32>,
    rng: &mut Xorshift64,
) -> Vec<(f64, f64)> {
    let param_unc = if base_params.calibration_rmse.is_some() {
        0.06
    } else {
        0.22
    };
    let stab_scale =
        (base_params.stability_scale * (1.0 + param_unc * rng.next_normal())).clamp(0.45, 1.85);
    let decay_scale =
        (base_params.decay_scale * (1.0 + param_unc * rng.next_normal())).clamp(0.50, 1.75);

    let mut est_theta = [
        (base_params.listen_theta + base_params.listen_sigma * 0.45 * rng.next_normal())
            .clamp(-3.5, 3.5),
        (base_params.speak_theta + base_params.speak_sigma * 0.45 * rng.next_normal())
            .clamp(-3.5, 3.5),
    ];
    let mut est_sigma = [base_params.listen_sigma, base_params.speak_sigma];
    let init_theta_lvl = [
        theta_to_continuous(est_theta[0]),
        theta_to_continuous(est_theta[1]),
    ];

    let proc_transfer = [
        procedural_transfer_factor(allowed, SkillChannel::Listen),
        procedural_transfer_factor(allowed, SkillChannel::Speak),
    ];

    let mut mems = ws.base_mems.clone();
    let mut seen_indices = ws.base_seen.clone();
    let mut lvl_cursors = [[0usize; 6]; 2];
    let mut last_active_day = [init_last_listen_day, init_last_speak_day];

    let mut points = Vec::with_capacity(horizon_days as usize + 1);
    points.push((init_listen_val, init_speak_val));

    let has_speak_tasks = allowed
        .iter()
        .any(|t| t.default_channel() == SkillChannel::Speak || *t == TaskType::Flashcard);
    let has_listen_tasks = allowed
        .iter()
        .any(|t| t.default_channel() == SkillChannel::Listen || *t == TaskType::Flashcard);
    let cadence = [sim_task_cadence(allowed, 0), sim_task_cadence(allowed, 1)];

    let soft_new_cap = daily_new_item_budget(daily_minutes);
    let hard_new_cap = soft_new_cap + (soft_new_cap / 3).max(4);

    // Track rolling coverage across days (avoids redundant 3x/day scans)
    let (init_cov_l, _) = sim_coverage_level(
        &ws.metas,
        &mems[0],
        &seen_indices[0],
        &ws.level_weights,
        decay_scale,
        0,
    );
    let (init_cov_s, _) = sim_coverage_level(
        &ws.metas,
        &mems[1],
        &seen_indices[1],
        &ws.level_weights,
        decay_scale,
        0,
    );
    let mut cur_cov = [init_cov_l, init_cov_s];
    let init_cov = [init_cov_l, init_cov_s];
    let mut total_task_idx = 0usize;

    for d in 1..=(horizon_days as i32) {
        let mut ch_tasks_today = [0usize, 0usize];

        if daily_minutes > 0 && !allowed.is_empty() {
            let mut due_q: [Vec<(usize, f64)>; 2] = [Vec::new(), Vec::new()];
            for ch_idx in 0..2 {
                for &idx in &seen_indices[ch_idx] {
                    if let Some(mem) = mems[ch_idx][idx] {
                        let r =
                            retrievability((d - mem.last_day) as f64, mem.stability, decay_scale);
                        if r < DUE_RETRIEVABILITY_THRESHOLD {
                            due_q[ch_idx].push((idx, (1.0 - r) * ws.metas[idx].weight));
                        }
                    }
                }
                due_q[ch_idx]
                    .sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            }

            let mut due_ptr = [0usize, 0usize];
            let mut mins_used = 0.0_f64;
            let mut new_load_today = 0.0_f64;
            let mut new_count_today = 0_usize;
            let mut task_idx = 0_usize;
            let mut light_ptr = [0usize, 0usize];
            let mut probe_seq = (d as usize) % 2;
            let target_mins = daily_minutes as f64;

            while mins_used < target_mins && task_idx < 240 {
                let eff = fatigue_efficiency(mins_used);
                let l_cov_n = seen_indices[0].len();
                let s_cov_n = seen_indices[1].len();

                let ch_idx = if !has_speak_tasks {
                    0
                } else if !has_listen_tasks {
                    1
                } else if ch_tasks_today[0] != ch_tasks_today[1] {
                    if ch_tasks_today[0] < ch_tasks_today[1] {
                        0
                    } else {
                        1
                    }
                } else if (due_ptr[0] < due_q[0].len()) != (due_ptr[1] < due_q[1].len()) {
                    if due_ptr[0] < due_q[0].len() {
                        0
                    } else {
                        1
                    }
                } else if l_cov_n + 6 < s_cov_n {
                    0
                } else if s_cov_n + 6 < l_cov_n || cur_cov[1] + 0.15 < cur_cov[0] {
                    1
                } else {
                    0
                };

                let (task_mins, bundle, rep_task_type, interactive_share) = cadence[ch_idx];
                let mut picked = Vec::with_capacity(bundle);
                let mut is_light_consolidation = false;

                // 1. Prioritize FSRS overdue reviews
                while picked.len() < bundle && due_ptr[ch_idx] < due_q[ch_idx].len() {
                    picked.push((due_q[ch_idx][due_ptr[ch_idx]].0, false));
                    due_ptr[ch_idx] += 1;
                }

                // 2. Introduce new frontier items within FSRS workload-balanced budget
                let lvl_est = cur_cov[ch_idx];
                let new_per_task_limit = if rep_task_type == TaskType::Flashcard {
                    bundle
                } else {
                    bundle.min(3)
                };
                let mut new_in_task = 0usize;
                while picked.len() < bundle
                    && new_in_task < new_per_task_limit
                    && (new_load_today as usize) < soft_new_cap
                {
                    if let Some(new_idx) =
                        pick_next_unseen_item(ws, &mems[ch_idx], &mut lvl_cursors[ch_idx], lvl_est)
                    {
                        picked.push((new_idx, true));
                        // Cross-modal familiarity halves novel cognitive encoding load
                        let load = if mems[1 - ch_idx][new_idx].is_some() {
                            0.55
                        } else {
                            1.0
                        };
                        new_load_today += load;
                        new_count_today += 1;
                        new_in_task += 1;
                    } else {
                        break;
                    }
                }

                // 3. Soft overflow under remaining time & healthy cognitive efficiency
                if picked.is_empty() && (new_load_today as usize) < hard_new_cap && eff >= 0.55 {
                    if let Some(new_idx) =
                        pick_next_unseen_item(ws, &mems[ch_idx], &mut lvl_cursors[ch_idx], lvl_est)
                    {
                        picked.push((new_idx, true));
                        let load = if mems[1 - ch_idx][new_idx].is_some() {
                            0.55
                        } else {
                            1.0
                        };
                        new_load_today += load;
                        new_count_today += 1;
                    }
                }

                // 4. Same-day light consolidation once all due items & daily new budget are completed
                if picked.is_empty() && !seen_indices[ch_idx].is_empty() {
                    is_light_consolidation = true;
                    let n_seen = seen_indices[ch_idx].len();
                    for _ in 0..bundle.min(n_seen) {
                        let idx = seen_indices[ch_idx][light_ptr[ch_idx] % n_seen];
                        light_ptr[ch_idx] += 1;
                        picked.push((idx, false));
                    }
                }
                if picked.is_empty() {
                    break;
                }

                // Compute true latent proficiency for generating realistic outcomes (NO martingale!)
                let idle_ch = last_active_day[ch_idx].map_or(0.0, |ld| (d - ld).max(0) as f64);
                let eff_cov_for_true = if cur_cov[ch_idx] > init_cov[ch_idx] {
                    init_cov[ch_idx] + (cur_cov[ch_idx] - init_cov[ch_idx]) * proc_transfer[ch_idx]
                } else {
                    cur_cov[ch_idx]
                };
                let true_lvl =
                    structural_true_level(eff_cov_for_true, 1.0, init_theta_lvl[ch_idx], idle_ch);
                let true_theta = continuous_to_theta(true_lvl);

                let is_probe = !is_light_consolidation
                    && total_task_idx > 0
                    && total_task_idx % 10 == 4
                    && ch_idx == (probe_seq % 2);
                if total_task_idx % 10 == 4 {
                    probe_seq += 1;
                }

                let avg_item_lvl = picked
                    .iter()
                    .map(|(i, _)| ws.metas[*i].cefr_idx as f64)
                    .sum::<f64>()
                    / picked.len() as f64;
                let diff_b = if is_probe {
                    // Calibration probes target near estimated theta to maximize Fisher info
                    (est_theta[ch_idx] + 0.25).clamp(-3.0, 3.0)
                } else {
                    continuous_to_theta(avg_item_lvl + 0.45).clamp(-3.0, 3.0)
                };

                // Generative success probability driven by TRUE proficiency (not stale estimate!)
                let p_true_irt = irt_practice_prob(true_theta, diff_b, is_probe);
                let enc_eff = daily_encoding_efficiency(new_count_today);
                let mut score_sum = 0.0;
                let mut actual_task_mins = 0.0_f64;

                for (item_i, was_new) in &picked {
                    let prev = mems[ch_idx][*item_i];
                    let other_prev = mems[1 - ch_idx][*item_i];
                    // FSRS-rs style distinct time accounting scaled by CEFR linguistic complexity
                    // (matches Cervantes PCIC & content.rs sentence lengths: A1 5-8w, A2 8-12w, B1 10-15w):
                    // Mixes interactive audio/speaking time (`interactive_share`) and flashcard time.
                    let item_cefr_idx = ws.metas[*item_i].cefr_idx;
                    let cefr_inter_mult = 1.0 + 0.40 * (item_cefr_idx as f64);
                    let cefr_card_mult = 1.0 + 0.20 * (item_cefr_idx as f64);
                    let item_time_min = if *was_new {
                        let inter =
                            (if other_prev.is_some() { 1.00 } else { 1.50 }) * cefr_inter_mult;
                        let card =
                            (if other_prev.is_some() { 0.35 } else { 0.55 }) * cefr_card_mult;
                        interactive_share * inter + (1.0 - interactive_share) * card
                    } else if is_light_consolidation {
                        let inter = 0.36 * cefr_card_mult;
                        let card = 0.22 * cefr_card_mult;
                        interactive_share * inter + (1.0 - interactive_share) * card
                    } else {
                        let inter = 0.52 * cefr_inter_mult;
                        let card = 0.24 * cefr_card_mult;
                        interactive_share * inter + (1.0 - interactive_share) * card
                    };
                    actual_task_mins += item_time_min;
                    let base_p = if is_probe {
                        p_true_irt
                    } else if is_light_consolidation {
                        let r = prev.map_or(0.92, |st| {
                            retrievability((d - st.last_day) as f64, st.stability, decay_scale)
                        });
                        (0.80 * r + 0.20 * p_true_irt).clamp(0.78, 0.96)
                    } else if let Some(st) = prev {
                        let r = retrievability((d - st.last_day) as f64, st.stability, decay_scale);
                        (0.75 * r + 0.25 * p_true_irt).clamp(0.25, 0.96)
                    } else {
                        // First-exposure L2 learning: harder when item CEFR is at/above current level
                        let cross_bonus = if other_prev.is_some() { 0.12 } else { 0.0 };
                        (0.55 * p_true_irt + 0.22 * enc_eff * eff + cross_bonus).clamp(0.35, 0.88)
                    };

                    let pass = rng.next_f64() < base_p;
                    let item_cefr = ws.metas[*item_i].cefr_idx as f64;
                    let grade = if is_light_consolidation {
                        if pass {
                            3
                        } else {
                            2
                        }
                    } else if !pass {
                        1
                    } else if *was_new {
                        // Authentic FSRS-6 first-exposure grading for L2 items:
                        // - Brand-new items at/above current CEFR start as Hard (D0=5.11, S0=1.29d)
                        //   unless already cross-modally familiar or clearly below current level.
                        // - Easy (S0=8.3d, D0=1.0) only applies when learner already mastered the tier.
                        if true_lvl >= item_cefr + 1.0 && base_p > 0.85 {
                            4
                        } else if other_prev.is_some() || true_lvl >= item_cefr + 0.35 {
                            3
                        } else {
                            2
                        }
                    } else if eff < 0.72 {
                        2
                    } else if base_p > 0.91 && eff >= 0.85 {
                        4
                    } else {
                        3
                    };

                    if *was_new {
                        seen_indices[ch_idx].push(*item_i);
                    }
                    if !is_light_consolidation || pass {
                        mems[ch_idx][*item_i] = Some(sim_apply_review(
                            prev,
                            other_prev,
                            ch_idx,
                            item_cefr_idx,
                            grade,
                            d,
                            stab_scale,
                            decay_scale,
                            eff,
                            enc_eff,
                        ));
                        if !is_light_consolidation {
                            sim_apply_cross_modal(
                                ch_idx,
                                grade,
                                *item_i,
                                d,
                                stab_scale,
                                decay_scale,
                                &mut mems,
                                &mut seen_indices,
                            );
                        }
                    }

                    score_sum += if is_probe {
                        if pass {
                            1.0
                        } else {
                            0.0
                        }
                    } else if !pass {
                        0.20
                    } else if !is_light_consolidation {
                        0.93
                    } else {
                        0.86
                    };
                }

                // Dynamic State-Space IRT update using outcome generated from TRUE proficiency
                if !is_light_consolidation {
                    let task_y = score_sum / picked.len() as f64;
                    let irt_w = task_irt_weight(Some(rep_task_type), is_probe) * eff;
                    let (nt, ns) = update_irt_theta_for_task(
                        est_theta[ch_idx],
                        est_sigma[ch_idx],
                        diff_b,
                        task_y,
                        irt_w,
                        is_probe,
                    );
                    est_theta[ch_idx] = nt;
                    est_sigma[ch_idx] = ns;
                    last_active_day[ch_idx] = Some(d);
                }

                ch_tasks_today[ch_idx] += 1;
                mins_used += actual_task_mins.max(task_mins * 0.5);
                task_idx += 1;
                total_task_idx += 1;
            }
        }

        // Single end-of-day consolidated coverage scan.
        // Transfer-Appropriate Processing (`proc_transfer`) applies only to *new* coverage gained
        // under the active mode so Day 0 ability never cliffs when toggling silent/quiet mode.
        let (cov_l, obs_l) = sim_coverage_level(
            &ws.metas,
            &mems[0],
            &seen_indices[0],
            &ws.level_weights,
            decay_scale,
            d,
        );
        let (cov_s, obs_s) = sim_coverage_level(
            &ws.metas,
            &mems[1],
            &seen_indices[1],
            &ws.level_weights,
            decay_scale,
            d,
        );
        cur_cov = [cov_l, cov_s];

        let eff_cov_l = if cov_l > init_cov[0] {
            init_cov[0] + (cov_l - init_cov[0]) * proc_transfer[0]
        } else {
            cov_l
        };
        let eff_cov_s = if cov_s > init_cov[1] {
            init_cov[1] + (cov_s - init_cov[1]) * proc_transfer[1]
        } else {
            cov_s
        };

        let l_val = sim_channel_ability(
            eff_cov_l,
            obs_l,
            ws.metas.len(),
            est_theta[0],
            est_sigma[0],
            d,
            last_active_day[0],
            base_params.placement_completed,
        );
        let s_val = sim_channel_ability(
            eff_cov_s,
            obs_s,
            ws.metas.len(),
            est_theta[1],
            est_sigma[1],
            d,
            last_active_day[1],
            base_params.placement_completed,
        );
        points.push((l_val, s_val));
    }

    points
}

#[allow(clippy::too_many_arguments)]
fn aggregate_monte_carlo(
    ws: &SimWorkspace,
    base_params: &UserEngineParams,
    allowed: &[TaskType],
    daily_minutes: u32,
    horizon_days: u32,
    today_date: NaiveDate,
    init_listen_val: f64,
    init_speak_val: f64,
    init_last_listen_day: Option<i32>,
    init_last_speak_day: Option<i32>,
    seed: u64,
) -> (Vec<ForecastCurvePoint>, Vec<ForecastCurvePoint>) {
    let mut rng = Xorshift64::new(seed);
    let days_len = horizon_days as usize + 1;
    let mut l_samples: Vec<Vec<f64>> = vec![Vec::with_capacity(MONTE_CARLO_ROLLOUTS); days_len];
    let mut s_samples: Vec<Vec<f64>> = vec![Vec::with_capacity(MONTE_CARLO_ROLLOUTS); days_len];

    for _ in 0..MONTE_CARLO_ROLLOUTS {
        let traj = simulate_single_trajectory(
            ws,
            base_params,
            allowed,
            daily_minutes,
            horizon_days,
            init_listen_val,
            init_speak_val,
            init_last_listen_day,
            init_last_speak_day,
            &mut rng,
        );
        for (d, (lv, sv)) in traj.into_iter().enumerate() {
            l_samples[d].push(lv);
            s_samples[d].push(sv);
        }
    }

    let to_curve = |samples_per_day: &mut Vec<Vec<f64>>,
                    init_sigma: f64,
                    is_calibrated: bool|
     -> Vec<ForecastCurvePoint> {
        let model_unc_floor = if is_calibrated { 0.06 } else { 0.28 };
        samples_per_day
            .iter_mut()
            .enumerate()
            .map(|(d, vals)| {
                vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let n = vals.len().max(1);
                let mean = vals.iter().sum::<f64>() / n as f64;
                let extra_spread = 1.28
                    * (init_sigma * 0.30 * (-(d as f64) / 25.0).exp()
                        + model_unc_floor * ((d as f64) / 30.0).min(1.0));
                let p10 = (vals[(n as f64 * 0.10) as usize] - extra_spread * 0.5).clamp(0.0, 6.0);
                let p90 = (vals[((n as f64 * 0.90) as usize).min(n - 1)] + extra_spread * 0.5)
                    .clamp(0.0, 6.0);
                let date_str = (today_date + Duration::days(d as i64))
                    .format("%Y-%m-%d")
                    .to_string();
                ForecastCurvePoint {
                    day_offset: d as i32,
                    local_date: date_str,
                    mean,
                    p10,
                    p90,
                }
            })
            .collect()
    };

    let is_cal = base_params.calibration_rmse.is_some();
    (
        to_curve(&mut l_samples, base_params.listen_sigma, is_cal),
        to_curve(&mut s_samples, base_params.speak_sigma, is_cal),
    )
}

/// Generate future 3-scenario curves (`no_study`, `recommended`, `custom`) for both Listen & Speak
/// with Monte Carlo confidence intervals (`p10`, `mean`, `p90`).
#[allow(clippy::too_many_arguments)]
pub fn simulate_forecast(
    items: &[EngineItem],
    states: &HashMap<(String, SkillChannel), ItemMemoryState>,
    _task_bank: &[TaskBankEntry],
    params: &UserEngineParams,
    horizon_days: u32,
    custom_minutes: u32,
    today_date: NaiveDate,
    now_ts: i64,
    last_listen_ts: Option<i64>,
    last_speak_ts: Option<i64>,
) -> ForecastResult {
    let horizon = horizon_days.clamp(7, 90);
    let rec_mins = params.daily_goal_minutes.clamp(5, 120);
    let cust_mins = custom_minutes.clamp(5, 120);
    let allowed = allowed_task_types(params.quiet_mode, params.silent_mode);

    let init_listen_val = compute_skill_ability(
        items,
        states,
        SkillChannel::Listen,
        params,
        now_ts,
        last_listen_ts,
    )
    .continuous_level;
    let init_speak_val = compute_skill_ability(
        items,
        states,
        SkillChannel::Speak,
        params,
        now_ts,
        last_speak_ts,
    )
    .continuous_level;

    let init_last_listen_day =
        last_listen_ts.map(|ts| -(((now_ts - ts).max(0) as f64 / SECONDS_PER_DAY).round() as i32));
    let init_last_speak_day =
        last_speak_ts.map(|ts| -(((now_ts - ts).max(0) as f64 / SECONDS_PER_DAY).round() as i32));

    let ws = build_sim_working_set(items, states, now_ts);
    let seed_base = (today_date.num_days_from_ce() as u64) ^ ((states.len() as u64) << 16);

    let (no_l, no_s) = aggregate_monte_carlo(
        &ws,
        params,
        &allowed,
        0,
        horizon,
        today_date,
        init_listen_val,
        init_speak_val,
        init_last_listen_day,
        init_last_speak_day,
        seed_base ^ 0x1111,
    );

    let (rec_l, rec_s) = aggregate_monte_carlo(
        &ws,
        params,
        &allowed,
        rec_mins,
        horizon,
        today_date,
        init_listen_val,
        init_speak_val,
        init_last_listen_day,
        init_last_speak_day,
        seed_base ^ 0x2222,
    );

    let (cust_l, cust_s) = if cust_mins == rec_mins {
        (rec_l.clone(), rec_s.clone())
    } else {
        aggregate_monte_carlo(
            &ws,
            params,
            &allowed,
            cust_mins,
            horizon,
            today_date,
            init_listen_val,
            init_speak_val,
            init_last_listen_day,
            init_last_speak_day,
            seed_base ^ 0x3333,
        )
    };

    ForecastResult {
        horizon_days: horizon,
        recommended_minutes: rec_mins,
        custom_minutes: cust_mins,
        listen: ChannelForecast {
            no_study: no_l,
            recommended: rec_l,
            custom: cust_l,
        },
        speak: ChannelForecast {
            no_study: no_s,
            recommended: rec_s,
            custom: cust_s,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::learning_engine::types::{ItemKind, CEFR_ORDER};

    fn make_curriculum(per_level: usize) -> Vec<EngineItem> {
        let mut items = Vec::new();
        for lvl in CEFR_ORDER.iter().take(4) {
            for i in 0..per_level {
                items.push(EngineItem {
                    id: format!("{}-{i}", lvl.as_str()),
                    target_lang: "es".to_string(),
                    kind: ItemKind::Vocab,
                    cefr_level: *lvl,
                    key_text: format!("k-{}-{i}", lvl.as_str()),
                    display_text: format!("w-{i}"),
                    translation_zh: "词".to_string(),
                    weight: 1.0,
                });
            }
        }
        items
    }

    #[test]
    fn no_study_is_near_flat_short_term_and_declines_long_term() {
        let items = make_curriculum(30);
        let now = 1_700_000_000;
        let mut states = HashMap::new();
        for i in 0..27 {
            let id = format!("A1-{i}");
            for ch in [SkillChannel::Listen, SkillChannel::Speak] {
                states.insert(
                    (id.clone(), ch),
                    ItemMemoryState {
                        item_id: id.clone(),
                        channel: ch,
                        stability: 12.0,
                        difficulty: 5.0,
                        reps: 3,
                        lapses: 0,
                        last_review_ts: now,
                        last_review_day: "2026-12-14".to_string(),
                        same_day_reps: 1,
                        last_grade: 3,
                    },
                );
            }
        }
        let params = UserEngineParams {
            listen_theta: -2.0,
            listen_sigma: 0.4,
            speak_theta: -2.1,
            speak_sigma: 0.4,
            updated_ts: now,
            ..Default::default()
        };
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let fc = simulate_forecast(
            &items,
            &states,
            &[],
            &params,
            30,
            20,
            today,
            now,
            Some(now),
            Some(now),
        );

        let d0 = fc.listen.no_study[0].mean;
        let d2 = fc.listen.no_study[2].mean;
        let d30 = fc.listen.no_study[30].mean;
        let rec30 = fc.listen.recommended[30].mean;

        assert!((d0 - d2).abs() < 0.08, "Short-term no-study should be flat");
        assert!(
            d30 < d0 - 0.12,
            "30-day no-study ({d30}) should decline below day 0 ({d0})"
        );
        assert!(
            rec30 > d30 + 0.25,
            "Studying 20m/day ({rec30}) should outperform no-study ({d30})"
        );
    }

    #[test]
    fn diminishing_returns_when_overstudying_120_min_per_day() {
        let items = make_curriculum(150);
        let now = 1_700_000_000;
        let states = HashMap::new();
        let params = UserEngineParams {
            daily_goal_minutes: 20,
            updated_ts: now,
            ..Default::default()
        };
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();

        let fc20 = simulate_forecast(
            &items,
            &states,
            &[],
            &params,
            30,
            20,
            today,
            now,
            None,
            None,
        );
        let fc60 = simulate_forecast(
            &items,
            &states,
            &[],
            &params,
            30,
            60,
            today,
            now,
            None,
            None,
        );
        let fc120 = simulate_forecast(
            &items,
            &states,
            &[],
            &params,
            30,
            120,
            today,
            now,
            None,
            None,
        );

        let g20 = fc20.listen.custom[30].mean - fc20.listen.custom[0].mean;
        let g60 = fc60.listen.custom[30].mean - fc60.listen.custom[0].mean;
        let g120 = fc120.listen.custom[30].mean - fc120.listen.custom[0].mean;

        let rate20 = g20 / 20.0;
        let rate120 = g120 / 120.0;
        assert!(
            g120 > g60 && g60 > g20,
            "More daily study must yield monotonically higher proficiency (20m={g20}, 60m={g60}, 120m={g120})"
        );
        assert!(
            rate120 < rate20 * 0.78,
            "120m/day per-min efficiency ({rate120}) should show smooth diminishing returns vs 20m/day ({rate20})"
        );
    }

    #[test]
    fn confidence_band_narrows_with_calibration_and_smaller_sigma() {
        let items = make_curriculum(20);
        let now = 1_700_000_000;
        let states = HashMap::new();
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();

        let wide_params = UserEngineParams {
            listen_sigma: 1.2,
            calibration_rmse: None,
            ..Default::default()
        };
        let narrow_params = UserEngineParams {
            listen_sigma: 0.25,
            calibration_rmse: Some(0.18),
            ..Default::default()
        };

        let fc_wide = simulate_forecast(
            &items,
            &states,
            &[],
            &wide_params,
            30,
            20,
            today,
            now,
            None,
            None,
        );
        let fc_narrow = simulate_forecast(
            &items,
            &states,
            &[],
            &narrow_params,
            30,
            20,
            today,
            now,
            None,
            None,
        );

        let w_wide = fc_wide.listen.recommended[30].p90 - fc_wide.listen.recommended[30].p10;
        let w_narrow = fc_narrow.listen.recommended[30].p90 - fc_narrow.listen.recommended[30].p10;
        assert!(
            w_narrow < w_wide,
            "Narrower sigma & calibrated params should shrink CI width ({w_narrow} < {w_wide})"
        );
    }

    #[test]
    fn silent_and_quiet_modes_have_no_day1_cliff() {
        let items = make_curriculum(30);
        let now = 1_700_000_000;
        let mut states = HashMap::new();
        for i in 0..27 {
            let id = format!("A1-{i}");
            for ch in [SkillChannel::Listen, SkillChannel::Speak] {
                states.insert(
                    (id.clone(), ch),
                    ItemMemoryState {
                        item_id: id.clone(),
                        channel: ch,
                        stability: 20.0,
                        difficulty: 5.0,
                        reps: 3,
                        lapses: 0,
                        last_review_ts: now,
                        last_review_day: "2026-12-14".to_string(),
                        same_day_reps: 1,
                        last_grade: 3,
                    },
                );
            }
        }
        let params = UserEngineParams {
            listen_theta: -2.0,
            listen_sigma: 0.4,
            speak_theta: -2.0,
            speak_sigma: 0.4,
            silent_mode: true,
            updated_ts: now,
            ..Default::default()
        };
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let fc = simulate_forecast(
            &items,
            &states,
            &[],
            &params,
            14,
            20,
            today,
            now,
            Some(now),
            Some(now),
        );
        assert!(
            fc.listen.recommended[1].mean >= fc.listen.recommended[0].mean - 0.05,
            "Silent mode Day 1 ({}) should not cliff below Day 0 ({})",
            fc.listen.recommended[1].mean,
            fc.listen.recommended[0].mean
        );
        assert!(
            fc.speak.recommended[1].mean >= fc.speak.recommended[0].mean - 0.05,
            "Silent mode Speak Day 1 ({}) should not cliff below Day 0 ({})",
            fc.speak.recommended[1].mean,
            fc.speak.recommended[0].mean
        );
    }
}
