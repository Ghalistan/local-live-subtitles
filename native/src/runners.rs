use crate::models::{cache_dir, download_url_to_path};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const USER_AGENT: &str = "live-subtitles-native/0.1";
const LLAMA_RELEASES_URL: &str =
    "https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=10";
const ONNX_RELEASES_URL: &str =
    "https://api.github.com/repos/microsoft/onnxruntime/releases?per_page=10";
const MANIFEST_FILENAME: &str = "runner.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerId {
    WhisperBuiltin,
    LlamaCpp,
    OnnxRuntime,
}

impl RunnerId {
    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim() {
            "whisper-builtin" => Some(Self::WhisperBuiltin),
            "llama-cpp" => Some(Self::LlamaCpp),
            "onnx-runtime" => Some(Self::OnnxRuntime),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::WhisperBuiltin => "whisper-builtin",
            Self::LlamaCpp => "llama-cpp",
            Self::OnnxRuntime => "onnx-runtime",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WhisperBuiltin => "whisper.cpp (Built-in)",
            Self::LlamaCpp => "llama.cpp (llama-server)",
            Self::OnnxRuntime => "ONNX Runtime",
        }
    }

    pub fn is_bundled(self) -> bool {
        matches!(self, Self::WhisperBuiltin)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerBackend {
    Auto,
    Vulkan,
    Cuda,
    Metal,
    Cpu,
}

impl RunnerBackend {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim).unwrap_or("") {
            "vulkan" => Self::Vulkan,
            "cuda" => Self::Cuda,
            "metal" => Self::Metal,
            "cpu" => Self::Cpu,
            _ => Self::Auto,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::Cuda => "cuda",
            Self::Metal => "metal",
            Self::Cpu => "cpu",
        }
    }

    pub fn supported_for_host(os: &str, arch: &str) -> &'static [RunnerBackend] {
        match (os, arch) {
            ("macos", _) => &[Self::Auto, Self::Metal],
            ("linux", "x86_64") | ("windows", "x86_64") => {
                &[Self::Auto, Self::Vulkan, Self::Cuda, Self::Cpu]
            }
            ("linux", "aarch64") => &[Self::Auto, Self::Vulkan, Self::Cpu],
            _ => &[Self::Auto, Self::Cpu],
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunnerStatus {
    pub id: String,
    pub label: String,
    pub roles: Vec<String>,
    pub bundled: bool,
    pub installed: bool,
    pub managed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_backend: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    pub supported_backends: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct RunnerManifest {
    #[serde(default)]
    version: Option<String>,
    backend: String,
    asset_name: String,
}

struct ResolvedLlama {
    path: PathBuf,
    managed: bool,
    active_backend: Option<String>,
    version: Option<String>,
    install_dir: Option<PathBuf>,
    is_cpu: bool,
}

fn llama_install_dir() -> PathBuf {
    cache_dir().join("runners").join("llama-cpp")
}

fn legacy_llama_install_dir() -> PathBuf {
    cache_dir().join("llama-server")
}

fn llama_binary_name() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

fn find_llama_binary_recursive(dir: &Path) -> Option<PathBuf> {
    let target = llama_binary_name();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(path);
            } else if path.file_name().and_then(|n| n.to_str()) == Some(target) {
                return Some(path);
            }
        }
    }
    None
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(unix)]
fn ensure_executable_permissions_recursive(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(path);
            } else if let Ok(meta) = entry.metadata() {
                let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if fname.starts_with("llama-")
                    || fname.starts_with("libonnxruntime")
                    || fname.contains(".so")
                    || fname.ends_with(".dylib")
                {
                    let mut perms = meta.permissions();
                    perms.set_mode(perms.mode() | 0o755);
                    let _ = std::fs::set_permissions(&path, perms);
                }
            }
        }
    }
}

#[cfg(not(unix))]
fn ensure_executable_permissions_recursive(_dir: &Path) {}

fn infer_backend_from_asset(asset_name: &str) -> &'static str {
    let lower = asset_name.to_ascii_lowercase();
    if lower.contains("cuda") {
        "cuda"
    } else if lower.contains("vulkan") {
        "vulkan"
    } else if lower.contains("macos") {
        "metal"
    } else {
        "cpu"
    }
}

fn read_manifest(dir: &Path) -> Option<RunnerManifest> {
    let raw = std::fs::read_to_string(dir.join(MANIFEST_FILENAME)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn resolve_llama_server_binary() -> Option<ResolvedLlama> {
    if let Ok(env_path) = std::env::var("LIVE_SUBTITLES_LLAMA_SERVER") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.is_file() {
                return Some(ResolvedLlama {
                    path,
                    managed: false,
                    active_backend: Some("custom".to_string()),
                    version: None,
                    install_dir: None,
                    is_cpu: false,
                });
            }
        }
    }

    for dir in [llama_install_dir(), legacy_llama_install_dir()] {
        if dir.is_dir()
            && let Some(path) = find_llama_binary_recursive(&dir)
        {
            let manifest = read_manifest(&dir);
            let active_backend = manifest.as_ref().map(|m| m.backend.clone());
            let version = manifest.as_ref().and_then(|m| m.version.clone());
            let is_cpu = manifest
                .as_ref()
                .map(|m| m.backend == "cpu")
                .unwrap_or(false);
            return Some(ResolvedLlama {
                path,
                managed: true,
                active_backend,
                version,
                install_dir: Some(dir),
                is_cpu,
            });
        }
    }

    if let Some(path) = find_in_path(llama_binary_name()) {
        return Some(ResolvedLlama {
            path,
            managed: false,
            active_backend: Some("path".to_string()),
            version: None,
            install_dir: None,
            is_cpu: false,
        });
    }

    None
}

