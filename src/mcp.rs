use anyhow::Result;
use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use crate::score::engine;
use crate::score::report::{benchmark_percentile, ScoredReport};

const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Runtime policy for the stdio MCP server.
#[derive(Debug, Clone, Default)]
pub struct McpConfig {
    /// Optional workspace root to confine local file/directory reads.
    pub workspace_root: Option<PathBuf>,
    /// Allow fetching remote `http(s)://` URLs via `score_readme`.
    pub allow_remote: bool,
}

impl McpConfig {
    pub fn resolve(workspace_root: Option<PathBuf>, allow_remote: bool) -> Result<Self> {
        let env_root = std::env::var_os("RMB_MCP_ROOT").map(PathBuf::from);
        let root = match workspace_root.or(env_root) {
            Some(path) => Some(path.canonicalize()?),
            None => None,
        };
        Ok(Self {
            workspace_root: root,
            allow_remote,
        })
    }

    fn check_local_path(&self, path: &Path) -> std::result::Result<PathBuf, String> {
        let canonical = path
            .canonicalize()
            .map_err(|_| format!("Target not found: {}", path.display()))?;
        if let Some(ref root) = self.workspace_root {
            if !canonical.starts_with(root) {
                return Err(format!(
                    "Access denied: {} is outside configured workspace root {}",
                    path.display(),
                    root.display()
                ));
            }
        }
        Ok(canonical)
    }

    fn validate_remote_url(&self, raw_url: &str) -> std::result::Result<(), String> {
        if !self.allow_remote {
            return Err(
                "Remote URL scoring is disabled in MCP mode by default; pass `rmb mcp --allow-remote` to enable it."
                    .to_string(),
            );
        }
        let parsed =
            reqwest::Url::parse(raw_url).map_err(|e| format!("Invalid URL '{raw_url}': {e}"))?;
        let scheme = parsed.scheme();
        if scheme != "https" && scheme != "http" {
            return Err(format!("Unsupported URL scheme: {scheme}"));
        }
        let Some(host) = parsed.host_str() else {
            return Err(format!("URL is missing a host: {raw_url}"));
        };
        if is_private_or_local_host(host) {
            return Err(format!(
                "Refusing to fetch private or loopback host: {host}"
            ));
        }
        Ok(())
    }
}

fn is_private_or_local_host(host: &str) -> bool {
    let lower = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
    {
        return true;
    }
    if let Ok(ip) = lower.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
            }
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
    }
    false
}

struct ScoreOptions {
    deep: bool,
    links: bool,
    multi_lang: bool,
    threshold: u32,
}

impl ScoreOptions {
    fn from_args(args: &Value) -> Self {
        Self {
            deep: arg_bool(args, "deep"),
            links: arg_bool(args, "links"),
            multi_lang: arg_bool(args, "multi_lang"),
            threshold: args.get("threshold").and_then(Value::as_u64).unwrap_or(80) as u32,
        }
    }
}

fn arg_bool(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Run the banger-readme MCP server over newline-delimited JSON-RPC 2.0 on stdio.
pub fn run_stdio_server(config: McpConfig) -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = handle_json_rpc_line(&line, &config) {
            writeln!(out, "{response}")?;
            out.flush()?;
        }
    }

    Ok(())
}

/// Process a single JSON-RPC 2.0 message line and return an optional serialized response.
/// Notifications (messages without an `id`) return `None`.
pub fn handle_json_rpc_line(line: &str, config: &McpConfig) -> Option<String> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(err) => {
            return Some(json_rpc_error(
                Value::Null,
                -32700,
                &format!("Parse error: {err}"),
            ));
        }
    };

    let id = msg.get("id").cloned();
    let method = match msg.get("method").and_then(Value::as_str) {
        Some(m) => m,
        None => {
            let id = id?;
            return Some(json_rpc_error(
                id,
                -32600,
                "Invalid Request: missing method",
            ));
        }
    };

    let id = id?;
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

    let response = match method {
        "initialize" => Ok(handle_initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(handle_tools_list()),
        "tools/call" => handle_tools_call(&params, config),
        _ => Err((-32601, format!("Method not found: {method}"))),
    };

    match response {
        Ok(result) => Some(json_rpc_result(id, result)),
        Err((code, message)) => Some(json_rpc_error(id, code, &message)),
    }
}

