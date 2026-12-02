use crate::gemini::language_name;
use crate::models::{HY_MT3_FILENAME, HY_MT3_REPO, cache_dir, download_url_to_path};
use crate::runners::{LlamaServerConfig, LlamaServerProcess};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const USER_AGENT: &str = "live-subtitles-native/0.1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslatorKind {
    HyMt3,
}

fn is_shard_filename(lower: &str) -> bool {
    // Multi-part GGUFs typically end with `-00001-of-00002.gguf`.
    let Some(stem) = lower.strip_suffix(".gguf") else {
        return false;
    };
    let Some((_prefix, total)) = stem.rsplit_once("-of-") else {
        return false;
    };
    total.len() == 5 && total.chars().all(|c| c.is_ascii_digit())
}

pub fn select_hy_mt3_gguf_filename(rfilenames: &[&str]) -> Option<String> {
    let candidates: Vec<&str> = rfilenames
        .iter()
        .copied()
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            lower.ends_with(".gguf") && !lower.contains("mmproj")
        })
        .collect();

    if candidates.is_empty() {
        return None;
    }

    let single_files: Vec<&str> = candidates
        .iter()
        .copied()
        .filter(|name| !is_shard_filename(&name.to_ascii_lowercase()))
        .collect();
    let pool = if single_files.is_empty() {
        &candidates
    } else {
        &single_files
    };

    for quant in ["q4_k_m", "q5_k_m", "q8_0"] {
        if let Some(found) = pool
            .iter()
            .find(|name| name.to_ascii_lowercase().contains(quant))
        {
            return Some((*found).to_string());
        }
    }

    pool.first().map(|s| (*s).to_string())
}

pub fn build_hy_mt3_prompt(text: &str, target_lang: &str, context_lines: &[String]) -> String {
    let target_name = language_name(target_lang);
    let recent: Vec<&str> = context_lines
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();

    if recent.is_empty() {
        format!(
            "Translate the following text into {target_name}. Note that you should only output the translated result without any additional explanation:\n\n{text}"
        )
    } else {
        let tail_start = recent.len().saturating_sub(3);
        let ctx = recent[tail_start..].join("\n");
        format!(
            "{ctx}\nUsing the information above, translate the following text into {target_name}. Do not translate the preceding context, and do not include any additional explanations:\n{text}"
        )
    }
}

pub fn clean_hy_mt3_output(raw: &str) -> String {
    let collapsed = raw
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut s = collapsed.trim();
    loop {
        let stripped = if (s.starts_with('"') && s.ends_with('"'))
            || (s.starts_with('\'') && s.ends_with('\''))
            || (s.starts_with('「') && s.ends_with('」'))
            || (s.starts_with('“') && s.ends_with('”'))
        {
            let mut chars = s.chars();
            chars.next();
            chars.next_back();
            Some(chars.as_str().trim())
        } else {
            None
        };
        match stripped {
            Some(inner) if !inner.is_empty() && inner != s => s = inner,
            _ => break,
        }
    }
    s.to_string()
}

pub async fn ensure_hy_mt3_model<F>(on_progress: &mut F) -> Result<PathBuf, String>
where
    F: FnMut(Option<u8>, String, Option<u64>) + Send,
{
    let dir = cache_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Failed to create cache dir {}: {e}", dir.display()))?;

    let target = dir.join(HY_MT3_FILENAME);
    if let Ok(meta) = tokio::fs::metadata(&target).await
        && meta.is_file()
        && meta.len() > 0
    {
        return Ok(target);
    }

    on_progress(None, "Resolving Hy-MT3-1.8B GGUF...".to_string(), None);

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_default();
    let api_url = format!("https://huggingface.co/api/models/{HY_MT3_REPO}");
    let resp = client
        .get(&api_url)
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .map_err(|e| format!("Failed to query Hugging Face for {HY_MT3_REPO}: {e}"))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| format!("Failed to read Hugging Face response: {e}"))?;
    if !status.is_success() {
        return Err(format!("Hugging Face lookup failed: HTTP {status}"));
    }

    let payload: Value =
        serde_json::from_str(&body).map_err(|e| format!("Invalid Hugging Face JSON: {e}"))?;
    let sibling_names: Vec<String> = payload
        .get("siblings")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s.get("rfilename").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let refs: Vec<&str> = sibling_names.iter().map(String::as_str).collect();
    let rfilename = select_hy_mt3_gguf_filename(&refs)
        .ok_or_else(|| format!("No suitable .gguf file found in {HY_MT3_REPO}"))?;

    let download_url = format!("https://huggingface.co/{HY_MT3_REPO}/resolve/main/{rfilename}");
    download_url_to_path(&target, &download_url, "Hy-MT3-1.8B", on_progress).await
}

pub struct LocalTranslator {
    kind: TranslatorKind,
    process: LlamaServerProcess,
}