pub fn has_llama_server_binary() -> bool {
    resolve_llama_server_binary().is_some()
}

pub fn installed_llama_is_cpu() -> bool {
    resolve_llama_server_binary().is_some_and(|r| r.is_cpu)
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let mut total: u64 = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(path);
            } else if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn onnx_install_dir() -> PathBuf {
    cache_dir().join("runners").join("onnx-runtime")
}

fn find_onnx_library_recursive(dir: &Path) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    let mut fallback: Option<PathBuf> = None;
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(path);
                continue;
            }
            let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if cfg!(windows) {
                if fname.eq_ignore_ascii_case("onnxruntime.dll") {
                    return Some(path);
                }
            } else if cfg!(target_os = "macos") {
                if fname == "libonnxruntime.dylib" {
                    return Some(path);
                }
                if fallback.is_none()
                    && fname.starts_with("libonnxruntime.")
                    && fname.ends_with(".dylib")
                {
                    fallback = Some(path);
                }
            } else {
                if fname == "libonnxruntime.so" {
                    return Some(path);
                }
                if fallback.is_none() && fname.starts_with("libonnxruntime.so.") {
                    fallback = Some(path);
                }
            }
        }
    }
    fallback
}

struct ResolvedOnnx {
    path: PathBuf,
    managed: bool,
    active_backend: Option<String>,
    version: Option<String>,
    install_dir: Option<PathBuf>,
}

fn resolve_onnx_library() -> Option<ResolvedOnnx> {
    if let Ok(env_path) = std::env::var("ORT_DYLIB_PATH") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.is_file() {
                return Some(ResolvedOnnx {
                    path,
                    managed: false,
                    active_backend: Some("custom".to_string()),
                    version: None,
                    install_dir: None,
                });
            }
        }
    }

    let dir = onnx_install_dir();
    if dir.is_dir()
        && let Some(path) = find_onnx_library_recursive(&dir)
    {
        let manifest = read_manifest(&dir);
        let active_backend = manifest
            .as_ref()
            .map(|m| m.backend.clone())
            .or_else(|| Some("cpu".to_string()));
        let version = manifest.as_ref().and_then(|m| m.version.clone());
        return Some(ResolvedOnnx {
            path,
            managed: true,
            active_backend,
            version,
            install_dir: Some(dir),
        });
    }

    None
}

pub async fn list_runner_statuses() -> Vec<RunnerStatus> {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let gpu_backend = if cfg!(target_os = "macos") {
        "metal"
    } else {
        "vulkan"
    };

    let (llama_status, onnx_status) = tokio::task::spawn_blocking(move || {
        let llama_resolved = resolve_llama_server_binary();
        let llama_backends = RunnerBackend::supported_for_host(os, arch)
            .iter()
            .map(|b| b.id().to_string())
            .collect();
        let (llama_installed, llama_managed, llama_backend, llama_version, llama_bytes) =
            match llama_resolved {
                Some(info) => {
                    let bytes = info.install_dir.as_deref().map(dir_size_bytes);
                    (
                        true,
                        info.managed,
                        info.active_backend,
                        info.version,
                        bytes,
                    )
                }
                None => (false, false, None, None, None),
            };
        let llama = RunnerStatus {
            id: RunnerId::LlamaCpp.id().to_string(),
            label: RunnerId::LlamaCpp.label().to_string(),
            roles: vec!["asr".to_string(), "translator".to_string()],
            bundled: false,
            installed: llama_installed,
            managed: llama_managed,
            active_backend: llama_backend,
            version: llama_version,
            bytes: llama_bytes,
            supported_backends: llama_backends,
        };

        let onnx_resolved = resolve_onnx_library();
        let (onnx_installed, onnx_managed, onnx_backend, onnx_version, onnx_bytes) =
            match onnx_resolved {
                Some(info) => {
                    let bytes = info.install_dir.as_deref().map(dir_size_bytes);
                    (
                        true,
                        info.managed,
                        info.active_backend,
                        info.version,
                        bytes,
                    )
                }
                None => (false, false, None, None, None),
            };
        let onnx = RunnerStatus {
            id: RunnerId::OnnxRuntime.id().to_string(),
            label: RunnerId::OnnxRuntime.label().to_string(),
            roles: vec!["diarizer".to_string()],
            bundled: false,
            installed: onnx_installed,
            managed: onnx_managed,
            active_backend: onnx_backend,
            version: onnx_version,
            bytes: onnx_bytes,
            supported_backends: vec!["auto".to_string(), "cpu".to_string()],
        };
        (llama, onnx)
    })
    .await
    .unwrap_or_else(|_| {
        (
            RunnerStatus {
                id: RunnerId::LlamaCpp.id().to_string(),
                label: RunnerId::LlamaCpp.label().to_string(),
                roles: vec!["asr".to_string(), "translator".to_string()],
                bundled: false,
                installed: false,
                managed: false,
                active_backend: None,
                version: None,
                bytes: None,
                supported_backends: RunnerBackend::supported_for_host(os, arch)
                    .iter()
                    .map(|b| b.id().to_string())
                    .collect(),
            },
            RunnerStatus {
                id: RunnerId::OnnxRuntime.id().to_string(),
                label: RunnerId::OnnxRuntime.label().to_string(),
                roles: vec!["diarizer".to_string()],
                bundled: false,
                installed: false,
                managed: false,
                active_backend: None,
                version: None,
                bytes: None,
                supported_backends: vec!["auto".to_string(), "cpu".to_string()],
            },
        )
    });

    vec![
        RunnerStatus {
            id: RunnerId::WhisperBuiltin.id().to_string(),
            label: RunnerId::WhisperBuiltin.label().to_string(),
            roles: vec!["asr".to_string()],
            bundled: true,
            installed: true,
            managed: false,
            active_backend: Some(gpu_backend.to_string()),
            version: None,
            bytes: None,
            supported_backends: vec![gpu_backend.to_string()],
        },
        llama_status,
        onnx_status,
    ]
}

