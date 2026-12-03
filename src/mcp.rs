use anyhow::Result;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::score::engine;
use crate::score::report::{benchmark_percentile, ScoredReport};

const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Run the banger-readme MCP server over newline-delimited JSON-RPC 2.0 on stdio.
pub fn run_stdio_server() -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = handle_json_rpc_line(&line) {
            writeln!(out, "{response}")?;
            out.flush()?;
        }
    }

    Ok(())
}

/// Process a single JSON-RPC 2.0 message line and return an optional serialized response.
/// Notifications (messages without an `id`) return `None`.
pub fn handle_json_rpc_line(line: &str) -> Option<String> {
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
            // If this is a response or malformed notification without an id, ignore it.
            let id = id?;
            return Some(json_rpc_error(
                id,
                -32600,
                "Invalid Request: missing method",
            ));
        }
    };

    // Notifications have no `id` and must not receive a response.
    let Some(id) = id else {
        return None;
    };

    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

    let response = match method {
        "initialize" => handle_initialize(&params),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(handle_tools_list()),
        "tools/call" => handle_tools_call(&params),
        _ => Err((-32601, format!("Method not found: {method}"))),
    };

    match response {
        Ok(result) => Some(json_rpc_result(id, result)),
        Err((code, message)) => Some(json_rpc_error(id, code, &message)),
    }
}

fn json_rpc_result(id: Value, result: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
    .to_string()
}

fn json_rpc_error(id: Value, code: i64, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    })
    .to_string()
}

fn handle_initialize(params: &Value) -> std::result::Result<Value, (i64, String)> {
    let requested = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);

    let negotiated = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
        requested
    } else {
        DEFAULT_PROTOCOL_VERSION
    };

    Ok(json!({
        "protocolVersion": negotiated,
        "capabilities": {
            "tools": {
                "listChanged": false
            }
        },
        "serverInfo": {
            "name": "banger-readme",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": "Use score_readme to evaluate an existing repository README, score_draft to test raw Markdown drafts before writing them to disk, and get_rubric to inspect all scoring categories, check weights, and anti-pattern penalties."
    }))
}

fn handle_tools_list() -> Value {
    json!({
        "tools": [
            {
                "name": "score_readme",
                "description": "Score a README file, local repository directory, or remote README URL against 50+ research-backed criteria across Content Completeness, Visual Design, Project Hygiene, Cognitive Funneling, Text Quality, Image Heuristics, and Anti-Patterns. Returns the full JSON report, benchmark percentile, and top ranked recommendations.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": {
                            "type": "string",
                            "description": "Path to a local directory containing a README, path to a README file, or an http(s) URL to a raw README.md. Defaults to '.'."
                        },
                        "no_hygiene": {
                            "type": "boolean",
                            "description": "Skip repository file hygiene checks (LICENSE, CONTRIBUTING.md, etc.). Useful for standalone files.",
                            "default": false
                        },
                        "deep": {
                            "type": "boolean",
                            "description": "Enable deep image similarity checks (requires rmb compiled with the 'deep' feature).",
                            "default": false
                        },
                        "links": {
                            "type": "boolean",
                            "description": "Enable broken link and anchor verification (requires rmb compiled with the 'links' feature).",
                            "default": false
                        },
                        "multi_lang": {
                            "type": "boolean",
                            "description": "Enable multi-language translation checks (requires rmb compiled with the 'multi-lang' feature).",
                            "default": false
                        },
                        "threshold": {
                            "type": "integer",
                            "description": "Optional target score threshold (e.g. 80 for an A grade) to evaluate meets_threshold.",
                            "default": 80
                        }
                    }
                },
                "annotations": {
                    "readOnlyHint": true,
                    "idempotentHint": true,
                    "openWorldHint": false
                }
            },
            {
                "name": "score_draft",
                "description": "Score raw README Markdown text in memory without writing to disk. Optionally pass repo_dir so project hygiene and local image dimensions are evaluated against the repository.",
                "inputSchema": {
                    "type": "object",
                    "required": ["markdown"],
                    "properties": {
                        "markdown": {
                            "type": "string",
                            "description": "Raw Markdown content of the README draft to score."
                        },
                        "repo_dir": {
                            "type": "string",
                            "description": "Optional local repository directory path for companion-file hygiene and local image heuristic checks."
                        },
                        "deep": {
                            "type": "boolean",
                            "description": "Enable deep image similarity checks when compiled with 'deep'.",
                            "default": false
                        },
                        "links": {
                            "type": "boolean",
                            "description": "Enable link checking when compiled with 'links'.",
                            "default": false
                        },
                        "multi_lang": {
                            "type": "boolean",
                            "description": "Enable multi-language checks when compiled with 'multi-lang'.",
                            "default": false
                        },
                        "threshold": {
                            "type": "integer",
                            "description": "Optional target score threshold (default: 80).",
                            "default": 80
                        }
                    }
                },
                "annotations": {
                    "readOnlyHint": true,
                    "idempotentHint": true,
                    "openWorldHint": false
                }
            },
            {
                "name": "get_rubric",
                "description": "Return the complete banger-readme scoring rubric: all categories, max points, check names, anti-pattern penalties, grade scale, and compiled optional feature flags.",
                "inputSchema": {
                    "type": "object",
                    "properties": {}
                },
                "annotations": {
                    "readOnlyHint": true,
                    "idempotentHint": true,
                    "openWorldHint": false
                }
            }
        ]
    })
}