impl LocalTranslator {
    pub async fn start(
        kind: TranslatorKind,
        exe_path: &Path,
        model_path: &Path,
        force_cpu: bool,
    ) -> Result<Self, String> {
        let label = match kind {
            TranslatorKind::HyMt3 => "hy-mt3".to_string(),
        };
        let process = LlamaServerProcess::start(
            exe_path,
            LlamaServerConfig {
                model_path: model_path.to_path_buf(),
                mmproj_path: None,
                ctx_size: 2048,
                parallel: 1,
                jinja: false,
                force_cpu,
                label,
            },
        )
        .await?;
        Ok(Self { kind, process })
    }

    pub fn kind(&self) -> TranslatorKind {
        self.kind
    }

    pub fn is_alive(&self) -> bool {
        self.process.is_alive()
    }

    pub async fn translate(
        &self,
        text: &str,
        _source_lang: Option<&str>,
        target_lang: &str,
        context_lines: &[String],
    ) -> Result<String, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(String::new());
        }

        let prompt = match self.kind {
            TranslatorKind::HyMt3 => build_hy_mt3_prompt(trimmed, target_lang, context_lines),
        };
        let body = json!({
            "messages": [
                { "role": "user", "content": prompt }
            ],
            "temperature": 0.2,
            "top_p": 0.6,
            "top_k": 20,
            "repeat_penalty": 1.05,
            "max_tokens": 256,
            "cache_prompt": true,
            "stream": false
        });
        let body_str = serde_json::to_string(&body).map_err(|e| e.to_string())?;
        let url = format!("{}/v1/chat/completions", self.process.base_url());

        let resp = self
            .process
            .client()
            .post(&url)
            .header("content-type", "application/json")
            .body(body_str)
            .send()
            .await
            .map_err(|e| format!("Hy-MT3 request failed: {e}"))?;

        let status = resp.status();
        let resp_text = resp
            .text()
            .await
            .map_err(|e| format!("Failed to read Hy-MT3 response: {e}"))?;

        if !status.is_success() {
            return Err(format!("Hy-MT3 HTTP {status}: {resp_text}"));
        }

        let payload: Value = serde_json::from_str(&resp_text)
            .map_err(|e| format!("Invalid Hy-MT3 JSON: {e}"))?;
        let raw_content = payload
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("");

        Ok(clean_hy_mt3_output(raw_content))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_preferred_hy_mt3_gguf_quant() {
        assert_eq!(
            select_hy_mt3_gguf_filename(&[
                "README.md",
                "Hy-MT3-1.8B-Q8_0.gguf",
                "Hy-MT3-1.8B-Q5_K_M.gguf",
                "Hy-MT3-1.8B-Q4_K_M.gguf",
                "mmproj-model.gguf",
            ]),
            Some("Hy-MT3-1.8B-Q4_K_M.gguf".to_string())
        );

        assert_eq!(
            select_hy_mt3_gguf_filename(&["Hy-MT3-1.8B-Q8_0.gguf", "Hy-MT3-1.8B-F16.gguf"]),
            Some("Hy-MT3-1.8B-Q8_0.gguf".to_string())
        );

        assert_eq!(
            select_hy_mt3_gguf_filename(&[
                "Hy-MT3-1.8B-F16-00001-of-00002.gguf",
                "Hy-MT3-1.8B-IQ4_XS.gguf",
            ]),
            Some("Hy-MT3-1.8B-IQ4_XS.gguf".to_string())
        );

        assert_eq!(
            select_hy_mt3_gguf_filename(&["mmproj-f16.gguf", "config.json"]),
            None
        );
    }

    #[test]
    fn builds_hy_mt3_prompt_with_and_without_context() {
        let no_ctx = build_hy_mt3_prompt("おはよう", "en", &[]);
        assert!(no_ctx.starts_with("Translate the following text into English."));
        assert!(no_ctx.ends_with("\n\nおはよう"));

        let ctx = vec![
            "こんにちは".to_string(),
            " ".to_string(),
            "元気ですか？".to_string(),
            "はい、元気です。".to_string(),
            "それはよかった！".to_string(),
        ];
        let with_ctx = build_hy_mt3_prompt("今日も頑張ろう", "en", &ctx);
        assert!(!with_ctx.contains("こんにちは"));
        assert!(with_ctx.starts_with("元気ですか？\nはい、元気です。\nそれはよかった！\n"));
        assert!(with_ctx.contains("translate the following text into English"));
        assert!(with_ctx.ends_with("\n今日も頑張ろう"));
    }

    #[test]
    fn cleans_hy_mt3_output_whitespace_and_quotes() {
        assert_eq!(
            clean_hy_mt3_output("  \"Hello\n  world!\"  "),
            "Hello world!"
        );
        assert_eq!(clean_hy_mt3_output("「Good morning」"), "Good morning");
        assert_eq!(clean_hy_mt3_output("Plain text"), "Plain text");
    }
}