fn is_supported_archive_name(lower: &str) -> bool {
    lower.ends_with(".tar.gz")
        || lower.ends_with(".tgz")
        || lower.ends_with(".tar.xz")
        || lower.ends_with(".zip")
}

pub fn select_llama_release_asset<'a>(
    assets: &'a [(String, String)],
    os: &str,
    arch: &str,
    backend: RunnerBackend,
) -> Option<&'a (String, String)> {
    let find_matching = |needles: &[&str], excludes: &[&str]| -> Option<&'a (String, String)> {
        assets.iter().find(|(name, _url)| {
            let lower = name.to_ascii_lowercase();
            is_supported_archive_name(&lower)
                && needles.iter().all(|needle| lower.contains(needle))
                && excludes.iter().all(|ex| !lower.contains(ex))
        })
    };

    const NON_VULKAN: &[&str] = &["cuda", "rocm", "sycl", "opencl", "cudart"];
    const NON_CUDA: &[&str] = &["cudart", "vulkan", "rocm", "sycl", "opencl"];
    const CPU_EXCLUDES: &[&str] = &[
        "vulkan", "cuda", "rocm", "sycl", "opencl", "kompute", "rpc", "cudart",
    ];

    match backend {
        RunnerBackend::Auto => match (os, arch) {
            ("linux", "x86_64") => find_matching(&["ubuntu", "vulkan", "x64"], NON_VULKAN)
                .or_else(|| find_matching(&["linux", "vulkan", "x64"], NON_VULKAN))
                .or_else(|| find_matching(&["ubuntu", "x64"], CPU_EXCLUDES)),
            ("linux", "aarch64") => find_matching(&["ubuntu", "vulkan", "arm64"], NON_VULKAN)
                .or_else(|| find_matching(&["ubuntu", "arm64"], CPU_EXCLUDES)),
            ("macos", "aarch64") => find_matching(&["macos", "arm64"], &[]),
            ("macos", "x86_64") => find_matching(&["macos", "x64"], &[]),
            ("windows", "x86_64") => find_matching(&["win", "vulkan", "x64"], NON_VULKAN)
                .or_else(|| find_matching(&["win", "cpu", "x64"], NON_VULKAN)),
            _ => None,
        },
        RunnerBackend::Vulkan => match (os, arch) {
            ("linux", "x86_64") => find_matching(&["ubuntu", "vulkan", "x64"], NON_VULKAN)
                .or_else(|| find_matching(&["linux", "vulkan", "x64"], NON_VULKAN)),
            ("linux", "aarch64") => find_matching(&["ubuntu", "vulkan", "arm64"], NON_VULKAN)
                .or_else(|| find_matching(&["linux", "vulkan", "arm64"], NON_VULKAN)),
            ("windows", "x86_64") => find_matching(&["win", "vulkan", "x64"], NON_VULKAN),
            _ => None,
        },
        RunnerBackend::Cuda => match (os, arch) {
            ("linux", "x86_64") => find_matching(&["llama", "ubuntu", "cuda", "x64"], NON_CUDA)
                .or_else(|| find_matching(&["llama", "linux", "cuda", "x64"], NON_CUDA)),
            ("windows", "x86_64") => find_matching(&["llama", "win", "cuda", "x64"], NON_CUDA),
            _ => None,
        },
        RunnerBackend::Metal => match (os, arch) {
            ("macos", "aarch64") => find_matching(&["macos", "arm64"], &[]),
            ("macos", "x86_64") => find_matching(&["macos", "x64"], &[]),
            _ => None,
        },
        RunnerBackend::Cpu => match (os, arch) {
            ("linux", "x86_64") => find_matching(&["ubuntu", "x64"], CPU_EXCLUDES)
                .or_else(|| find_matching(&["linux", "x64"], CPU_EXCLUDES)),
            ("linux", "aarch64") => find_matching(&["ubuntu", "arm64"], CPU_EXCLUDES)
                .or_else(|| find_matching(&["linux", "arm64"], CPU_EXCLUDES)),
            ("windows", "x86_64") => find_matching(&["win", "cpu", "x64"], CPU_EXCLUDES),
            _ => None,
        },
    }
}