fn json_rpc_result(id: Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

fn json_rpc_error(id: Value, code: i64, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
    .to_string()
}

fn handle_initialize(params: &Value) -> Value {
    let requested = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);

    let negotiated = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
        requested
    } else {
        DEFAULT_PROTOCOL_VERSION
    };

    json!({
        "protocolVersion": negotiated,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "banger-readme",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": "Use score_readme to evaluate an existing repository README, score_draft to test raw Markdown drafts before writing to disk, and get_rubric to inspect all scoring categories, check weights, and anti-pattern penalties."
    })
}

fn score_tool_schema(extra_props: Vec<(&str, Value)>, required: &[&str]) -> Value {
    let mut props = Map::new();
    for (key, val) in extra_props {
        props.insert(key.to_string(), val);
    }
    props.insert(
        "deep".to_string(),
        json!({
            "type": "boolean",
            "description": "Enable deep image similarity checks when compiled with 'deep'.",
            "default": false
        }),
    );
    props.insert(
        "links".to_string(),
        json!({
            "type": "boolean",
            "description": "Enable broken link verification when compiled with 'links'.",
            "default": false
        }),
    );
    props.insert(
        "multi_lang".to_string(),
        json!({
            "type": "boolean",
            "description": "Enable multi-language checks when compiled with 'multi-lang'.",
            "default": false
        }),
    );
    props.insert(
        "threshold".to_string(),
        json!({
            "type": "integer",
            "description": "Target score threshold (default: 80 for an A grade).",
            "default": 80
        }),
    );

    let mut schema = json!({ "type": "object", "properties": props });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}

fn read_only_tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
        "annotations": {
            "readOnlyHint": true,
            "idempotentHint": true,
            "openWorldHint": false
        }
    })
}

fn handle_tools_list() -> Value {
    let score_readme_schema = score_tool_schema(
        vec![
            (
                "target",
                json!({
                    "type": "string",
                    "description": "Path to a local directory containing a README, path to a README file, or an http(s) URL (when --allow-remote is enabled). Defaults to '.'."
                }),
            ),
            (
                "no_hygiene",
                json!({
                    "type": "boolean",
                    "description": "Skip repository file hygiene checks (LICENSE, CONTRIBUTING.md, etc.).",
                    "default": false
                }),
            ),
        ],
        &[],
    );

    let score_draft_schema = score_tool_schema(
        vec![
            (
                "markdown",
                json!({
                    "type": "string",
                    "description": "Raw Markdown content of the README draft to score."
                }),
            ),
            (
                "repo_dir",
                json!({
                    "type": "string",
                    "description": "Optional local repository directory path for companion-file hygiene and local image checks."
                }),
            ),
        ],
        &["markdown"],
    );

    json!({
        "tools": [
            read_only_tool(
                "score_readme",
                "Score a README file, local repository directory, or remote README URL against 50+ criteria across Content Completeness, Visual Design, Project Hygiene, Cognitive Funneling, Text Quality, Image Heuristics, and Anti-Patterns.",
                score_readme_schema,
            ),
            read_only_tool(
                "score_draft",
                "Score raw README Markdown text in memory without writing to disk. Optionally pass repo_dir so project hygiene and local image dimensions are evaluated against the repository.",
                score_draft_schema,
            ),
            read_only_tool(
                "get_rubric",
                "Return the complete banger-readme scoring rubric: all categories, max points, check names, anti-pattern penalties, grade scale, and compiled optional feature flags.",
                json!({ "type": "object", "properties": {} }),
            ),
        ]
    })
}

fn handle_tools_call(
    params: &Value,
    config: &McpConfig,
) -> std::result::Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Invalid params: missing tool name".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match name {
        "score_readme" => Ok(tool_score_readme(&args, config)),
        "score_draft" => Ok(tool_score_draft(&args, config)),
        "get_rubric" => Ok(tool_get_rubric()),
        _ => Err((-32602, format!("Unknown tool: {name}"))),
    }
}

