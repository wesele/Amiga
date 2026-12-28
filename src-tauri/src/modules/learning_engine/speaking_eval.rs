use serde::{Deserialize, Serialize};

use crate::modules::database::DatabasePool;
use crate::modules::llm::{self, ChatMessage, LlmClient, LlmProvider};

use super::types::TaskType;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechScoreOutput {
    pub transcript: String,
    pub pronunciation_score: i32,
    pub fluency_score: i32,
    pub relevance_score: i32,
    pub total_score: i32,
    pub normalized_score: f64,
    pub feedback_zh: String,
    pub improved_example_es: String,
    #[serde(default)]
    pub is_text_fallback: bool,
}

#[derive(Debug, Deserialize)]
struct RawSpeechJson {
    #[serde(default)]
    transcript: String,
    #[serde(default = "default_score")]
    pronunciation_score: i32,
    #[serde(default = "default_score")]
    fluency_score: i32,
    #[serde(default = "default_score")]
    relevance_score: i32,
    #[serde(default)]
    feedback_zh: String,
    #[serde(default)]
    improved_example_es: String,
}

fn default_score() -> i32 {
    75
}

fn parse_speech_json(raw: &str, task_type: TaskType) -> Result<SpeechScoreOutput, String> {
    let trimmed = raw.trim();
    let start = trimmed
        .find('{')
        .ok_or_else(|| "语音评分返回格式异常（缺少 JSON）".to_string())?;
    let end = trimmed
        .rfind('}')
        .ok_or_else(|| "语音评分返回格式异常（缺少结束括号）".to_string())?;
    let parsed: RawSpeechJson = serde_json::from_str(&trimmed[start..=end])
        .map_err(|e| format!("语音评分 JSON 解析失败: {e}"))?;

    if parsed.transcript.trim().is_empty() {
        return Err("未识别到有效西班牙语语音，请靠近麦克风重试".to_string());
    }

    let p = parsed.pronunciation_score.clamp(0, 100);
    let f = parsed.fluency_score.clamp(0, 100);
    let r = parsed.relevance_score.clamp(0, 100);

    let total = match task_type {
        TaskType::Shadowing => ((p as f64) * 0.55 + (f as f64) * 0.30 + (r as f64) * 0.15).round(),
        _ => ((p as f64) * 0.30 + (f as f64) * 0.25 + (r as f64) * 0.45).round(),
    } as i32;

    Ok(SpeechScoreOutput {
        transcript: parsed.transcript.trim().to_string(),
        pronunciation_score: p,
        fluency_score: f,
        relevance_score: r,
        total_score: total.clamp(0, 100),
        normalized_score: (total as f64 / 100.0).clamp(0.0, 1.0),
        feedback_zh: if parsed.feedback_zh.trim().is_empty() {
            "发音清晰，继续保持！".to_string()
        } else {
            parsed.feedback_zh.trim().to_string()
        },
        improved_example_es: parsed.improved_example_es.trim().to_string(),
        is_text_fallback: false,
    })
}

fn build_eval_prompts(
    task_type: TaskType,
    target_text_es: &str,
    prompt_zh: &str,
    cefr_level: &str,
) -> (String, String) {
    let sys = "你是西班牙语口语评测专家。请先准确转写学习者的西班牙语录音，再按 CEFR 标准给出 0-100 分评定。严格只输出单个合法 JSON 对象，格式为：{\"transcript\":\"...\",\"pronunciation_score\":85,\"fluency_score\":82,\"relevance_score\":88,\"feedback_zh\":\"简洁中文点评与具体改进建议\",\"improved_example_es\":\"更地道的西语示范句\"}。";
    let usr = match task_type {
        TaskType::Shadowing => format!(
            "任务类型：影子跟读（CEFR {cefr_level}）。\n标准目标句：\"{target_text_es}\"\n中文参考：{prompt_zh}\n请核对录音转写与目标句的发音准确度、重音与连读流畅度。"
        ),
        _ => format!(
            "任务类型：情景口语问答（CEFR {cefr_level}）。\nAI 提问：\"{target_text_es}\"\n情景要求：{prompt_zh}\n请评估学习者回答的切题度、语法准确度与发音流畅度。"
        ),
    };
    (sys.to_string(), usr)
}