fn extract_release_assets(release: &Value) -> Vec<(String, String)> {
    release
        .get("assets")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let name = item.get("name")?.as_str()?.to_string();
                    let url = item.get("browser_download_url")?.as_str()?.to_string();
                    Some((name, url))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn select_llama_asset_from_releases(
    releases_json: &Value,
    os: &str,
    arch: &str,
    backend: RunnerBackend,
) -> Option<(Option<String>, String, String)> {
    let releases: Vec<&Value> = match releases_json.as_array() {
        Some(arr) => arr.iter().collect(),
        None => vec![releases_json],
    };

    for release in releases {
        if release.get("draft").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let assets = extract_release_assets(release);
        if let Some((asset_name, asset_url)) = select_llama_release_asset(&assets, os, arch, backend)
        {
            let tag_name = release
                .get("tag_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            return Some((tag_name, asset_name.clone(), asset_url.clone()));
        }
    }
    None
}

async fn fetch_github_releases(url: &str, name: &str) -> Result<Value, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_default();
    let resp = client
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Failed to query {name} releases: {e}"))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| format!("Failed to read {name} release response: {e}"))?;
    if !status.is_success() {
        return Err(format!("GitHub release lookup failed: HTTP {status}"));
    }

    serde_json::from_str(&body).map_err(|e| format!("Invalid {name} release JSON: {e}"))
}

async fn extract_archive(
    archive_path: &Path,
    staging_dir: &Path,
    asset_label: &str,
) -> Result<(), String> {
    let archive_clone = archive_path.to_path_buf();
    let staging_clone = staging_dir.to_path_buf();
    let label = asset_label.to_string();
    let is_zip = asset_label.to_ascii_lowercase().ends_with(".zip");

    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let output = if is_zip && cfg!(windows) {
            Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!(
                        "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
                        archive_clone.display(),
                        staging_clone.display()
                    ),
                ])
                .output()
        } else if is_zip {
            match Command::new("unzip")
                .arg("-o")
                .arg(&archive_clone)
                .arg("-d")
                .arg(&staging_clone)
                .output()
            {
                Ok(out) => Ok(out),
                Err(_) => Command::new("tar")
                    .arg("-xf")
                    .arg(&archive_clone)
                    .arg("-C")
                    .arg(&staging_clone)
                    .output(),
            }
        } else {
            Command::new("tar")
                .arg("-xf")
                .arg(&archive_clone)
                .arg("-C")
                .arg(&staging_clone)
                .output()
        };
        let output = output.map_err(|e| format!("Failed to extract {label}: {e}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Extraction failed for {label}: {}", stderr.trim()));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Extraction task panicked: {e}"))?
}

fn sample_asset_names(payload: &Value) -> String {
    let sample_assets: Vec<String> = payload
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|r| {
                    r.get("assets")
                        .and_then(Value::as_array)
                        .is_some_and(|a| !a.is_empty())
                })
                .map(extract_release_assets)
        })
        .unwrap_or_default()
        .into_iter()
        .take(6)
        .map(|(n, _)| n)
        .collect();
    if sample_assets.is_empty() {
        "none".to_string()
    } else {
        sample_assets.join(", ")
    }
}

pub fn select_onnx_release_asset<'a>(
    assets: &'a [(String, String)],
    os: &str,
    arch: &str,
) -> Option<&'a (String, String)> {
    let find_matching = |needles: &[&str], excludes: &[&str]| -> Option<&'a (String, String)> {
        assets.iter().find(|(name, _url)| {
            let lower = name.to_ascii_lowercase();
            is_supported_archive_name(&lower)
                && needles.iter().all(|needle| lower.contains(needle))
                && excludes.iter().all(|ex| !lower.contains(ex))
        })
    };

    const LINUX_EXCLUDES: &[&str] = &[
        "gpu", "cuda", "rocm", "qnn", "directml", "training", "arm", "aarch64",
    ];
    const ARM_EXCLUDES: &[&str] = &["gpu", "cuda", "rocm", "qnn", "directml", "training"];
    const WIN_EXCLUDES: &[&str] = &[
        "gpu", "cuda", "rocm", "qnn", "directml", "training", "arm64", "x86",
    ];

    match (os, arch) {
        ("linux", "x86_64") => find_matching(&["onnxruntime-linux-x64-"], LINUX_EXCLUDES),
        ("linux", "aarch64") => find_matching(&["onnxruntime-linux-aarch64-"], ARM_EXCLUDES),
        ("macos", "aarch64") => find_matching(&["onnxruntime-osx-arm64-"], ARM_EXCLUDES)
            .or_else(|| find_matching(&["onnxruntime-osx-universal2-"], ARM_EXCLUDES)),
        ("macos", "x86_64") => find_matching(&["onnxruntime-osx-x64-"], ARM_EXCLUDES)
            .or_else(|| find_matching(&["onnxruntime-osx-universal2-"], ARM_EXCLUDES)),
        ("windows", "x86_64") => find_matching(&["onnxruntime-win-x64-"], WIN_EXCLUDES),
        _ => None,
    }
}