fn handle_tools_call(params: &Value) -> std::result::Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Invalid params: missing tool name".to_string()))?;

    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match name {
        "score_readme" => Ok(tool_score_readme(&args)),
        "score_draft" => Ok(tool_score_draft(&args)),
        "get_rubric" => Ok(tool_get_rubric()),
        _ => Err((-32602, format!("Unknown tool: {name}"))),
    }
}

fn tool_success(payload: Value) -> Value {
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
    json!({
        "content": [
            {
                "type": "text",
                "text": text
            }
        ],
        "structuredContent": payload,
        "isError": false
    })
}

fn tool_error(message: &str) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": message
            }
        ],
        "isError": true
    })
}

fn tool_score_readme(args: &Value) -> Value {
    let target = args.get("target").and_then(Value::as_str).unwrap_or(".");
    let no_hygiene = args
        .get("no_hygiene")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let deep = args.get("deep").and_then(Value::as_bool).unwrap_or(false);
    let links = args.get("links").and_then(Value::as_bool).unwrap_or(false);
    let multi_lang = args
        .get("multi_lang")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let threshold = args.get("threshold").and_then(Value::as_u64).unwrap_or(80) as u32;

    let (raw, repo_dir, resolved_target) =
        if target.starts_with("http://") || target.starts_with("https://") {
            match engine::fetch_readme(target) {
                Ok((body, _)) => (body, None, target.to_string()),
                Err(err) => return tool_error(&format!("Failed to fetch README: {err}")),
            }
        } else {
            let path = Path::new(target);
            if path.is_dir() {
                match engine::find_readme(path) {
                    Some(readme_path) => match std::fs::read_to_string(&readme_path) {
                        Ok(body) => {
                            let repo = if no_hygiene {
                                None
                            } else {
                                Some(path.to_path_buf())
                            };
                            (body, repo, readme_path.display().to_string())
                        }
                        Err(err) => {
                            return tool_error(&format!(
                                "Failed to read {}: {err}",
                                readme_path.display()
                            ));
                        }
                    },
                    None => {
                        return tool_error(&format!(
                            "No README found in directory: {}",
                            path.display()
                        ));
                    }
                }
            } else if path.is_file() {
                match std::fs::read_to_string(path) {
                    Ok(body) => {
                        let repo = if no_hygiene {
                            None
                        } else {
                            path.parent().map(Path::to_path_buf)
                        };
                        (body, repo, path.display().to_string())
                    }
                    Err(err) => {
                        return tool_error(&format!("Failed to read {}: {err}", path.display()));
                    }
                }
            } else {
                return tool_error(&format!("Target not found: {target}"));
            }
        };

    let report = engine::score_readme(&raw, repo_dir.as_deref(), deep, links, multi_lang);
    tool_success(build_report_payload(
        &report,
        Some(&resolved_target),
        threshold,
    ))
}

fn tool_score_draft(args: &Value) -> Value {
    let Some(markdown) = args.get("markdown").and_then(Value::as_str) else {
        return tool_error("Missing required parameter: markdown");
    };

    let repo_dir = match args.get("repo_dir").and_then(Value::as_str) {
        Some(dir_str) => {
            let p = Path::new(dir_str);
            if !p.is_dir() {
                return tool_error(&format!("repo_dir is not an existing directory: {dir_str}"));
            }
            Some(p)
        }
        None => None,
    };

    let deep = args.get("deep").and_then(Value::as_bool).unwrap_or(false);
    let links = args.get("links").and_then(Value::as_bool).unwrap_or(false);
    let multi_lang = args
        .get("multi_lang")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let threshold = args.get("threshold").and_then(Value::as_u64).unwrap_or(80) as u32;

    let report = engine::score_readme(markdown, repo_dir, deep, links, multi_lang);
    tool_success(build_report_payload(&report, None, threshold))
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
        "compiled_features": {
            "deep": cfg!(feature = "deep"),
            "links": cfg!(feature = "links"),
            "multi_lang": cfg!(feature = "multi-lang"),
        },
        "report": report,
    })
}