async fn call_gemini_audio_eval(
    config: &llm::ModelConfig,
    audio_base64: &str,
    audio_format: &str,
    sys_prompt: &str,
    user_prompt: &str,
) -> Result<String, String> {
    let model = if config.model.contains("live") {
        // Gemini REST generateContent does not serve WebSocket-only live IDs; fallback to active Gemini Flash REST model
        "gemini-3.5-flash-lite"
    } else {
        config.model.as_str()
    };
    let mime_type = match audio_format.trim().to_ascii_lowercase().as_str() {
        "wav" => "audio/wav",
        "mp3" => "audio/mp3",
        "mp4" | "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        _ => "audio/webm",
    };
    let url = format!(
        "{}/v1beta/models/{}:generateContent?key={}",
        config.base_url.trim_end_matches('/'),
        model,
        config.api_key
    );
    let body = serde_json::json!({
        "systemInstruction": { "parts": [{ "text": sys_prompt }] },
        "contents": [{
            "role": "user",
            "parts": [
                { "text": user_prompt },
                { "inline_data": { "mime_type": mime_type, "data": audio_base64 } }
            ]
        }],
        "generationConfig": { "temperature": 0.2, "maxOutputTokens": 1024 }
    });

    let client = reqwest::Client::new();
    let resp = client
        .post(&url)
        .timeout(std::time::Duration::from_secs(60))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Gemini 语音评分网络请求失败: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Gemini 语音评分失败 ({status}): {}",
            &text[..text.len().min(240)]
        ));
    }

    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Gemini 语音评分响应解析失败: {e}"))?;
    json.pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "Gemini 语音评分返回空内容".to_string())
}

pub async fn evaluate_spoken_audio(
    db: &DatabasePool,
    llm: &LlmClient,
    audio_base64: &str,
    audio_format: &str,
    task_type: TaskType,
    target_text_es: &str,
    prompt_zh: &str,
    cefr_level: &str,
) -> Result<SpeechScoreOutput, String> {
    if audio_base64.trim().is_empty() {
        return Err("未收到录音数据，请重新录音".to_string());
    }
    let (sys, usr) = build_eval_prompts(task_type, target_text_es, prompt_zh, cefr_level);
    let mm_cfg = llm::get_multimodal_config(db)?;
    let mm = mm_cfg.active()?;

    let raw = if mm.provider == LlmProvider::Gemini
        && mm.base_url.contains("generativelanguage.googleapis.com")
    {
        call_gemini_audio_eval(mm, audio_base64, audio_format, &sys, &usr).await?
    } else {
        llm.score_speaking_audio(mm, audio_base64, audio_format, &sys, &usr)
            .await?
    };

    parse_speech_json(&raw, task_type)
}

pub async fn evaluate_spoken_text_fallback(
    db: &DatabasePool,
    llm: &LlmClient,
    transcript: &str,
    task_type: TaskType,
    target_text_es: &str,
    prompt_zh: &str,
    cefr_level: &str,
) -> Result<SpeechScoreOutput, String> {
    let cleaned = transcript.trim();
    if cleaned.is_empty() {
        return Err("请输入西班牙语回答内容".to_string());
    }
    let sys = "你是西班牙语文本表达与交际评测专家。当前学习者使用文本回退模式作答（无语音录音）。请不要臆测发音或语音流畅度；仅严格评估其西语文本的语法准确度、用词地道度与情景切题度，给出 0-100 分的 relevance_score。严格只输出单个合法 JSON 对象：{\"transcript\":\"学习者原句\",\"pronunciation_score\":0,\"fluency_score\":0,\"relevance_score\":85,\"feedback_zh\":\"简洁中文点评（聚焦语法、用词与切题度，无需提及无录音）\",\"improved_example_es\":\"更地道的西语示范句\"}。";
    let (_, usr) = build_eval_prompts(task_type, target_text_es, prompt_zh, cefr_level);
    let messages = vec![
        ChatMessage {
            role: "system".to_string(),
            content: sys.to_string(),
        },
        ChatMessage {
            role: "user".to_string(),
            content: format!("{usr}\n学习者文本作答（仅文本评估）：\"{cleaned}\""),
        },
    ];
    let raw = llm.chat_with_limits(db, messages, 700, 20).await?;
    let mut out = parse_speech_json(&raw, task_type)?;
    if out.transcript.is_empty() {
        out.transcript = cleaned.to_string();
    }
    out.is_text_fallback = true;
    out.pronunciation_score = 0;
    out.fluency_score = 0;
    // Total score reflects text relevance/grammar only (no fabricated audio scores)
    out.total_score = out.relevance_score.clamp(0, 100);
    out.normalized_score = (out.total_score as f64 / 100.0).clamp(0.0, 1.0);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_speech_json_computes_weighted_total_and_validates_transcript() {
        let raw = r#"```json
{"transcript":"Quisiera un café con leche.","pronunciation_score":84,"fluency_score":80,"relevance_score":92,"feedback_zh":"发音自然，语调流畅","improved_example_es":"Quisiera un café con leche, por favor."}
```"#;
        let shadow = parse_speech_json(raw, TaskType::Shadowing).unwrap();
        assert_eq!(shadow.transcript, "Quisiera un café con leche.");
        assert_eq!(shadow.total_score, 84);
        assert!((shadow.normalized_score - 0.84).abs() < 1e-6);

        let qa = parse_speech_json(raw, TaskType::SituationalQa).unwrap();
        assert_eq!(qa.total_score, 87);

        let empty_tx =
            r#"{"transcript":"   ","pronunciation_score":0,"fluency_score":0,"relevance_score":0}"#;
        assert!(parse_speech_json(empty_tx, TaskType::Shadowing).is_err());
    }
}