pub fn select_onnx_asset_from_releases(
    releases_json: &Value,
    os: &str,
    arch: &str,
) -> Option<(Option<String>, String, String)> {
    let releases: Vec<&Value> = match releases_json.as_array() {
        Some(arr) => arr.iter().collect(),
        None => vec![releases_json],
    };

    for release in releases {
        if release.get("draft").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let assets = extract_release_assets(release);
        if let Some((asset_name, asset_url)) = select_onnx_release_asset(&assets, os, arch) {
            let tag_name = release
                .get("tag_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            return Some((tag_name, asset_name.clone(), asset_url.clone()));
        }
    }
    None
}

pub async fn ensure_onnx_runtime_library<F>(
    force_reinstall: bool,
    on_progress: &mut F,
) -> Result<PathBuf, String>
where
    F: FnMut(Option<u8>, String, Option<u64>) + Send,
{
    if !force_reinstall && let Some(existing) = resolve_onnx_library() {
        if let Some(dir) = existing.install_dir.as_deref() {
            ensure_executable_permissions_recursive(dir);
        }
        return Ok(existing.path);
    }

    if force_reinstall
        && let Ok(env_path) = std::env::var("ORT_DYLIB_PATH")
        && !env_path.trim().is_empty()
    {
        return Err(
            "ORT_DYLIB_PATH is set; unset it to manage ONNX Runtime from the app.".to_string(),
        );
    }

    on_progress(None, "Resolving ONNX Runtime release...".to_string(), None);
    let payload = fetch_github_releases(ONNX_RELEASES_URL, "ONNX Runtime").await?;
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let (tag_name, asset_name, asset_url) =
        select_onnx_asset_from_releases(&payload, os, arch).ok_or_else(|| {
            format!(
                "No prebuilt ONNX Runtime release asset found for {os}/{arch} (sample assets: {})",
                sample_asset_names(&payload)
            )
        })?;

    let base_dir = cache_dir();
    tokio::fs::create_dir_all(&base_dir)
        .await
        .map_err(|e| format!("Failed to create cache dir {}: {e}", base_dir.display()))?;

    let archive_tmp = base_dir.join(format!("onnx-archive-{}.tmp", std::process::id()));
    let _ = tokio::fs::remove_file(&archive_tmp).await;
    download_url_to_path(&archive_tmp, &asset_url, &asset_name, on_progress).await?;

    on_progress(None, format!("Extracting {asset_name}..."), None);

    let staging_dir = base_dir.join(format!("onnx-runtime-staging-{}", std::process::id()));
    let _ = tokio::fs::remove_dir_all(&staging_dir).await;
    tokio::fs::create_dir_all(&staging_dir)
        .await
        .map_err(|e| format!("Failed to create staging dir: {e}"))?;

    let extract_res = extract_archive(&archive_tmp, &staging_dir, &asset_name).await;
    let _ = tokio::fs::remove_file(&archive_tmp).await;
    if let Err(err) = extract_res {
        let _ = tokio::fs::remove_dir_all(&staging_dir).await;
        return Err(err);
    }

    let manifest = RunnerManifest {
        version: tag_name,
        backend: "cpu".to_string(),
        asset_name: asset_name.clone(),
    };
    if let Ok(json_bytes) = serde_json::to_vec_pretty(&manifest) {
        let _ = tokio::fs::write(staging_dir.join(MANIFEST_FILENAME), json_bytes).await;
    }

    let install_dir = onnx_install_dir();
    if let Some(parent) = install_dir.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create runners dir {}: {e}", parent.display()))?;
    }
    if install_dir.exists() {
        let _ = tokio::fs::remove_dir_all(&install_dir).await;
    }
    tokio::fs::rename(&staging_dir, &install_dir).await.map_err(|e| {
        format!(
            "Failed to install ONNX Runtime into {}: {e}",
            install_dir.display()
        )
    })?;

    ensure_executable_permissions_recursive(&install_dir);
    find_onnx_library_recursive(&install_dir).ok_or_else(|| {
        format!("Extracted archive {asset_name} did not contain the ONNX Runtime library")
    })
}

pub async fn ensure_llama_server_binary<F>(
    backend: RunnerBackend,
    force_reinstall: bool,
    on_progress: &mut F,
) -> Result<PathBuf, String>
where
    F: FnMut(Option<u8>, String, Option<u64>) + Send,
{
    if !force_reinstall && let Some(existing) = resolve_llama_server_binary() {
        if let Some(dir) = existing.install_dir.as_deref() {
            ensure_executable_permissions_recursive(dir);
        }
        return Ok(existing.path);
    }

    if force_reinstall && let Ok(env_path) = std::env::var("LIVE_SUBTITLES_LLAMA_SERVER")
        && !env_path.trim().is_empty()
    {
        return Err(
            "LIVE_SUBTITLES_LLAMA_SERVER is set; unset it to manage llama.cpp from the app."
                .to_string(),
        );
    }

    on_progress(None, "Resolving llama-server release...".to_string(), None);

    let payload = fetch_github_releases(LLAMA_RELEASES_URL, "llama.cpp").await?;
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let (tag_name, asset_name, asset_url) =
        select_llama_asset_from_releases(&payload, os, arch, backend).ok_or_else(|| {
            format!(
                "No prebuilt llama-server ({}) release asset found for {os}/{arch} (sample assets: {})",
                backend.id(),
                sample_asset_names(&payload)
            )
        })?;

    let base_dir = cache_dir();
    tokio::fs::create_dir_all(&base_dir)
        .await
        .map_err(|e| format!("Failed to create cache dir {}: {e}", base_dir.display()))?;

    let archive_tmp = base_dir.join(format!("llama-archive-{}.tmp", std::process::id()));
    let _ = tokio::fs::remove_file(&archive_tmp).await;
    download_url_to_path(&archive_tmp, &asset_url, &asset_name, on_progress).await?;

    on_progress(None, format!("Extracting {asset_name}..."), None);

    let staging_dir = base_dir.join(format!("llama-server-staging-{}", std::process::id()));
    let _ = tokio::fs::remove_dir_all(&staging_dir).await;
    tokio::fs::create_dir_all(&staging_dir)
        .await
        .map_err(|e| format!("Failed to create staging dir: {e}"))?;

    let extract_res = extract_archive(&archive_tmp, &staging_dir, &asset_name).await;
    let _ = tokio::fs::remove_file(&archive_tmp).await;
    if let Err(err) = extract_res {
        let _ = tokio::fs::remove_dir_all(&staging_dir).await;
        return Err(err);
    }

    let resolved_backend = match backend {
        RunnerBackend::Auto => infer_backend_from_asset(&asset_name).to_string(),
        other => other.id().to_string(),
    };
    let manifest = RunnerManifest {
        version: tag_name,
        backend: resolved_backend,
        asset_name: asset_name.clone(),
    };
    if let Ok(json_bytes) = serde_json::to_vec_pretty(&manifest) {
        let _ = tokio::fs::write(staging_dir.join(MANIFEST_FILENAME), json_bytes).await;
    }

    let install_dir = llama_install_dir();
    if let Some(parent) = install_dir.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create runners dir {}: {e}", parent.display()))?;
    }
    if install_dir.exists() {
        let _ = tokio::fs::remove_dir_all(&install_dir).await;
    }
    tokio::fs::rename(&staging_dir, &install_dir).await.map_err(|e| {
        format!(
            "Failed to install llama-server into {}: {e}",
            install_dir.display()
        )
    })?;

    let legacy_dir = legacy_llama_install_dir();
    if legacy_dir.exists() {
        let _ = tokio::fs::remove_dir_all(&legacy_dir).await;
    }

    ensure_executable_permissions_recursive(&install_dir);
    find_llama_binary_recursive(&install_dir).ok_or_else(|| {
        format!(
            "Extracted archive {asset_name} did not contain {}",
            llama_binary_name()
        )
    })
}

