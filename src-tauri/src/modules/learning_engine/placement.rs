use std::collections::HashMap;

use super::ability::{irt_success_prob, theta_to_continuous, update_irt_theta};
use super::types::{
    CefrLevel, EngineItem, ItemMemoryState, SkillChannel, TaskBankEntry, TaskType, UserEngineParams,
};

#[derive(Debug, Clone)]
pub struct PlacementSession {
    pub listen_theta: f64,
    pub listen_sigma: f64,
    pub speak_theta: f64,
    pub speak_sigma: f64,
    pub asked_task_ids: Vec<String>,
    pub asked_task_types: Vec<TaskType>,
    pub step_count: usize,
    pub max_steps: usize,
}

impl PlacementSession {
    /// Initialize adaptive placement from user's self-assessed CEFR prior.
    pub fn from_self_assessment(self_assessed: CefrLevel) -> Self {
        let prior_theta = self_assessed.default_theta();
        Self {
            listen_theta: prior_theta,
            listen_sigma: 1.0,
            speak_theta: prior_theta - 0.2,
            speak_sigma: 1.0,
            asked_task_ids: Vec::new(),
            asked_task_types: Vec::new(),
            step_count: 0,
            max_steps: 10,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.is_finished_for(false)
    }

    pub fn is_finished_for(&self, quiet_mode: bool) -> bool {
        if self.step_count >= self.max_steps {
            return true;
        }
        if quiet_mode {
            self.listen_sigma <= 0.35 && self.step_count >= 6
        } else {
            self.listen_sigma <= 0.35 && self.speak_sigma <= 0.35 && self.step_count >= 6
        }
    }

    /// Pick the next placement item with maximum Fisher information p*(1-p)
    /// for whichever channel currently has higher uncertainty.
    pub fn select_next_task<'a>(&self, bank: &'a [TaskBankEntry]) -> Option<&'a TaskBankEntry> {
        self.select_next_task_filtered(bank, false)
    }

    pub fn select_next_task_filtered<'a>(
        &self,
        bank: &'a [TaskBankEntry],
        quiet_mode: bool,
    ) -> Option<&'a TaskBankEntry> {
        if self.is_finished_for(quiet_mode) {
            return None;
        }
        let target_channel = if quiet_mode {
            SkillChannel::Listen
        } else if self.speak_sigma > self.listen_sigma {
            SkillChannel::Speak
        } else {
            SkillChannel::Listen
        };
        let theta = match target_channel {
            SkillChannel::Listen => self.listen_theta,
            SkillChannel::Speak => self.speak_theta,
        };

        let variety_weight = |tt: TaskType| -> f64 {
            let count = self.asked_task_types.iter().filter(|&&t| t == tt).count();
            let last_one = self.asked_task_types.last() == Some(&tt);
            let last_two = self.asked_task_types.len() >= 2
                && self.asked_task_types[self.asked_task_types.len() - 2..]
                    .iter()
                    .all(|&t| t == tt);
            if count == 0 {
                1.35
            } else if last_two {
                0.25
            } else if last_one {
                0.65
            } else {
                1.0
            }
        };

        bank.iter()
            .filter(|e| {
                e.channel == target_channel
                    && e.task_type != TaskType::Flashcard
                    && (!quiet_mode || !e.task_type.requires_microphone())
                    && !self.asked_task_ids.contains(&e.id)
            })
            .max_by(|a, b| {
                let pa = irt_success_prob(theta, a.difficulty_b);
                let pb = irt_success_prob(theta, b.difficulty_b);
                let info_a = pa * (1.0 - pa) * variety_weight(a.task_type);
                let info_b = pb * (1.0 - pb) * variety_weight(b.task_type);
                info_a
                    .partial_cmp(&info_b)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .or_else(|| {
                bank.iter().find(|e| {
                    e.task_type != TaskType::Flashcard
                        && (!quiet_mode || !e.task_type.requires_microphone())
                        && !self.asked_task_ids.contains(&e.id)
                })
            })
    }

    pub fn record_answer(
        &mut self,
        task_id: &str,
        channel: SkillChannel,
        difficulty_b: f64,
        score: f64,
    ) {
        let inferred_type = match channel {
            SkillChannel::Listen => TaskType::ListeningComp,
            SkillChannel::Speak => TaskType::SituationalQa,
        };
        self.record_answer_with_type(task_id, inferred_type, channel, difficulty_b, score);
    }

    pub fn record_answer_with_type(
        &mut self,
        task_id: &str,
        task_type: TaskType,
        channel: SkillChannel,
        difficulty_b: f64,
        score: f64,
    ) {
        self.asked_task_ids.push(task_id.to_string());
        self.asked_task_types.push(task_type);
        self.step_count += 1;
        match channel {
            SkillChannel::Listen => {
                let (nt, ns) = update_irt_theta(
                    self.listen_theta,
                    self.listen_sigma,
                    difficulty_b,
                    score,
                    1.0,
                );
                self.listen_theta = nt;
                self.listen_sigma = ns;
            }
            SkillChannel::Speak => {
                let (nt, ns) =
                    update_irt_theta(self.speak_theta, self.speak_sigma, difficulty_b, score, 1.0);
                self.speak_theta = nt;
                self.speak_sigma = ns;
            }
        }
    }

    /// Apply final placement results to UserEngineParams and seed initial FSRS item states
    /// for levels safely below the placed level (with moderate initial stability so
    /// unreviewed items stay verifiable by early probes).
    pub fn finalize(
        &self,
        params: &mut UserEngineParams,
        items: &[EngineItem],
        now_ts: i64,
        local_day: &str,
    ) -> HashMap<(String, SkillChannel), ItemMemoryState> {
        params.listen_theta = self.listen_theta;
        params.listen_sigma = self.listen_sigma.max(0.30);
        params.speak_theta = self.speak_theta;
        params.speak_sigma = self.speak_sigma.max(0.30);
        params.placement_completed = true;
        params.updated_ts = now_ts;

        let listen_lvl = theta_to_continuous(self.listen_theta);
        let speak_lvl = theta_to_continuous(self.speak_theta);

        let mut seeded = HashMap::new();
        for item in items {
            let item_lvl = item.cefr_level.index() as f64;
            for (ch, user_lvl) in [
                (SkillChannel::Listen, listen_lvl),
                (SkillChannel::Speak, speak_lvl),
            ] {
                if item_lvl + 0.5 <= user_lvl {
                    // Well below placed level: seed moderate long-term stability
                    // so prerequisite tiers don't mass-expire simultaneously after 48h.
                    let gap = (user_lvl - item_lvl).clamp(0.5, 3.0);
                    let stability = (24.0 * gap).clamp(14.0, 90.0);
                    seeded.insert(
                        (item.id.clone(), ch),
                        ItemMemoryState {
                            item_id: item.id.clone(),
                            channel: ch,
                            stability,
                            difficulty: 4.0,
                            reps: 3,
                            lapses: 0,
                            last_review_ts: now_ts,
                            last_review_day: local_day.to_string(),
                            same_day_reps: 0,
                            last_grade: 3,
                        },
                    );
                }
            }
        }
        seeded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_placement_converges_toward_true_theta() {
        let mut bank = Vec::new();
        for (idx, lvl) in [
            CefrLevel::A1,
            CefrLevel::A2,
            CefrLevel::B1,
            CefrLevel::B2,
            CefrLevel::C1,
        ]
        .iter()
        .enumerate()
        {
            for ch in [SkillChannel::Listen, SkillChannel::Speak] {
                for j in 0..3 {
                    bank.push(TaskBankEntry {
                        id: format!("p-{}-{}-{j}", lvl.as_str(), ch.as_str()),
                        target_lang: "es".to_string(),
                        task_type: super::super::types::TaskType::ListeningComp,
                        channel: ch,
                        cefr_level: *lvl,
                        difficulty_b: (idx as f64) - 2.5 + (j as f64) * 0.3,
                        est_duration_sec: 30,
                        target_item_ids: vec![],
                        source: "placement".to_string(),
                    });
                }
            }
        }

        // True user is B1 (theta = -0.8), self-assessed A1 (-2.5)
        let true_listen = -0.8;
        let true_speak = -1.1;
        let mut session = PlacementSession::from_self_assessment(CefrLevel::A1);

        while let Some(task) = session.select_next_task(&bank).cloned() {
            let t_true = match task.channel {
                SkillChannel::Listen => true_listen,
                SkillChannel::Speak => true_speak,
            };
            let score = if t_true >= task.difficulty_b {
                1.0
            } else {
                0.0
            };
            session.record_answer(&task.id, task.channel, task.difficulty_b, score);
        }

        assert!(
            session.listen_theta > -1.7,
            "Should climb from -2.5 toward -0.8, got {}",
            session.listen_theta
        );
        assert!(session.listen_sigma < 1.0);
    }

    #[test]
    fn quiet_placement_converges_without_speaking_and_balances_task_types() {
        let mut session = PlacementSession::from_self_assessment(CefrLevel::A1);
        session.step_count = 6;
        session.listen_sigma = 0.32;
        assert!(session.is_finished_for(true));
        assert!(!session.is_finished_for(false));

        let mut bank = Vec::new();
        for i in 0..4 {
            bank.push(TaskBankEntry {
                id: format!("listen-{i}"),
                target_lang: "es".to_string(),
                task_type: TaskType::ListeningComp,
                channel: SkillChannel::Listen,
                cefr_level: CefrLevel::A1,
                difficulty_b: -2.0,
                est_duration_sec: 30,
                target_item_ids: vec![],
                source: "builtin".to_string(),
            });
            bank.push(TaskBankEntry {
                id: format!("dict-{i}"),
                target_lang: "es".to_string(),
                task_type: TaskType::Dictation,
                channel: SkillChannel::Listen,
                cefr_level: CefrLevel::A1,
                difficulty_b: -2.0,
                est_duration_sec: 30,
                target_item_ids: vec![],
                source: "builtin".to_string(),
            });
        }
        let mut s2 = PlacementSession::from_self_assessment(CefrLevel::A1);
        let first = s2.select_next_task_filtered(&bank, true).unwrap().clone();
        s2.record_answer_with_type(
            &first.id,
            first.task_type,
            first.channel,
            first.difficulty_b,
            0.8,
        );
        let second = s2.select_next_task_filtered(&bank, true).unwrap().clone();
        assert_ne!(
            first.task_type, second.task_type,
            "Placement should diversify task types within a channel"
        );
    }
}