fn tool_success(payload: Value) -> Value {
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": payload,
        "isError": false
    })
}

fn tool_error(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

fn tool_score_readme(args: &Value, config: &McpConfig) -> Value {
    let target = args.get("target").and_then(Value::as_str).unwrap_or(".");
    let no_hygiene = arg_bool(args, "no_hygiene");
    let opts = ScoreOptions::from_args(args);

    let (raw, repo_dir, resolved_target) =
        if target.starts_with("http://") || target.starts_with("https://") {
            if let Err(msg) = config.validate_remote_url(target) {
                return tool_error(&msg);
            }
            match engine::fetch_readme(target) {
                Ok((body, _)) => (body, None, target.to_string()),
                Err(err) => return tool_error(&format!("Failed to fetch README: {err}")),
            }
        } else {
            let canonical = match config.check_local_path(Path::new(target)) {
                Ok(p) => p,
                Err(msg) => return tool_error(&msg),
            };
            let (readme_path, parent_repo) = if canonical.is_dir() {
                match engine::find_readme(&canonical) {
                    Some(found) => (found, Some(canonical)),
                    None => {
                        return tool_error(&format!(
                            "No README found in directory: {}",
                            canonical.display()
                        ));
                    }
                }
            } else if canonical.is_file() {
                let parent = canonical.parent().map(Path::to_path_buf);
                (canonical, parent)
            } else {
                return tool_error(&format!("Target is not a file or directory: {target}"));
            };

            let body = match std::fs::read_to_string(&readme_path) {
                Ok(text) => text,
                Err(err) => {
                    return tool_error(&format!("Failed to read {}: {err}", readme_path.display()));
                }
            };
            let repo = if no_hygiene { None } else { parent_repo };
            (body, repo, readme_path.display().to_string())
        };

    let report = engine::score_readme(
        &raw,
        repo_dir.as_deref(),
        opts.deep,
        opts.links,
        opts.multi_lang,
    );
    tool_success(build_report_payload(
        &report,
        Some(&resolved_target),
        opts.threshold,
    ))
}

fn tool_score_draft(args: &Value, config: &McpConfig) -> Value {
    let Some(markdown) = args.get("markdown").and_then(Value::as_str) else {
        return tool_error("Missing required parameter: markdown");
    };

    let repo_dir = match args.get("repo_dir").and_then(Value::as_str) {
        Some(dir_str) => match config.check_local_path(Path::new(dir_str)) {
            Ok(p) if p.is_dir() => Some(p),
            Ok(_) => return tool_error(&format!("repo_dir is not a directory: {dir_str}")),
            Err(msg) => return tool_error(&msg),
        },
        None => None,
    };

    let opts = ScoreOptions::from_args(args);
    let report = engine::score_readme(
        markdown,
        repo_dir.as_deref(),
        opts.deep,
        opts.links,
        opts.multi_lang,
    );
    tool_success(build_report_payload(&report, None, opts.threshold))
}

fn build_report_payload(
    report: &ScoredReport,
    resolved_target: Option<&str>,
    threshold: u32,
) -> Value {
    let percentile = benchmark_percentile(report.score);
    let top_recommendations = report.generate_recommendations();
    let meets_threshold = (report.score as u32) >= threshold;

    json!({
        "target": resolved_target,
        "score": report.score,
        "grade": report.grade,
        "label": report.label,
        "top_percentile": (100.0 - percentile).round(),
        "threshold": threshold,
        "meets_threshold": meets_threshold,
        "top_recommendations": top_recommendations,
        "compiled_features": compiled_features_json(),
        "report": report,
    })
}

fn compiled_features_json() -> Value {
    json!({
        "deep": cfg!(feature = "deep"),
        "links": cfg!(feature = "links"),
        "multi_lang": cfg!(feature = "multi-lang"),
    })
}

fn rubric_category(name: &str, max_points: u32, checks: &[(&str, i32, Option<&str>)]) -> Value {
    let items: Vec<Value> = checks
        .iter()
        .map(|(check_name, pts, note)| match note {
            Some(n) => json!({ "name": check_name, "points": pts, "note": n }),
            None => json!({ "name": check_name, "points": pts }),
        })
        .collect();
    json!({ "name": name, "max_points": max_points, "checks": items })
}

fn tool_get_rubric() -> Value {
    let grades = [
        (
            "A+",
            90,
            "Exceptional — ranks with the best in Awesome README",
        ),
        ("A", 80, "Excellent — well above average"),
        ("B", 70, "Good — solid, with room for improvement"),
        ("C", 60, "Adequate — covers basics, misses opportunities"),
        ("D", 40, "Underdeveloped — significant gaps"),
        ("F", 0, "Poor — needs fundamental work"),
    ]
    .into_iter()
    .map(|(g, min, label)| json!({ "grade": g, "min_score": min, "label": label }))
    .collect::<Vec<_>>();

    let categories = vec![
        rubric_category(
            "Content Completeness",
            35,
            &[
                ("Logo/Banner", 3, None),
                ("Badges", 3, Some(">=2 badge URLs")),
                (
                    "One-liner",
                    3,
                    Some("Single-line plain markdown paragraph (30-400 chars) gets 1.0; HTML <p> gets 0.7"),
                ),
                (
                    "Demo GIF/Screenshot",
                    4,
                    Some("GIF, demo/screenshot/preview heading, or >=2 images"),
                ),
                ("Feature Highlights", 3, None),
                (
                    "Quick Start",
                    3,
                    Some("Explicit heading gets 1.0; code block in first 30 lines gets 0.5"),
                ),
                ("Table of Contents", 2, Some("Heading or >=5 anchor links")),
                ("The \"Why\"", 2, None),
                ("Installation", 3, None),
                ("Usage/Examples", 3, None),
                ("API Reference", 2, None),
                ("Contributing", 2, None),
                ("License", 1, None),
                ("Acknowledgements", 1, None),
                ("Multi-language (bonus)", 2, None),
                ("Live demo link (bonus)", 1, None),
            ],
        ),
        rubric_category(
            "Visual Design",
            25,
            &[
                ("Has logo image", 3, Some("Image in first 20 lines")),
                ("Badge organization", 3, Some("<=5 badges on any single line")),
                ("Header hierarchy (no h4+)", 2, None),
                ("Emoji in headers", 2, Some(">=3 headers with emoji")),
                ("Image/GIF count (>=2)", 3, None),
                ("Collapsible sections", 2, Some(">=1 <details> tag")),
                ("Code syntax highlighting", 2, Some(">=50% language-tagged")),
                ("Link density", 2, Some(">=1 link per 300 chars")),
                (
                    "Dark/light mode support",
                    2,
                    Some("#gh-dark-mode-only, #gh-light-mode-only, or prefers-color-scheme"),
                ),
                ("Table usage", 2, Some(">=1 markdown table")),
                ("Line length discipline (<=80)", 2, Some(">=80% lines <=80 chars")),
            ],
        ),
        rubric_category(
            "Project Hygiene",
            20,
            &[
                ("LICENSE file", 3, None),
                ("CONTRIBUTING.md", 3, None),
                ("CODE_OF_CONDUCT.md", 2, None),
                ("SECURITY.md", 2, None),
                ("CHANGELOG.md", 1, None),
                ("CI badge present", 3, None),
                ("Test mention", 2, None),
                ("Version badge", 2, None),
                ("Support channels", 2, None),
            ],
        ),
        rubric_category(
            "Cognitive Funneling",
            15,
            &[
                ("One-liner before installation", 3, Some("Within first 30 lines")),
                ("Demo before API docs", 3, Some("Within first 100 lines")),
                ("Features before contributing", 2, None),
                ("Quick start before detailed install", 3, None),
                ("Install before usage", 2, None),
                ("License at bottom", 2, Some("In final 20% of headings")),
            ],
        ),
        rubric_category(
            "Text Quality",
            10,
            &[
                ("Readability grade (7-10)", 4, None),
                ("Cliche-free copy", 2, None),
                ("Active voice (<=20% passive)", 2, None),
                ("Positive/welcoming tone", 1, None),
                ("Sentence variety", 1, None),
            ],
        ),
        rubric_category(
            "Image Heuristics",
            4,
            &[
                ("Logo dimensions (>=128x128)", 2, None),
                ("Banner width (>=1200px)", 1, None),
                ("Image format optimized", 1, Some("SVG or <=1MB non-BMP/TIFF")),
            ],
        ),
    ];

    let penalties = [
        ("No headers (wall of text)", -5),
        ("Placeholder text", -3),
        ("Excessive length (>2000 lines)", -2),
        ("Badge abuse (>15 badges)", -2),
        ("No code blocks", -2),
        ("Duplicate title (H1 = repo name)", -1),
        ("Missing alt text on images", -1),
        ("All-caps headers", -1),
    ]
    .into_iter()
    .map(|(name, penalty)| json!({ "name": name, "penalty": penalty }))
    .collect::<Vec<_>>();

    tool_success(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "grade_scale": grades,
        "categories": categories,
        "antipattern_penalties": { "max_penalty": 15, "penalties": penalties },
        "compiled_features": compiled_features_json(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn call(req: Value, config: &McpConfig) -> Value {
        let resp = handle_json_rpc_line(&req.to_string(), config).expect("expected JSON-RPC reply");
        serde_json::from_str(&resp).unwrap()
    }

    #[test]
    fn initialize_and_notifications() {
        let cfg = McpConfig::default();
        let resp = call(
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2024-11-05" }
            }),
            &cfg,
        );
        assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(resp["result"]["serverInfo"]["name"], "banger-readme");

        let notif = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
        assert!(handle_json_rpc_line(&notif, &cfg).is_none());
    }

    #[test]
    fn tools_list_and_rubric() {
        let cfg = McpConfig::default();
        let list = call(
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            &cfg,
        );
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["score_readme", "score_draft", "get_rubric"]);

        let rubric = call(
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "get_rubric", "arguments": {} }
            }),
            &cfg,
        );
        assert_eq!(
            rubric["result"]["structuredContent"]["categories"]
                .as_array()
                .unwrap()
                .len(),
            6
        );
    }

    #[test]
    fn score_draft_and_workspace_confinement() {
        let root = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        std::fs::write(outside.path().join("README.md"), "Outside readme").unwrap();

        let cfg = McpConfig::resolve(Some(root.path().to_path_buf()), false).unwrap();

        let draft = call(
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "score_draft",
                    "arguments": {
                        "markdown": "Demo is a fast CLI tool for checking README quality.\n\n## Features\n\n- Fast\n\n```bash\ndemo score .\n```\n"
                    }
                }
            }),
            &cfg,
        );
        assert_eq!(draft["result"]["isError"], false);
        assert!(
            draft["result"]["structuredContent"]["score"]
                .as_f64()
                .unwrap()
                > 0.0
        );

        let denied = call(
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "score_readme",
                    "arguments": { "target": outside.path().to_str().unwrap() }
                }
            }),
            &cfg,
        );
        assert_eq!(denied["result"]["isError"], true);
        assert!(denied["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Access denied"));
    }

    #[test]
    fn remote_url_policy_blocks_disabled_and_private_hosts() {
        let disabled = McpConfig::default();
        assert!(disabled
            .validate_remote_url("https://raw.githubusercontent.com/a/b/main/README.md")
            .is_err());

        let enabled = McpConfig {
            workspace_root: None,
            allow_remote: true,
        };
        assert!(enabled
            .validate_remote_url("https://raw.githubusercontent.com/a/b/main/README.md")
            .is_ok());
        assert!(enabled
            .validate_remote_url("http://127.0.0.1:8080/secret")
            .is_err());
        assert!(enabled
            .validate_remote_url("http://localhost/README.md")
            .is_err());
        assert!(enabled
            .validate_remote_url("http://169.254.169.254/latest/meta-data")
            .is_err());
    }
}