pub async fn delete_runner(id: RunnerId) -> Result<(), String> {
    if id.is_bundled() {
        return Err(format!("{} is built in and cannot be deleted.", id.label()));
    }

    let dirs: Vec<PathBuf> = match id {
        RunnerId::WhisperBuiltin => unreachable!(),
        RunnerId::LlamaCpp => vec![llama_install_dir(), legacy_llama_install_dir()],
        RunnerId::OnnxRuntime => vec![onnx_install_dir()],
    };
    for dir in dirs {
        if dir.exists() {
            tokio::fs::remove_dir_all(&dir)
                .await
                .map_err(|e| format!("Failed to remove {}: {e}", dir.display()))?;
        }
    }
    Ok(())
}

pub struct LlamaServerConfig {
    pub model_path: PathBuf,
    pub mmproj_path: Option<PathBuf>,
    pub ctx_size: u32,
    pub parallel: u32,
    pub jinja: bool,
    pub force_cpu: bool,
    pub label: String,
}

pub struct LlamaServerProcess {
    port: u16,
    child: Mutex<Child>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    client: reqwest::Client,
}

impl LlamaServerProcess {
    fn pick_free_port(label: &str) -> Result<u16, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Failed to allocate local port for {label}: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed to inspect local port: {e}"))?
            .port();
        Ok(port)
    }

    fn spawn_child(
        exe_path: &Path,
        cfg: &LlamaServerConfig,
        port: u16,
        ngl: &str,
    ) -> Result<(Child, Arc<Mutex<VecDeque<String>>>), String> {
        let mut cmd = Command::new(exe_path);
        cmd.arg("-m").arg(&cfg.model_path);
        if let Some(ref mmproj) = cfg.mmproj_path {
            cmd.arg("--mmproj").arg(mmproj);
        }
        if cfg.jinja {
            cmd.arg("--jinja");
        }
        cmd.arg("--host")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(port.to_string())
            .arg("-ngl")
            .arg(ngl)
            .arg("-c")
            .arg(cfg.ctx_size.to_string())
            .arg("-np")
            .arg(cfg.parallel.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        if let Some(lib_dir) = exe_path.parent() {
            #[cfg(target_os = "linux")]
            {
                let mut paths = vec![lib_dir.to_path_buf()];
                if let Some(existing) = std::env::var_os("LD_LIBRARY_PATH") {
                    paths.extend(std::env::split_paths(&existing));
                }
                if let Ok(joined) = std::env::join_paths(paths) {
                    cmd.env("LD_LIBRARY_PATH", joined);
                }
            }
            #[cfg(target_os = "macos")]
            {
                let mut paths = vec![lib_dir.to_path_buf()];
                if let Some(existing) = std::env::var_os("DYLD_LIBRARY_PATH") {
                    paths.extend(std::env::split_paths(&existing));
                }
                if let Ok(joined) = std::env::join_paths(paths) {
                    cmd.env("DYLD_LIBRARY_PATH", joined);
                }
            }
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to launch llama-server ({}): {e}", exe_path.display()))?;

        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(20)));
        if let Some(stderr) = child.stderr.take() {
            let tail_clone = Arc::clone(&stderr_tail);
            let debug_log = std::env::var_os("LIVE_SUBTITLES_DEBUG_TRANSLATOR").is_some();
            std::thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    if debug_log {
                        eprintln!("[llama-server] {line}");
                    }
                    if let Ok(mut q) = tail_clone.lock() {
                        if q.len() >= 20 {
                            q.pop_front();
                        }
                        q.push_back(line);
                    }
                }
            });
        }

        Ok((child, stderr_tail))
    }

    async fn wait_healthy(
        client: &reqwest::Client,
        port: u16,
        child: &Mutex<Child>,
        stderr_tail: &Mutex<VecDeque<String>>,
        label: &str,
    ) -> Result<(), String> {
        let health_url = format!("http://127.0.0.1:{port}/health");
        let deadline = Instant::now() + Duration::from_secs(60);

        while Instant::now() < deadline {
            if let Ok(mut guard) = child.lock()
                && let Ok(Some(status)) = guard.try_wait()
            {
                let tail = stderr_tail
                    .lock()
                    .map(|q| q.iter().cloned().collect::<Vec<_>>().join("\n"))
                    .unwrap_or_default();
                let detail = if tail.is_empty() {
                    format!("exited with {status}")
                } else {
                    format!("exited with {status}: {tail}")
                };
                return Err(format!("llama-server {detail}"));
            }

            if let Ok(resp) = client.get(&health_url).send().await
                && resp.status().is_success()
            {
                return Ok(());
            }

            tokio::time::sleep(Duration::from_millis(150)).await;
        }

        Err(format!("Timed out waiting for {label} llama-server /health"))
    }

    pub async fn start(exe_path: &Path, cfg: LlamaServerConfig) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_default();

        let ngl_attempts: &[&str] = if cfg.force_cpu { &["0"] } else { &["99", "0"] };
        for (attempt, &ngl) in ngl_attempts.iter().enumerate() {
            let port = Self::pick_free_port(&cfg.label)?;
            let (child, stderr_tail) = Self::spawn_child(exe_path, &cfg, port, ngl)?;
            let server = Self {
                port,
                child: Mutex::new(child),
                stderr_tail,
                client: client.clone(),
            };

            match Self::wait_healthy(
                &server.client,
                server.port,
                &server.child,
                &server.stderr_tail,
                &cfg.label,
            )
            .await
            {
                Ok(()) => {
                    eprintln!(
                        "[{}] llama-server ready on http://127.0.0.1:{port} (ngl={ngl})",
                        cfg.label
                    );
                    return Ok(server);
                }
                Err(err) => {
                    if attempt + 1 < ngl_attempts.len() {
                        eprintln!(
                            "[{}] GPU launch failed ({err}); retrying with CPU (-ngl 0)",
                            cfg.label
                        );
                    } else {
                        return Err(format!("Failed to start {} server: {err}", cfg.label));
                    }
                }
            }
        }

        Err(format!("Failed to start {} server", cfg.label))
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }

    pub fn is_alive(&self) -> bool {
        self.child
            .lock()
            .ok()
            .and_then(|mut c| c.try_wait().ok())
            .is_some_and(|status| status.is_none())
    }
}

