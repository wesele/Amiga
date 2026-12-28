use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const SECONDS_PER_DAY: f64 = 86_400.0;
pub const CEFR_ORDER: [CefrLevel; 6] = [
    CefrLevel::A1,
    CefrLevel::A2,
    CefrLevel::B1,
    CefrLevel::B2,
    CefrLevel::C1,
    CefrLevel::C2,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CefrLevel {
    A1 = 0,
    A2 = 1,
    B1 = 2,
    B2 = 3,
    C1 = 4,
    C2 = 5,
}

impl CefrLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            CefrLevel::A1 => "A1",
            CefrLevel::A2 => "A2",
            CefrLevel::B1 => "B1",
            CefrLevel::B2 => "B2",
            CefrLevel::C1 => "C1",
            CefrLevel::C2 => "C2",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_uppercase().as_str() {
            "A1" | "A0" => Ok(CefrLevel::A1),
            "A2" => Ok(CefrLevel::A2),
            "B1" => Ok(CefrLevel::B1),
            "B2" => Ok(CefrLevel::B2),
            "C1" => Ok(CefrLevel::C1),
            "C2" => Ok(CefrLevel::C2),
            other => Err(format!("Unknown CEFR level: {other}")),
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// Map CEFR tier to midpoint IRT theta [-2.5, +2.5].
    /// A1 -> -2.5, A2 -> -1.5, B1 -> -0.5, B2 -> +0.5, C1 -> +1.5, C2 -> +2.5.
    pub fn default_theta(self) -> f64 {
        (self.index() as f64) - 2.5
    }

    pub fn from_continuous(val: f64) -> CefrDisplay {
        let clamped = val.clamp(0.0, 6.0);
        if clamped >= 6.0 {
            return CefrDisplay {
                cefr: CefrLevel::C2,
                progress_pct: 100,
            };
        }
        let idx = (clamped.floor() as usize).min(5);
        let frac = (clamped - idx as f64).clamp(0.0, 0.9999);
        let pct = (frac * 100.0).round().min(99.0) as u32;
        CefrDisplay {
            cefr: CEFR_ORDER[idx],
            progress_pct: pct,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CefrDisplay {
    pub cefr: CefrLevel,
    pub progress_pct: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillChannel {
    Listen,
    Speak,
}

impl SkillChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            SkillChannel::Listen => "listen",
            SkillChannel::Speak => "speak",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "listen" => Ok(SkillChannel::Listen),
            "speak" => Ok(SkillChannel::Speak),
            other => Err(format!("Unknown skill channel: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Vocab,
    Grammar,
    Phonetic,
    Function,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Vocab => "vocab",
            ItemKind::Grammar => "grammar",
            ItemKind::Phonetic => "phonetic",
            ItemKind::Function => "function",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "vocab" => Ok(ItemKind::Vocab),
            "grammar" => Ok(ItemKind::Grammar),
            "phonetic" => Ok(ItemKind::Phonetic),
            "function" => Ok(ItemKind::Function),
            other => Err(format!("Unknown item kind: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskType {
    Flashcard,
    ListeningComp,
    Dictation,
    Shadowing,
    SituationalQa,
}

impl TaskType {
    pub const ALL: [TaskType; 5] = [
        TaskType::Flashcard,
        TaskType::ListeningComp,
        TaskType::Dictation,
        TaskType::Shadowing,
        TaskType::SituationalQa,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskType::Flashcard => "flashcard",
            TaskType::ListeningComp => "listening_comp",
            TaskType::Dictation => "dictation",
            TaskType::Shadowing => "shadowing",
            TaskType::SituationalQa => "situational_qa",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "flashcard" => Ok(TaskType::Flashcard),
            "listening_comp" => Ok(TaskType::ListeningComp),
            "dictation" => Ok(TaskType::Dictation),
            "shadowing" => Ok(TaskType::Shadowing),
            "situational_qa" => Ok(TaskType::SituationalQa),
            other => Err(format!("Unknown task type: {other}")),
        }
    }

    pub fn default_channel(self) -> SkillChannel {
        match self {
            TaskType::Flashcard | TaskType::ListeningComp | TaskType::Dictation => {
                SkillChannel::Listen
            }
            TaskType::Shadowing | TaskType::SituationalQa => SkillChannel::Speak,
        }
    }

    pub fn requires_audio_playback(self) -> bool {
        matches!(
            self,
            TaskType::Flashcard
                | TaskType::ListeningComp
                | TaskType::Dictation
                | TaskType::Shadowing
                | TaskType::SituationalQa
        )
    }

    pub fn requires_microphone(self) -> bool {
        matches!(self, TaskType::Shadowing | TaskType::SituationalQa)
    }

    pub fn default_duration_sec(self) -> u32 {
        match self {
            TaskType::Flashcard => 30,
            TaskType::ListeningComp => 60,
            TaskType::Dictation => 50,
            TaskType::Shadowing => 45,
            TaskType::SituationalQa => 75,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineItem {
    pub id: String,
    pub target_lang: String,
    pub kind: ItemKind,
    pub cefr_level: CefrLevel,
    pub key_text: String,
    pub display_text: String,
    pub translation_zh: String,
    pub weight: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemMemoryState {
    pub item_id: String,
    pub channel: SkillChannel,
    pub stability: f64,
    pub difficulty: f64,
    pub reps: u32,
    pub lapses: u32,
    pub last_review_ts: i64,
    pub last_review_day: String,
    pub same_day_reps: u32,
    pub last_grade: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserEngineParams {
    pub user_id: String,
    pub target_lang: String,
    pub listen_theta: f64,
    pub listen_sigma: f64,
    pub speak_theta: f64,
    pub speak_sigma: f64,
    pub stability_scale: f64,
    pub decay_scale: f64,
    pub daily_goal_minutes: u32,
    pub placement_completed: bool,
    pub quiet_mode: bool,
    pub silent_mode: bool,
    pub task_skip_penalty: HashMap<String, f64>,
    pub calibration_rmse: Option<f64>,
    pub updated_ts: i64,
}

impl Default for UserEngineParams {
    fn default() -> Self {
        Self {
            user_id: String::new(),
            target_lang: "es".to_string(),
            listen_theta: -2.90,
            listen_sigma: 1.2,
            speak_theta: -2.95,
            speak_sigma: 1.2,
            stability_scale: 1.0,
            decay_scale: 1.0,
            daily_goal_minutes: 20,
            placement_completed: false,
            quiet_mode: false,
            silent_mode: false,
            task_skip_penalty: HashMap::new(),
            calibration_rmse: None,
            updated_ts: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskBankEntry {
    pub id: String,
    pub target_lang: String,
    pub task_type: TaskType,
    pub channel: SkillChannel,
    pub cefr_level: CefrLevel,
    pub difficulty_b: f64,
    pub est_duration_sec: u32,
    pub target_item_ids: Vec<String>,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    Review,
    TaskOutcome,
    Placement,
    Skip,
    SceneChange,
}

impl EventType {
    pub fn as_str(self) -> &'static str {
        match self {
            EventType::Review => "review",
            EventType::TaskOutcome => "task_outcome",
            EventType::Placement => "placement",
            EventType::Skip => "skip",
            EventType::SceneChange => "scene_change",
        }
    }

    pub fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "review" => Ok(EventType::Review),
            "task_outcome" => Ok(EventType::TaskOutcome),
            "placement" => Ok(EventType::Placement),
            "skip" => Ok(EventType::Skip),
            "scene_change" => Ok(EventType::SceneChange),
            other => Err(format!("Unknown event type: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineEvent {
    pub event_uuid: String,
    pub user_id: String,
    pub target_lang: String,
    pub event_ts: i64,
    pub local_date: String,
    pub event_type: EventType,
    pub session_id: Option<String>,
    pub task_type: Option<TaskType>,
    pub channel: Option<SkillChannel>,
    pub item_id: Option<String>,
    pub grade: Option<u8>,
    pub score: Option<f64>,
    pub difficulty_b: Option<f64>,
    pub duration_sec: u32,
    pub is_probe: bool,
    pub predicted_r: Option<f64>,
    pub payload_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillAbility {
    pub continuous_level: f64,
    pub cefr: CefrLevel,
    pub progress_pct: u32,
    pub coverage_level: f64,
    pub irt_level: f64,
    pub uncertainty_sigma: f64,
    pub confidence_low: f64,
    pub confidence_high: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbilitySnapshot {
    pub listen: SkillAbility,
    pub speak: SkillAbility,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailySnapshot {
    pub local_date: String,
    pub listen_level_val: f64,
    pub speak_level_val: f64,
    pub listen_sigma: f64,
    pub speak_sigma: f64,
    pub study_minutes: f64,
    pub effective_gain: f64,
    pub saturation_ratio: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForecastCurvePoint {
    pub day_offset: i32,
    pub local_date: String,
    pub mean: f64,
    pub p10: f64,
    pub p90: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelForecast {
    pub no_study: Vec<ForecastCurvePoint>,
    pub recommended: Vec<ForecastCurvePoint>,
    pub custom: Vec<ForecastCurvePoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForecastResult {
    pub horizon_days: u32,
    pub recommended_minutes: u32,
    pub custom_minutes: u32,
    pub listen: ChannelForecast,
    pub speak: ChannelForecast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaturationLevel {
    Low,
    Optimal,
    Saturated,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaturationStatus {
    pub ratio: f64,
    pub percentage: u32,
    pub level: SaturationLevel,
    pub button_label: String,
    pub realized_gain: f64,
    pub optimal_daily_gain: f64,
    pub remaining_optimal_gain: f64,
    pub due_backlog_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionReason {
    DueRescue,
    WeakChannelCatchup,
    NewFrontier,
    CalibrationProbe,
    SaturatedLightConsolidation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTask {
    pub task_id: String,
    pub task_type: TaskType,
    pub channel: SkillChannel,
    pub cefr_level: CefrLevel,
    pub difficulty_b: f64,
    pub est_duration_sec: u32,
    pub target_item_ids: Vec<String>,
    pub is_probe: bool,
    pub utility_per_min: f64,
    pub expected_success_prob: f64,
    pub reason: SelectionReason,
    pub reason_text: String,
}