fn tool_get_rubric() -> Value {
    tool_success(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "grade_scale": [
            { "grade": "A+", "min_score": 90, "label": "Exceptional — ranks with the best in Awesome README" },
            { "grade": "A",  "min_score": 80, "label": "Excellent — well above average" },
            { "grade": "B",  "min_score": 70, "label": "Good — solid, with room for improvement" },
            { "grade": "C",  "min_score": 60, "label": "Adequate — covers basics, misses opportunities" },
            { "grade": "D",  "min_score": 40, "label": "Underdeveloped — significant gaps" },
            { "grade": "F",  "min_score": 0,  "label": "Poor — needs fundamental work" }
        ],
        "categories": [
            {
                "name": "Content Completeness",
                "max_points": 35,
                "checks": [
                    { "name": "Logo/Banner", "points": 3 },
                    { "name": "Badges", "points": 3, "note": ">=2 badge URLs" },
                    { "name": "One-liner", "points": 3, "note": "Single-line plain markdown paragraph (30-400 chars) gets 1.0 confidence; HTML <p> gets 0.7" },
                    { "name": "Demo GIF/Screenshot", "points": 4, "note": "GIF, demo/screenshot/preview heading, or >=2 images" },
                    { "name": "Feature Highlights", "points": 3 },
                    { "name": "Quick Start", "points": 3, "note": "Explicit heading gets 1.0; code block in first 30 lines gets 0.5" },
                    { "name": "Table of Contents", "points": 2, "note": "Heading or >=5 anchor links" },
                    { "name": "The \"Why\"", "points": 2, "note": "Heading matching why/motivation/background/philosophy/problem" },
                    { "name": "Installation", "points": 3 },
                    { "name": "Usage/Examples", "points": 3 },
                    { "name": "API Reference", "points": 2, "note": "Heading matching api/reference/documentation/docs" },
                    { "name": "Contributing", "points": 2 },
                    { "name": "License", "points": 1 },
                    { "name": "Acknowledgements", "points": 1 },
                    { "name": "Multi-language (bonus)", "points": 2 },
                    { "name": "Live demo link (bonus)", "points": 1 }
                ]
            },
            {
                "name": "Visual Design",
                "max_points": 25,
                "checks": [
                    { "name": "Has logo image", "points": 3, "note": "Image in first 20 lines with logo/svg/height/width" },
                    { "name": "Badge organization", "points": 3, "note": "<=5 badges on any single line" },
                    { "name": "Header hierarchy (no h4+)", "points": 2 },
                    { "name": "Emoji in headers", "points": 2, "note": ">=3 headers with emoji" },
                    { "name": "Image/GIF count (>=2)", "points": 3 },
                    { "name": "Collapsible sections", "points": 2, "note": ">=1 <details> tag" },
                    { "name": "Code syntax highlighting", "points": 2, "note": ">=50% of fenced code blocks specify a language" },
                    { "name": "Link density", "points": 2, "note": ">=1 markdown link per 300 chars" },
                    { "name": "Dark/light mode support", "points": 2, "note": "#gh-dark-mode-only, #gh-light-mode-only, or prefers-color-scheme" },
                    { "name": "Table usage", "points": 2, "note": ">=1 markdown table" },
                    { "name": "Line length discipline (<=80)", "points": 2, "note": ">=80% of non-code/non-URL lines <=80 chars" }
                ]
            },
            {
                "name": "Project Hygiene",
                "max_points": 20,
                "checks": [
                    { "name": "LICENSE file", "points": 3 },
                    { "name": "CONTRIBUTING.md", "points": 3 },
                    { "name": "CODE_OF_CONDUCT.md", "points": 2 },
                    { "name": "SECURITY.md", "points": 2 },
                    { "name": "CHANGELOG.md", "points": 1 },
                    { "name": "CI badge present", "points": 3 },
                    { "name": "Test mention", "points": 2, "note": "Mentions cargo test, npm test, pytest, run test, or testing" },
                    { "name": "Version badge", "points": 2 },
                    { "name": "Support channels", "points": 2, "note": "Discord, Slack, Matrix, GitHub Discussions, or IRC" }
                ]
            },
            {
                "name": "Cognitive Funneling",
                "max_points": 15,
                "checks": [
                    { "name": "One-liner before installation", "points": 3, "note": "First plain paragraph in first 30 lines" },
                    { "name": "Demo before API docs", "points": 3, "note": "First image in first 100 lines" },
                    { "name": "Features before contributing", "points": 2 },
                    { "name": "Quick start before detailed install", "points": 3 },
                    { "name": "Install before usage", "points": 2 },
                    { "name": "License at bottom", "points": 2, "note": "License heading in final 20% of headings" }
                ]
            },
            {
                "name": "Text Quality",
                "max_points": 10,
                "checks": [
                    { "name": "Readability grade (7-10)", "points": 4 },
                    { "name": "Cliche-free copy", "points": 2 },
                    { "name": "Active voice (<=20% passive)", "points": 2 },
                    { "name": "Positive/welcoming tone", "points": 1 },
                    { "name": "Sentence variety", "points": 1 }
                ]
            },
            {
                "name": "Image Heuristics",
                "max_points": 4,
                "checks": [
                    { "name": "Logo dimensions (>=128x128)", "points": 2, "note": "SVG viewBox or raster dimensions >= 128x128" },
                    { "name": "Banner width (>=1200px)", "points": 1, "note": "Header/banner/hero image width >= 1200" },
                    { "name": "Image format optimized", "points": 1, "note": "SVG or <=1MB non-BMP/TIFF raster" }
                ]
            }
        ],
        "antipattern_penalties": {
            "max_penalty": 15,
            "penalties": [
                { "name": "No headers (wall of text)", "penalty": -5 },
                { "name": "Placeholder text", "penalty": -3, "note": "Coming soon, TODO, TBD, work in progress, under construction" },
                { "name": "Excessive length (>2000 lines)", "penalty": -2 },
                { "name": "Badge abuse (>15 badges)", "penalty": -2 },
                { "name": "No code blocks", "penalty": -2 },
                { "name": "Duplicate title (H1 = repo name)", "penalty": -1, "note": "First heading is H1 (>3 chars)" },
                { "name": "Missing alt text on images", "penalty": -1 },
                { "name": "All-caps headers", "penalty": -1, "note": ">50% of headers are ALL CAPS" }
            ]
        },
        "compiled_features": {
            "deep": cfg!(feature = "deep"),
            "links": cfg!(feature = "links"),
            "multi_lang": cfg!(feature = "multi-lang")
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_negotiates_supported_version() {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "antigravity", "version": "1.0.0" }
            }
        })
        .to_string();

        let resp_str = handle_json_rpc_line(&req).expect("initialize must respond");
        let resp: Value = serde_json::from_str(&resp_str).unwrap();

        assert_eq!(resp["id"], 1);
        assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(resp["result"]["serverInfo"]["name"], "banger-readme");
    }

    #[test]
    fn notifications_return_no_response() {
        let notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        })
        .to_string();

        assert!(handle_json_rpc_line(&notif).is_none());
    }

    #[test]
    fn tools_list_exposes_expected_tools() {
        let req = json!({
            "jsonrpc": "2.0",
            "id": "list-1",
            "method": "tools/list"
        })
        .to_string();

        let resp_str = handle_json_rpc_line(&req).unwrap();
        let resp: Value = serde_json::from_str(&resp_str).unwrap();
        let tools = resp["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();

        assert_eq!(names, vec!["score_readme", "score_draft", "get_rubric"]);
    }

    #[test]
    fn score_draft_returns_score_and_recommendations() {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "score_draft",
                "arguments": {
                    "markdown": "**demo** is a fast CLI tool for checking README quality.\n\n## Features\n\n- Fast checks\n\n```bash\ndemo score .\n```\n",
                    "threshold": 80
                }
            }
        })
        .to_string();

        let resp_str = handle_json_rpc_line(&req).unwrap();
        let resp: Value = serde_json::from_str(&resp_str).unwrap();
        let result = &resp["result"];

        assert_eq!(result["isError"], false);
        assert!(result["structuredContent"]["score"].as_f64().unwrap() > 0.0);
        assert!(
            result["structuredContent"]["top_recommendations"]
                .as_array()
                .unwrap()
                .len()
                <= 5
        );
    }

    #[test]
    fn score_readme_handles_missing_target_gracefully() {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "score_readme",
                "arguments": {
                    "target": "/nonexistent/path/README.md"
                }
            }
        })
        .to_string();

        let resp_str = handle_json_rpc_line(&req).unwrap();
        let resp: Value = serde_json::from_str(&resp_str).unwrap();
        assert_eq!(resp["result"]["isError"], true);
    }

    #[test]
    fn get_rubric_returns_all_categories() {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "get_rubric",
                "arguments": {}
            }
        })
        .to_string();

        let resp_str = handle_json_rpc_line(&req).unwrap();
        let resp: Value = serde_json::from_str(&resp_str).unwrap();
        let categories = resp["result"]["structuredContent"]["categories"]
            .as_array()
            .unwrap();
        assert_eq!(categories.len(), 6);
    }
}