impl Drop for LlamaServerProcess {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_runner_backends_and_host_support() {
        assert_eq!(RunnerBackend::parse(None), RunnerBackend::Auto);
        assert_eq!(RunnerBackend::parse(Some("auto")), RunnerBackend::Auto);
        assert_eq!(RunnerBackend::parse(Some("vulkan")), RunnerBackend::Vulkan);
        assert_eq!(RunnerBackend::parse(Some("cuda")), RunnerBackend::Cuda);
        assert_eq!(RunnerBackend::parse(Some("metal")), RunnerBackend::Metal);
        assert_eq!(RunnerBackend::parse(Some("cpu")), RunnerBackend::Cpu);
        assert_eq!(RunnerBackend::parse(Some("unknown")), RunnerBackend::Auto);

        assert_eq!(
            RunnerBackend::supported_for_host("macos", "aarch64"),
            &[RunnerBackend::Auto, RunnerBackend::Metal]
        );
        assert_eq!(
            RunnerBackend::supported_for_host("linux", "x86_64"),
            &[
                RunnerBackend::Auto,
                RunnerBackend::Vulkan,
                RunnerBackend::Cuda,
                RunnerBackend::Cpu
            ]
        );
        assert_eq!(
            RunnerBackend::supported_for_host("windows", "x86_64"),
            &[
                RunnerBackend::Auto,
                RunnerBackend::Vulkan,
                RunnerBackend::Cuda,
                RunnerBackend::Cpu
            ]
        );
        assert_eq!(
            RunnerBackend::supported_for_host("linux", "aarch64"),
            &[RunnerBackend::Auto, RunnerBackend::Vulkan, RunnerBackend::Cpu]
        );
    }

    #[test]
    fn selects_llama_release_asset_for_platform_and_backend() {
        let assets = vec![
            (
                "llama-b9999-bin-ubuntu-vulkan-x64.tar.gz.sha256".to_string(),
                "https://example.com/vulkan.tar.gz.sha256".to_string(),
            ),
            (
                "llama-b9999-bin-ubuntu-x64.tar.gz".to_string(),
                "https://example.com/cpu.tar.gz".to_string(),
            ),
            (
                "llama-b9999-bin-ubuntu-vulkan-x64.tar.gz".to_string(),
                "https://example.com/vulkan.tar.gz".to_string(),
            ),
            (
                "llama-b9999-bin-ubuntu-cuda-cu12.4-x64.tar.gz".to_string(),
                "https://example.com/linux-cuda.tar.gz".to_string(),
            ),
            (
                "llama-b9999-bin-macos-arm64.tar.gz".to_string(),
                "https://example.com/mac.tar.gz".to_string(),
            ),
            (
                "cudart-llama-bin-win-cuda-12.4-x64.zip".to_string(),
                "https://example.com/cudart.zip".to_string(),
            ),
            (
                "llama-b9999-bin-win-cuda-12.4-x64.zip".to_string(),
                "https://example.com/win-cuda.zip".to_string(),
            ),
            (
                "llama-b9999-bin-win-vulkan-x64.zip".to_string(),
                "https://example.com/win-vulkan.zip".to_string(),
            ),
            (
                "llama-b9999-bin-win-cpu-x64.zip".to_string(),
                "https://example.com/win-cpu.zip".to_string(),
            ),
        ];

        assert_eq!(
            select_llama_release_asset(&assets, "linux", "x86_64", RunnerBackend::Auto)
                .map(|a| a.0.as_str()),
            Some("llama-b9999-bin-ubuntu-vulkan-x64.tar.gz")
        );
        assert_eq!(
            select_llama_release_asset(&assets, "linux", "x86_64", RunnerBackend::Vulkan)
                .map(|a| a.0.as_str()),
            Some("llama-b9999-bin-ubuntu-vulkan-x64.tar.gz")
        );
        assert_eq!(
            select_llama_release_asset(&assets, "linux", "x86_64", RunnerBackend::Cuda)
                .map(|a| a.0.as_str()),
            Some("llama-b9999-bin-ubuntu-cuda-cu12.4-x64.tar.gz")
        );
        assert_eq!(
            select_llama_release_asset(&assets, "linux", "x86_64", RunnerBackend::Cpu)
                .map(|a| a.0.as_str()),
            Some("llama-b9999-bin-ubuntu-x64.tar.gz")
        );
        assert_eq!(
            select_llama_release_asset(&assets, "macos", "aarch64", RunnerBackend::Metal)
                .map(|a| a.0.as_str()),
            Some("llama-b9999-bin-macos-arm64.tar.gz")
        );
        assert_eq!(
            select_llama_release_asset(&assets, "windows", "x86_64", RunnerBackend::Auto)
                .map(|a| a.0.as_str()),
            Some("llama-b9999-bin-win-vulkan-x64.zip")
        );
        assert_eq!(
            select_llama_release_asset(&assets, "windows", "x86_64", RunnerBackend::Cuda)
                .map(|a| a.0.as_str()),
            Some("llama-b9999-bin-win-cuda-12.4-x64.zip")
        );
        assert_eq!(
            select_llama_release_asset(&assets, "windows", "x86_64", RunnerBackend::Cpu)
                .map(|a| a.0.as_str()),
            Some("llama-b9999-bin-win-cpu-x64.zip")
        );
        assert!(
            select_llama_release_asset(&assets, "freebsd", "x86_64", RunnerBackend::Auto).is_none()
        );
    }

    #[test]
    fn scans_recent_releases_skipping_drafts_or_empty_latest() {
        let releases = json!([
            {
                "draft": true,
                "tag_name": "b10002",
                "assets": [
                    { "name": "llama-b10002-bin-ubuntu-vulkan-x64.tar.gz", "browser_download_url": "https://example.com/draft.tar.gz" }
                ]
            },
            {
                "draft": false,
                "tag_name": "b10001",
                "assets": [
                    { "name": "llama-b10001-bin-macos-arm64.tar.gz", "browser_download_url": "https://example.com/mac.tar.gz" }
                ]
            },
            {
                "draft": false,
                "tag_name": "b10000",
                "assets": [
                    { "name": "llama-b10000-bin-ubuntu-vulkan-x64.tar.gz", "browser_download_url": "https://example.com/ubuntu.tar.gz" }
                ]
            }
        ]);

        assert_eq!(
            select_llama_asset_from_releases(&releases, "linux", "x86_64", RunnerBackend::Auto),
            Some((
                Some("b10000".to_string()),
                "llama-b10000-bin-ubuntu-vulkan-x64.tar.gz".to_string(),
                "https://example.com/ubuntu.tar.gz".to_string(),
            ))
        );
    }

    #[test]
    fn selects_onnx_release_asset_for_platform() {
        let assets = vec![
            (
                "onnxruntime-linux-x64-gpu-1.20.1.tgz".to_string(),
                "https://example.com/linux-gpu.tgz".to_string(),
            ),
            (
                "onnxruntime-linux-x64-1.20.1.tgz".to_string(),
                "https://example.com/linux-cpu.tgz".to_string(),
            ),
            (
                "onnxruntime-linux-aarch64-1.20.1.tgz".to_string(),
                "https://example.com/linux-arm.tgz".to_string(),
            ),
            (
                "onnxruntime-osx-universal2-1.20.1.tgz".to_string(),
                "https://example.com/osx-uni.tgz".to_string(),
            ),
            (
                "onnxruntime-win-x64-directml-1.20.1.zip".to_string(),
                "https://example.com/win-dml.zip".to_string(),
            ),
            (
                "onnxruntime-win-x64-1.20.1.zip".to_string(),
                "https://example.com/win-cpu.zip".to_string(),
            ),
        ];

        assert_eq!(
            select_onnx_release_asset(&assets, "linux", "x86_64").map(|a| a.0.as_str()),
            Some("onnxruntime-linux-x64-1.20.1.tgz")
        );
        assert_eq!(
            select_onnx_release_asset(&assets, "linux", "aarch64").map(|a| a.0.as_str()),
            Some("onnxruntime-linux-aarch64-1.20.1.tgz")
        );
        assert_eq!(
            select_onnx_release_asset(&assets, "macos", "aarch64").map(|a| a.0.as_str()),
            Some("onnxruntime-osx-universal2-1.20.1.tgz")
        );
        assert_eq!(
            select_onnx_release_asset(&assets, "windows", "x86_64").map(|a| a.0.as_str()),
            Some("onnxruntime-win-x64-1.20.1.zip")
        );
        assert!(select_onnx_release_asset(&assets, "freebsd", "x86_64").is_none());

        let releases = json!([
            {
                "draft": true,
                "tag_name": "v1.21.0",
                "assets": [
                    { "name": "onnxruntime-linux-x64-1.21.0.tgz", "browser_download_url": "https://example.com/draft.tgz" }
                ]
            },
            {
                "draft": false,
                "tag_name": "v1.20.1",
                "assets": [
                    { "name": "onnxruntime-linux-x64-1.20.1.tgz", "browser_download_url": "https://example.com/ort.tgz" }
                ]
            }
        ]);
        assert_eq!(
            select_onnx_asset_from_releases(&releases, "linux", "x86_64"),
            Some((
                Some("v1.20.1".to_string()),
                "onnxruntime-linux-x64-1.20.1.tgz".to_string(),
                "https://example.com/ort.tgz".to_string(),
            ))
        );
    }

    #[tokio::test]
    async fn delete_runner_rejects_bundled_runners() {
        assert!(delete_runner(RunnerId::WhisperBuiltin).await.is_err());
    }
}
