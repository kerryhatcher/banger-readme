/**
 * banger-readme — a Pi extension that makes the `rmb` README toolkit
 * first-class for Pi agents.
 *
 * The bundled banger-readme skill tells an agent to write a README, score it
 * with `rmb score`, and iterate until it reaches an A grade. On Pi that loop
 * benefits from native tooling:
 *
 *   • readme_score — runs `rmb score --json`, parses the report, and returns a
 *     compact, ranked summary instead of dumping 50+ checks into context.
 *   • readme_ask   — asks the user the companion-file / palette questions the
 *     skill relies on (the skill's `ask_user_question` is a Claude Code tool).
 *   • readme_svg   — generates a logo and header banner (plus dark-mode
 *     variants) from a palette, and prints the embed snippet.
 *   • /banger-readme — entry point that kicks off the workflow with a
 *     Pi-specific prompt.
 *
 * The extension also discovers the bundled skill via `resources_discover`, so
 * loading the extension alone is enough to get `/skill:banger-readme`.
 *
 * No runtime dependencies beyond the packages Pi provides. Load it with:
 *
 *   pi -e ./plugin/extensions/banger-readme.ts
 *
 * or copy it to `~/.pi/agent/extensions/` (see the repository README).
 */

import { existsSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { StringEnum } from "@earendil-works/pi-ai";
import {
	defineTool,
	withFileMutationQueue,
	type ExtensionAPI,
} from "@earendil-works/pi-coding-agent";
import { Text } from "@earendil-works/pi-tui";
import { Type } from "typebox";

const EXT_DIR = dirname(fileURLToPath(import.meta.url));
const A_GRADE = 80;

/* ------------------------------------------------------------------------- */
/* rmb report types                                                           */
/* ------------------------------------------------------------------------- */

interface Check {
	name: string;
	passed: boolean;
	points: number;
	max_points: number;
}

interface Category {
	score: number;
	max: number;
	checks: Check[];
}

interface AntipatternFinding {
	name: string;
	detected: boolean;
	penalty: number;
	detail: string;
}

interface AntipatternResult {
	penalty: number;
	max_penalty: number;
	findings: AntipatternFinding[];
}

interface ScoredReport {
	score: number;
	grade: string;
	label: string;
	content: Category;
	visuals: Category;
	hygiene: Category;
	funnel: Category;
	text_quality: Category;
	image_heuristics: Category;
	image_similarity?: Category | null;
	link_check?: Category | null;
	multi_lang?: Category | null;
	antipatterns: AntipatternResult;
}

interface Recommendation {
	name: string;
	missing: number;
	message: string;
}

interface ScoreDetails {
	score: number;
	grade: string;
	label: string;
	threshold: number;
	passed: boolean;
	top: Recommendation[];
	error?: string;
}

/* ------------------------------------------------------------------------- */
/* Locating and running rmb                                                   */
/* ------------------------------------------------------------------------- */

interface RmbCommand {
	command: string;
	prefix: string[];
	label: string;
}

interface ExecResult {
	stdout: string;
	stderr: string;
	code: number;
	killed: boolean;
	truncated: boolean;
}

interface ExecOptions {
	cwd?: string;
	timeout?: number;
	signal?: AbortSignal;
}

type ExecFn = (command: string, args: string[], options?: ExecOptions) => Promise<ExecResult>;

let cachedRmb: RmbCommand | null = null;
const featureCache = new Map<string, { deep: boolean; links: boolean; multiLang: boolean }>();

async function tryExec(
	exec: ExecFn,
	command: string,
	args: string[],
	options: ExecOptions = {},
): Promise<ExecResult | null> {
	try {
		return await exec(command, args, options);
	} catch {
		// Spawn failures (ENOENT, permissions, aborts) surface as thrown errors.
		return null;
	}
}

function rmbCandidates(cwd: string): RmbCommand[] {
	const home = homedir();
	const paths = [
		join(home, ".cargo", "bin", "rmb"),
		join(home, ".local", "bin", "rmb"),
		"/usr/local/bin/rmb",
		"/usr/bin/rmb",
		resolve(cwd, "target", "release", "rmb"),
		resolve(cwd, "target", "debug", "rmb"),
	];

	const candidates: RmbCommand[] = [];
	const envBin = process.env.RMB_BIN?.trim();
	if (envBin) candidates.push({ command: envBin, prefix: [], label: envBin });
	for (const path of paths) {
		if (existsSync(path)) candidates.push({ command: path, prefix: [], label: path });
	}
	candidates.push({ command: "rmb", prefix: [], label: "rmb (PATH)" });
	return candidates;
}

/**
 * Find a working `rmb`. Prefers `RMB_BIN`, then well-known install paths, then
 * PATH, and finally falls back to `cargo run` inside a banger-readme checkout.
 */
async function findRmb(exec: ExecFn, cwd: string, signal?: AbortSignal): Promise<RmbCommand | null> {
	if (cachedRmb) return cachedRmb;

	for (const candidate of rmbCandidates(cwd)) {
		const result = await tryExec(exec, candidate.command, [...candidate.prefix, "--version"], {
			timeout: 5000,
			signal,
		});
		if (result && result.code === 0) {
			cachedRmb = candidate;
			return candidate;
		}
	}

	// Fallback: we are inside the banger-readme source tree.
	const manifest = resolve(cwd, "Cargo.toml");
	if (existsSync(manifest)) {
		try {
			const manifestText = await readFile(manifest, "utf8");
			if (/name\s*=\s*"banger-readme"/.test(manifestText)) {
				const candidate: RmbCommand = {
					command: "cargo",
					prefix: ["run", "--quiet", "--bin", "rmb", "--"],
					label: "cargo run --bin rmb",
				};
				const result = await tryExec(exec, candidate.command, [...candidate.prefix, "--version"], {
					timeout: 180_000,
					signal,
				});
				if (result && result.code === 0) {
					cachedRmb = candidate;
					return candidate;
				}
			}
		} catch {
			// Ignore unreadable manifests.
		}
	}

	return null;
}

/** Feature-detect optional score flags so a plain build still works. */
async function detectFeatures(
	exec: ExecFn,
	rmb: RmbCommand,
	cwd: string,
	signal?: AbortSignal,
): Promise<{ deep: boolean; links: boolean; multiLang: boolean }> {
	const cached = featureCache.get(rmb.label);
	if (cached) return cached;

	const result = await tryExec(exec, rmb.command, [...rmb.prefix, "score", "--help"], {
		cwd,
		timeout: 10_000,
		signal,
	});
	const help = result ? `${result.stdout}\n${result.stderr}` : "";
	const features = {
		deep: help.includes("--deep"),
		links: help.includes("--links"),
		multiLang: help.includes("--multi-lang"),
	};
	featureCache.set(rmb.label, features);
	return features;
}

const INSTALL_HINT =
	"rmb was not found. Install it with `cargo install banger-readme` " +
	"(or set RMB_BIN to the binary path), then try again.";

/* ------------------------------------------------------------------------- */
/* Report parsing + summarization                                             */
/* ------------------------------------------------------------------------- */

function asNumber(value: unknown): number | null {
	return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function extractJson(text: string): unknown | null {
	const start = text.indexOf("{");
	if (start === -1) return null;
	let depth = 0;
	let inString = false;
	let escaped = false;
	for (let i = start; i < text.length; i++) {
		const ch = text[i];
		if (inString) {
			if (escaped) escaped = false;
			else if (ch === "\\") escaped = true;
			else if (ch === '"') inString = false;
			continue;
		}
		if (ch === '"') {
			inString = true;
			continue;
		}
		if (ch === "{") depth++;
		else if (ch === "}") {
			depth--;
			if (depth === 0) {
				try {
					return JSON.parse(text.slice(start, i + 1));
				} catch {
					return null;
				}
			}
		}
	}
	return null;
}

function parseReport(output: string): ScoredReport | null {
	let parsed: unknown = null;
	try {
		parsed = JSON.parse(output);
	} catch {
		parsed = extractJson(output);
	}
	if (!parsed || typeof parsed !== "object") return null;
	const report = parsed as Partial<ScoredReport>;
	if (asNumber(report.score) === null || typeof report.grade !== "string") return null;
	return report as ScoredReport;
}

const RECOMMENDATIONS: Record<string, string> = {
	"Logo/Banner": "Add a project logo or banner image at the top of your README.",
	Badges: "Add CI, version, and license badges for instant trust signals.",
	"One-liner": "Add a clear one-sentence description of what your project does.",
	"Demo GIF/Screenshot":
		"Add an animated GIF or screenshot showing the project in action — highest ROI change.",
	"Feature Highlights": "Add a bulleted list of key features that set your project apart.",
	"Quick Start": "Add copy-paste commands that get someone running in 60 seconds.",
	"Table of Contents": "Add a table of contents so long READMEs stay navigable.",
	'The "Why"': "Add a section explaining the problem the project solves.",
	Installation: "Add clear installation instructions covering every supported platform.",
	"Usage/Examples": "Add code examples showing real-world usage.",
	"API Reference": "Add an API reference section or link to full documentation.",
	Contributing: "Add a contributing section or link to CONTRIBUTING.md.",
	License: "Add a license section and a LICENSE file at the repository root.",
	Acknowledgements: "Credit contributors, inspirations, and prior art.",
	"Has logo image": "Add a logo image under 100px tall at the top.",
	"Badge organization": "Group badges in lines of at most five, separated by blank lines.",
	"Header hierarchy (no h4+)": "Restructure content to use at most three heading levels.",
	"Emoji in headers": "Add emoji to section headers for visual navigation.",
	"Image/GIF count (≥2)": "Add more screenshots or GIFs that demonstrate the project.",
	"Collapsible sections": "Use <details> tags for long content to keep the README scannable.",
	"Code syntax highlighting": "Add language identifiers to fenced code blocks.",
	"Link density": "Link to related projects, docs, and references.",
	"Dark/light mode support": "Add dark and light image variants with #gh-dark-mode-only and #gh-light-mode-only.",
	"Table usage": "Use markdown tables for platform support or comparisons.",
	"Line length discipline (≤80)": "Keep non-code lines under 80 characters.",
	"LICENSE file": "Add a LICENSE file to the repository root.",
	"CONTRIBUTING.md": "Add a CONTRIBUTING.md with development setup and PR guidelines.",
	"CODE_OF_CONDUCT.md": "Add a CODE_OF_CONDUCT.md (Contributor Covenant is the standard).",
	"SECURITY.md": "Add a SECURITY.md with vulnerability reporting instructions.",
	"CHANGELOG.md": "Add a CHANGELOG.md or use GitHub Releases for version history.",
	"CI badge present": "Add a CI status badge.",
	"Test mention": "Document how to run tests.",
	"Version badge": "Add a version badge (crates.io, npm, PyPI, or GitHub release).",
	"Support channels": "Document where users can get help.",
	"One-liner before installation": "Move the project description above installation.",
	"Demo before API docs": "Show a demo or screenshot before API details.",
	"Features before contributing": "List features before the contributing section.",
	"Quick start before detailed install": "Add a quick start before detailed install instructions.",
	"Install before usage": "Place installation before usage examples.",
	"License at bottom": "Move the license section to the end of the README.",
	"Readability grade (7–10)": "Simplify language — target a 7th–10th grade reading level.",
	"Cliché-free copy": "Replace clichés with specific, original language.",
	"Active voice (≤20% passive)": "Rewrite passive sentences in active voice.",
	"Positive/welcoming tone": "Use more positive, welcoming language.",
	"Sentence variety": "Vary sentence length and structure.",
	"Logo dimensions (≥128×128)": "Use a logo at least 128×128px for HiDPI displays.",
	"Banner width (≥1200px)": "Use a header banner at least 1200px wide.",
	"Image format optimized": "Use SVG for logos and PNG for screenshots; keep files under 1MB.",
	"Dark/light mode distinctiveness": "Adapt colors so dark and light variants actually differ.",
	"No placeholder images": "Replace placeholder images with real screenshots.",
	"No broken links": "Fix broken links — every URL should return 2xx.",
	"No excessive redirects": "Update redirected URLs to their final destinations.",
	"Valid anchor fragments": "Fix anchor links whose headings were renamed or removed.",
	"Translation readability": "Keep translated READMEs at an accessible reading level.",
	"Translation completeness": "Update translations when sections change.",
};

const CATEGORY_ORDER: Array<{ key: keyof ScoredReport; label: string }> = [
	{ key: "content", label: "Content Completeness" },
	{ key: "visuals", label: "Visual Design" },
	{ key: "hygiene", label: "Project Hygiene" },
	{ key: "funnel", label: "Cognitive Funneling" },
	{ key: "text_quality", label: "Text Quality" },
	{ key: "image_heuristics", label: "Image Heuristics" },
	{ key: "image_similarity", label: "Image Similarity" },
	{ key: "link_check", label: "Link Check" },
	{ key: "multi_lang", label: "Multi-Language" },
];

function isCategory(value: unknown): value is Category {
	return (
		!!value &&
		typeof value === "object" &&
		asNumber((value as Category).score) !== null &&
		asNumber((value as Category).max) !== null &&
		Array.isArray((value as Category).checks)
	);
}

function collectRecommendations(report: ScoredReport): Recommendation[] {
	const recs: Recommendation[] = [];
	for (const { key } of CATEGORY_ORDER) {
		const category = report[key];
		if (!isCategory(category)) continue;
		for (const check of category.checks) {
			if (check.passed && check.points >= check.max_points) continue;
			const missing = Math.max(0, Math.round((check.max_points - check.points) * 10) / 10);
			recs.push({
				name: check.name,
				missing,
				message: RECOMMENDATIONS[check.name] ?? "Review and improve this aspect of the README.",
			});
		}
	}
	for (const finding of report.antipatterns?.findings ?? []) {
		if (!finding.detected) continue;
		recs.push({
			name: finding.name,
			missing: finding.penalty,
			message: finding.detail || "Remove this anti-pattern.",
		});
	}
	recs.sort((a, b) => b.missing - a.missing);
	return recs;
}

function benchmarkPercentile(score: number): number {
	const benchmarks: Array<[number, number]> = [
		[85, 95],
		[75, 85],
		[68, 70],
		[62, 55],
		[55, 40],
		[50, 30],
		[45, 20],
		[38, 10],
		[30, 5],
		[20, 2],
	];
	for (const [benchScore, percentile] of benchmarks) {
		if (score >= benchScore) return percentile;
	}
	return 1;
}

function summarizeReport(report: ScoredReport, threshold: number, verbose: boolean): string {
	const lines: string[] = [];
	const top = Math.max(0, Math.round(100 - benchmarkPercentile(report.score)));
	lines.push(`README score: ${Math.round(report.score)}/100 [${report.grade}] — ${report.label}`);
	lines.push(`Top ${top}% of open source READMEs (target: ${threshold}+)`);
	lines.push("");

	for (const { key, label } of CATEGORY_ORDER) {
		const category = report[key];
		if (!isCategory(category) || category.max <= 0) continue;
		lines.push(`  ${label.padEnd(22)} ${Math.round(category.score)}/${Math.round(category.max)}`);
	}
	const penalty = report.antipatterns?.penalty ?? 0;
	if (penalty > 0) lines.push(`  ${"Anti-Patterns".padEnd(22)} −${Math.round(penalty)}`);

	if (verbose) {
		for (const { key, label } of CATEGORY_ORDER) {
			const category = report[key];
			if (!isCategory(category) || category.checks.length === 0) continue;
			lines.push("");
			lines.push(`${label}:`);
			for (const check of category.checks) {
				const mark = check.passed ? "PASS" : "FAIL";
				lines.push(`  [${mark}] ${check.name} (${check.points}/${check.max_points})`);
			}
		}
	}

	const recommendations = collectRecommendations(report).slice(0, 8);
	if (recommendations.length > 0) {
		lines.push("");
		lines.push("Biggest wins:");
		recommendations.forEach((rec, index) => {
			lines.push(`  ${index + 1}. ${rec.name} (+${rec.missing}) — ${rec.message}`);
		});
	}

	lines.push("");
	if (report.score >= threshold) {
		lines.push(`Target met (${Math.round(report.score)} ≥ ${threshold}). Nice work.`);
	} else {
		const gap = Math.max(0, Math.round(threshold - report.score));
		lines.push(`Fix the items above (+${gap} needed), then call readme_score again.`);
	}
	return lines.join("\n");
}

/* ------------------------------------------------------------------------- */
/* readme_score                                                               */
/* ------------------------------------------------------------------------- */

const ScoreParams = Type.Object({
	path: Type.Optional(
		Type.String({
			description:
				"Directory, README file, or URL to score. Defaults to the current directory.",
		}),
	),
	threshold: Type.Optional(
		Type.Integer({
			description: "Pass threshold. Default 80 (A grade).",
			minimum: 0,
			maximum: 100,
		}),
	),
	no_hygiene: Type.Optional(
		Type.Boolean({
			description: "Skip repository hygiene checks. Use for remote READMEs.",
		}),
	),
	deep: Type.Optional(
		Type.Boolean({ description: "Enable deep image-similarity analysis (if the build supports it)." }),
	),
	links: Type.Optional(
		Type.Boolean({ description: "Check for broken links (if the build supports it)." }),
	),
	multi_lang: Type.Optional(
		Type.Boolean({ description: "Score translated READMEs too (if the build supports it)." }),
	),
	verbose: Type.Optional(
		Type.Boolean({ description: "Include passing checks as well as failures. Default false." }),
	),
});

function normalizeTarget(path: string | undefined, cwd: string): string {
	const value = (path ?? ".").trim().replace(/^@/, "");
	if (value.startsWith("http://") || value.startsWith("https://")) return value;
	return resolve(cwd, value);
}

function createReadmeScore(pi: ExtensionAPI) {
	return defineTool({
	name: "readme_score",
	label: "README Score",
	description:
		"Score a README with the research-backed `rmb` scorer and return a compact, ranked report. " +
		"Use after every README revision until the score reaches the target grade. " +
		"Defaults to the current directory.",
	promptSnippet: "Score a README and rank the highest-impact fixes",
	promptGuidelines: [
		"Use readme_score after every meaningful README change instead of running `rmb score` through bash; it returns a ranked, token-efficient summary.",
		"Use readme_score's top recommendations to decide what to fix next, then score again until the target grade is reached.",
	],
	parameters: ScoreParams,
	async execute(_toolCallId, params, signal, onUpdate, ctx) {
		const threshold = params.threshold ?? A_GRADE;
		const emptyDetails: ScoreDetails = {
			score: 0,
			grade: "?",
			label: "",
			threshold,
			passed: false,
			top: [],
		};

		const rmb = await findRmb(
			(command, args, options) => pi.exec(command, args, options),
			ctx.cwd,
			signal,
		);
		if (!rmb) {
			return {
				content: [{ type: "text", text: INSTALL_HINT }],
				details: { ...emptyDetails, error: INSTALL_HINT },
				isError: true,
			};
		}

		ctx.ui.setStatus("banger-readme", "Scoring README…");
		try {
			const features = await detectFeatures(
				(command, args, options) => pi.exec(command, args, options),
				rmb,
				ctx.cwd,
				signal,
			);

			const target = normalizeTarget(params.path, ctx.cwd);
			const args = [...rmb.prefix, "score", target, "--json"];
			if (params.no_hygiene) args.push("--no-hygiene");
			const requested: string[] = [];
			if (params.deep && features.deep) {
				args.push("--deep");
				requested.push("deep");
			}
			if (params.links && features.links) {
				args.push("--links");
				requested.push("links");
			}
			if (params.multi_lang && features.multiLang) {
				args.push("--multi-lang");
				requested.push("multi-lang");
			}

			onUpdate?.({
				content: [{ type: "text", text: `Scoring ${target}…` }],
				details: { ...emptyDetails, label: "running" },
			});

			const result = await pi.exec(rmb.command, args, {
				cwd: ctx.cwd,
				timeout: 120_000,
				signal,
			});

			const report = parseReport(result.stdout);
			if (!report) {
				const detail = (result.stderr || result.stdout || "no output").trim().slice(0, 2000);
				const text = `Could not parse rmb output (exit ${result.code}).\n${detail}`;
				return {
					content: [{ type: "text", text }],
					details: { ...emptyDetails, error: text },
					isError: true,
				};
			}

			const details: ScoreDetails = {
				score: report.score,
				grade: report.grade,
				label: report.label,
				threshold,
				passed: report.score >= threshold,
				top: collectRecommendations(report).slice(0, 8),
			};

			let text = summarizeReport(report, threshold, params.verbose ?? false);
			if (features.deep || features.links || features.multiLang) {
				const skipped: string[] = [];
				if (params.deep && !features.deep) skipped.push("deep");
				if (params.links && !features.links) skipped.push("links");
				if (params.multi_lang && !features.multiLang) skipped.push("multi-lang");
				if (skipped.length > 0) {
					text += `\n\nNote: this rmb build does not support: ${skipped.join(", ")}.`;
				}
			}
			if (requested.length > 0) text += `\n(extra checks: ${requested.join(", ")})`;

			return {
				content: [{ type: "text", text }],
				details,
			};
		} finally {
			ctx.ui.setStatus("banger-readme", undefined);
		}
	},
	renderResult(result, _options, theme) {
		const details = result.details as ScoreDetails | undefined;
		if (details?.error) {
			return new Text(theme.fg("error", details.error), 0, 0);
		}
		if (!details) {
			const first = result.content[0];
			return new Text(first?.type === "text" ? first.text : "", 0, 0);
		}
		const color = details.passed ? "success" : "warning";
		const header =
			theme.fg(color, theme.bold(`${Math.round(details.score)}/100 [${details.grade}]`)) +
			theme.fg("muted", ` — ${details.label}`);
		const rows = [`${header}\n`];
		for (const rec of details.top) {
			rows.push(`  ${theme.fg("warning", `+${rec.missing}`)} ${rec.name}`);
		}
		return new Text(rows.join("\n"), 0, 0);
	},
	});
}

/* ------------------------------------------------------------------------- */
/* readme_ask                                                                 */
/* ------------------------------------------------------------------------- */

const AskOptionSchema = Type.Object({
	label: Type.String({ description: "Option label." }),
	description: Type.Optional(Type.String({ description: "One-line explanation of the option." })),
	preview: Type.Optional(Type.String({ description: "Extra detail, such as a color palette preview." })),
});

const AskQuestionSchema = Type.Object({
	header: Type.Optional(Type.String({ description: "Short tab/heading label, e.g. 'License'." })),
	question: Type.String({ description: "The question to ask." }),
	options: Type.Array(AskOptionSchema, {
		minItems: 1,
		description: "Options to choose from.",
	}),
	allow_other: Type.Optional(
		Type.Boolean({ description: "Offer a free-text 'Other' option. Default true." }),
	),
});

const AskParams = Type.Object({
	questions: Type.Array(AskQuestionSchema, {
		minItems: 1,
		description: "Questions to ask the user, shown one at a time.",
	}),
});

interface AskAnswer {
	header: string;
	question: string;
	answer: string;
	wasCustom: boolean;
}

const readmeAsk = defineTool({
	name: "readme_ask",
	label: "README Questions",
	description:
		"Ask the user one or more multiple-choice questions with optional descriptions. " +
		"Use this to collect the banger-readme decisions (license, contributing, code of conduct, " +
		"security, color palette) instead of guessing.",
	promptSnippet: "Ask the user README setup questions with options",
	promptGuidelines: [
		"Use readme_ask to collect README setup decisions (license, contributing guide, code of conduct, security policy, color palette) before writing files.",
	],
	parameters: AskParams,
	executionMode: "sequential",
	async execute(_toolCallId, params, _signal, _onUpdate, ctx) {
		const questions = params.questions;
		if (!ctx.hasUI) {
			const text = questions
				.map((question, index) => {
					const header = question.header ? `**${question.header}** — ` : "";
					const options = question.options
						.map((option) => `  - ${option.label}${option.description ? `: ${option.description}` : ""}`)
						.join("\n");
					return `${index + 1}. ${header}${question.question}\n${options}`;
				})
				.join("\n\n");
			return {
				content: [
					{
						type: "text",
						text: `No interactive UI is available. Ask the user these questions in your reply:\n\n${text}`,
					},
				],
				details: { answers: [] as AskAnswer[], interactive: false },
			};
		}

		const answers: AskAnswer[] = [];
		for (const question of questions) {
			const title = question.header ? `${question.header}: ${question.question}` : question.question;
			const labels = question.options.map((option) =>
				option.preview ? `${option.label} — ${option.preview}` : option.description ? `${option.label} — ${option.description}` : option.label,
			);
			const otherLabel = "Other… (type your own)";
			const allowOther = question.allow_other !== false;
			const choices = allowOther ? [...labels, otherLabel] : labels;

			const choice = await ctx.ui.select(title, choices);
			if (choice === undefined) {
				return {
					content: [
						{
							type: "text",
							text: `Question cancelled. Answers so far:\n${formatAnswers(answers)}`,
						},
					],
					details: { answers, interactive: true, cancelled: true },
				};
			}

			if (allowOther && choice === otherLabel) {
				const custom = await ctx.ui.input(question.question, "Type your answer");
				if (custom === undefined) {
					return {
						content: [
							{
								type: "text",
								text: `Question cancelled. Answers so far:\n${formatAnswers(answers)}`,
							},
						],
						details: { answers, interactive: true, cancelled: true },
					};
				}
				answers.push({
					header: question.header ?? "",
					question: question.question,
					answer: custom.trim() || "(no response)",
					wasCustom: true,
				});
			} else {
				const index = choices.indexOf(choice);
				const option = question.options[index] ?? question.options[0];
				answers.push({
					header: question.header ?? "",
					question: question.question,
					answer: option?.label ?? choice,
					wasCustom: false,
				});
			}
		}

		return {
			content: [{ type: "text", text: `Answers:\n${formatAnswers(answers)}` }],
			details: { answers, interactive: true },
		};
	},
	renderResult(result, _options, theme) {
		const details = result.details as { answers?: AskAnswer[]; cancelled?: boolean } | undefined;
		if (!details?.answers || details.answers.length === 0) {
			const first = result.content[0];
			return new Text(first?.type === "text" ? first.text : "", 0, 0);
		}
		const lines = details.answers.map(
			(answer) => `  ${theme.fg("muted", `${answer.header || "Q"}:`)} ${theme.fg("accent", answer.answer)}`,
		);
		if (details.cancelled) lines.push(theme.fg("warning", "  (cancelled early)"));
		return new Text(theme.fg("success", "✓ ") + lines.join("\n"), 0, 0);
	},
});

function formatAnswers(answers: AskAnswer[]): string {
	if (answers.length === 0) return "  (none)";
	return answers
		.map((answer) => `  - ${answer.header ? `${answer.header}: ` : ""}${answer.answer}`)
		.join("\n");
}

function contentToText(content: string | Array<{ type: string; text?: string }>): string {
	if (typeof content === "string") return content;
	return content
		.map((part) => (part.type === "text" ? part.text ?? "" : `[${part.type}]`))
		.join("\n");
}

/* ------------------------------------------------------------------------- */
/* readme_svg                                                                 */
/* ------------------------------------------------------------------------- */

interface Palette {
	primary: string;
	accent: string;
	dark: string;
	light: string;
	text: string;
	textDark: string;
}

const PALETTES: Record<string, Palette> = {
	"vibrant-tech": {
		primary: "#2563EB",
		accent: "#06B6D4",
		dark: "#1E3A5F",
		light: "#F0F9FF",
		text: "#0F172A",
		textDark: "#E2E8F0",
	},
	"warm-startup": {
		primary: "#F43F5E",
		accent: "#F59E0B",
		dark: "#1F2937",
		light: "#FFF7ED",
		text: "#1F2937",
		textDark: "#FFEDD5",
	},
	"forest-natural": {
		primary: "#059669",
		accent: "#0D9488",
		dark: "#064E3B",
		light: "#ECFDF5",
		text: "#064E3B",
		textDark: "#D1FAE5",
	},
	"midnight-minimal": {
		primary: "#4338CA",
		accent: "#475569",
		dark: "#0F172A",
		light: "#F8FAFC",
		text: "#0F172A",
		textDark: "#E2E8F0",
	},
};

const ICONS = ["terminal", "nodes", "box", "brackets", "bolt", "layers", "database", "wave"] as const;
type IconName = (typeof ICONS)[number];

function iconMark(icon: IconName, color: string): string {
	const stroke = `fill="none" stroke="${color}" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"`;
	switch (icon) {
		case "terminal":
			return [
				`<rect x="9" y="9" width="38" height="38" rx="9" ${stroke}/>`,
				`<path d="M18 23l7 7-7 7" ${stroke}/>`,
				`<path d="M30 37h9" ${stroke}/>`,
			].join("");
		case "nodes":
			return [
				`<circle cx="17" cy="18" r="5" ${stroke}/>`,
				`<circle cx="40" cy="20" r="5" ${stroke}/>`,
				`<circle cx="24" cy="40" r="5" ${stroke}/>`,
				`<path d="M21 15l15 3M19 22l4 14M38 24l-12 13" ${stroke}/>`,
			].join("");
		case "box":
			return [
				`<path d="M28 8l18 10v20L28 48 10 38V18z" ${stroke}/>`,
				`<path d="M28 8v20M28 28l18-10M28 28L10 18" ${stroke}/>`,
			].join("");
		case "brackets":
			return [
				`<path d="M22 11L9 28l13 17M34 11l13 17-13 17" ${stroke}/>`,
			].join("");
		case "bolt":
			return `<path d="M31 7L13 31h13l-3 18 19-25H28z" fill="${color}" stroke="none"/>`;
		case "layers":
			return [
				`<path d="M28 9l19 10-19 10L9 19z" ${stroke}/>`,
				`<path d="M9 29l19 10 19-10" ${stroke}/>`,
				`<path d="M9 39l19 10 19-10" ${stroke}/>`,
			].join("");
		case "database":
			return [
				`<ellipse cx="28" cy="14" rx="16" ry="6" ${stroke}/>`,
				`<path d="M12 14v24c0 3.3 7.2 6 16 6s16-2.7 16-6V14" ${stroke}/>`,
				`<path d="M12 26c0 3.3 7.2 6 16 6s16-2.7 16-6" ${stroke}/>`,
			].join("");
		case "wave":
			return `<path d="M8 28c5-15 11-15 16 0s11 15 16 0" ${stroke}/>`;
	}
}

function xmlEscape(value: string): string {
	return value
		.replace(/&/g, "&amp;")
		.replace(/</g, "&lt;")
		.replace(/>/g, "&gt;")
		.replace(/"/g, "&quot;")
		.replace(/'/g, "&apos;");
}

function logoId(name: string): string {
	return name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "") || "project";
}

function logoSvg(name: string, icon: IconName, palette: Palette, dark: boolean): string {
	const id = logoId(name);
	const text = dark ? palette.textDark : palette.text;
	const nameLength = Math.max(name.length, 4);
	const width = 84 + Math.round(nameLength * 17.5);
	const fontSize = 30;
	return [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} 64" width="${width}" height="64" role="img" aria-label="${xmlEscape(name)}">`,
		`  <defs>`,
		`    <linearGradient id="${id}-lg" x1="0" y1="0" x2="1" y2="1">`,
		`      <stop offset="0" stop-color="${palette.primary}"/>`,
		`      <stop offset="1" stop-color="${palette.accent}"/>`,
		`    </linearGradient>`,
		`  </defs>`,
		`  <rect x="4" y="4" width="56" height="56" rx="16" fill="url(#${id}-lg)"/>`,
		`  ${iconMark(icon, "#FFFFFF")}`,
		`  <text x="76" y="41" font-family="'Inter','Segoe UI',system-ui,-apple-system,sans-serif" font-size="${fontSize}" font-weight="700" fill="${text}">${xmlEscape(name)}</text>`,
		`</svg>`,
		"",
	].join("\n");
}

function headerSvg(
	name: string,
	tagline: string,
	icon: IconName,
	palette: Palette,
	dark: boolean,
): string {
	const id = logoId(name);
	const background = dark ? palette.dark : palette.light;
	const text = dark ? palette.textDark : palette.text;
	const muted = dark ? "#94A3B8" : "#475569";
	const panel = dark ? "rgba(255,255,255,0.06)" : "rgba(255,255,255,0.65)";
	const line = dark ? "rgba(255,255,255,0.10)" : "rgba(15,23,42,0.08)";
	return [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 300" width="1200" height="300" role="img" aria-label="${xmlEscape(name)}">`,
		`  <defs>`,
		`    <linearGradient id="${id}-bg" x1="0" y1="0" x2="1" y2="1">`,
		`      <stop offset="0" stop-color="${background}"/>`,
		`      <stop offset="1" stop-color="${dark ? palette.dark : "#FFFFFF"}"/>`,
		`    </linearGradient>`,
		`    <linearGradient id="${id}-brand" x1="0" y1="0" x2="1" y2="1">`,
		`      <stop offset="0" stop-color="${palette.primary}"/>`,
		`      <stop offset="1" stop-color="${palette.accent}"/>`,
		`    </linearGradient>`,
		`    <radialGradient id="${id}-glow" cx="0.18" cy="0.2" r="0.9">`,
		`      <stop offset="0" stop-color="${palette.accent}" stop-opacity="${dark ? "0.35" : "0.22"}"/>`,
		`      <stop offset="1" stop-color="${palette.accent}" stop-opacity="0"/>`,
		`    </radialGradient>`,
		`    <linearGradient id="${id}-fade" x1="0" y1="0" x2="0" y2="1">`,
		`      <stop offset="0" stop-color="${line}" stop-opacity="0"/>`,
		`      <stop offset="1" stop-color="${line}"/>`,
		`    </linearGradient>`,
		`  </defs>`,
		`  <rect width="1200" height="300" fill="url(#${id}-bg)"/>`,
		`  <rect width="1200" height="300" fill="url(#${id}-glow)"/>`,
		`  <g opacity="0.6">`,
		`    <path d="M0 60h1200M0 120h1200M0 180h1200M0 240h1200" stroke="${line}" stroke-width="1"/>`,
		`    <path d="M100 0v300M300 0v300M500 0v300M700 0v300M900 0v300M1100 0v300" stroke="${line}" stroke-width="1"/>`,
		`  </g>`,
		`  <g transform="translate(96 92)">`,
		`    <rect width="88" height="88" rx="22" fill="url(#${id}-brand)"/>`,
		`    <g transform="translate(16 16) scale(1.14)">${iconMark(icon, "#FFFFFF")}</g>`,
		`  </g>`,
		`  <text x="216" y="146" font-family="'Inter','Segoe UI',system-ui,-apple-system,sans-serif" font-size="58" font-weight="800" fill="${text}">${xmlEscape(name)}</text>`,
		`  <text x="216" y="188" font-family="'Inter','Segoe UI',system-ui,-apple-system,sans-serif" font-size="23" fill="${muted}">${xmlEscape(tagline)}</text>`,
		`  <rect x="96" y="232" width="120" height="6" rx="3" fill="url(#${id}-brand)"/>`,
		`  <rect x="228" y="232" width="40" height="6" rx="3" fill="${palette.accent}" opacity="0.6"/>`,
		`  <rect x="96" y="252" width="700" height="4" rx="2" fill="${panel}"/>`,
		`  <rect x="96" y="252" width="420" height="4" rx="2" fill="url(#${id}-fade)"/>`,
		`</svg>`,
		"",
	].join("\n");
}

const SvgParams = Type.Object({
	name: Type.String({ description: "Project name to render in the logo and header." }),
	tagline: Type.Optional(
		Type.String({ description: "Short tagline (under 80 characters) shown in the header." }),
	),
	palette: Type.Optional(
		StringEnum(["vibrant-tech", "warm-startup", "forest-natural", "midnight-minimal"] as const, {
			description: "Color palette. Default 'vibrant-tech'.",
		}),
	),
	icon: Type.Optional(
		StringEnum(ICONS, { description: "Logo mark. Default 'terminal'." }),
	),
	dir: Type.Optional(
		Type.String({ description: "Output directory for the SVGs. Default 'assets'." }),
	),
	write: Type.Optional(
		Type.Boolean({ description: "Write the SVG files. Default true; false returns markup only." }),
	),
	variants: Type.Optional(
		Type.Boolean({ description: "Also write dark-mode variants. Default true." }),
	),
});

interface SvgDetails {
	files: string[];
	name: string;
	palette: string;
	icon: string;
	snippet: string;
	error?: string;
}

const readmeSvg = defineTool({
	name: "readme_svg",
	label: "README SVG Assets",
	description:
		"Generate a cleaned-up SVG logo and header banner (with optional dark-mode variants) " +
		"for a README, and print the markdown embed snippet. Default output is assets/.",
	promptSnippet: "Generate logo/header SVGs for a README",
	promptGuidelines: [
		"Use readme_svg to generate the README logo and header banner, then use the returned embed snippet instead of hand-writing SVG markup.",
	],
	parameters: SvgParams,
	async execute(_toolCallId, params, _signal, _onUpdate, ctx) {
		const name = params.name.trim() || "Project";
		const tagline = (params.tagline ?? "").trim() || "Documentation for builders";
		const paletteName = (params.palette ?? "vibrant-tech") as string;
		const palette = PALETTES[paletteName] ?? PALETTES["vibrant-tech"];
		const icon = (params.icon ?? "terminal") as IconName;
		const dir = resolve(ctx.cwd, params.dir ?? "assets");
		const write = params.write !== false;
		const variants = params.variants !== false;

		const files: Record<string, string> = {
			"logo.svg": logoSvg(name, icon, palette, false),
			"header.svg": headerSvg(name, tagline, icon, palette, false),
		};
		if (variants) {
			files["logo-dark.svg"] = logoSvg(name, icon, palette, true);
			files["header-dark.svg"] = headerSvg(name, tagline, icon, palette, true);
		}

		const relative = (file: string) => {
			const base = params.dir ?? "assets";
			return base === "." ? file : `${base.replace(/\/$/, "")}/${file}`;
		};

		const snippet = [
			"<p align=\"center\">",
			"  <picture>",
			`    <source media="(prefers-color-scheme: dark)" srcset="${relative("header-dark.svg")}">`,
			`    <img src="${relative("header.svg")}" alt="${name}" width="100%">`,
			"  </picture>",
			"</p>",
			"",
			"<!-- or, for a compact logo: -->",
			"<p align=\"center\">",
			"  <picture>",
			`    <source media="(prefers-color-scheme: dark)" srcset="${relative("logo-dark.svg")}">`,
			`    <img src="${relative("logo.svg")}" alt="${name}" height="64">`,
			"  </picture>",
			"</p>",
		].join("\n");

		const written: string[] = [];
		if (write) {
			await mkdir(dir, { recursive: true });
			for (const [file, content] of Object.entries(files)) {
				const absolute = join(dir, file);
				await withFileMutationQueue(absolute, async () => {
					await writeFile(absolute, content, "utf8");
				});
				written.push(absolute);
			}
		}

		const text = write
			? [
					`Generated ${written.length} SVG file(s) in ${dir}:`,
					...written.map((file) => `  • ${file}`),
					"",
					"Embed snippet for README.md:",
					"",
					snippet,
				].join("\n")
			: ["SVG markup preview (nothing written):", "", ...Object.values(files)].join("\n");

		return {
			content: [{ type: "text", text }],
			details: {
				files: written,
				name,
				palette: paletteName,
				icon,
				snippet,
			} satisfies SvgDetails,
		};
	},
	renderResult(result, _options, theme) {
		const details = result.details as SvgDetails | undefined;
		if (!details) {
			const first = result.content[0];
			return new Text(first?.type === "text" ? first.text : "", 0, 0);
		}
		const lines = [`${theme.fg("success", "✓")} ${theme.fg("accent", details.name)} assets`];
		for (const file of details.files) lines.push(`  ${theme.fg("muted", file)}`);
		return new Text(lines.join("\n"), 0, 0);
	},
});

/* ------------------------------------------------------------------------- */
/* Workflow command                                                           */
/* ------------------------------------------------------------------------- */

type Mode = "analyze" | "create" | "improve" | "logo" | "score";

function buildWorkflowPrompt(mode: Mode): string {
	const intro = [
		"You are running the banger-readme workflow in this repository.",
		"",
		"Goal: a README that scores A (>= 80) with the rmb scorer, plus the visual assets and companion files that make it credible.",
		"",
		"Native tools:",
		"- readme_score({ path?, threshold?, no_hygiene?, deep?, links?, multi_lang?, verbose? }) — runs rmb and returns a ranked, token-efficient report. Call it after every meaningful README change until the score is >= 80.",
		"- readme_ask({ questions: [...] }) — ask the user the setup decisions (license, contributing, code of conduct, security, color palette) instead of guessing.",
		"- readme_svg({ name, tagline?, palette?, icon?, dir? }) — generate logo.svg and header.svg (with dark-mode variants) and print the embed snippet.",
		"",
		"Steps:",
		"1. Understand the repo before writing: read the existing README (if any), Cargo.toml/package.json/pyproject.toml/go.mod, the directory tree, and check for LICENSE/CONTRIBUTING.md/CODE_OF_CONDUCT.md/SECURITY.md.",
	];

	const byMode: Record<Mode, string[]> = {
		create: ["2. This is a from-scratch build: replace the README entirely."],
		improve: ["2. Improve the existing README iteratively; preserve its voice and factual claims."],
		logo: [
			"2. Only generate the SVG logo/header assets and print the embed snippet. Do not rewrite the README.",
		],
		score: ["2. Run readme_score now and report the result with the highest-impact fixes."],
		analyze: [
			"2. Run readme_score first to see where the README stands, then propose and apply the highest-impact improvements.",
		],
	};

	const tail = [
		"3. Use readme_ask to collect companion-file and palette decisions.",
		"4. Generate visual assets with readme_svg.",
		"5. Write the README using the 14-section cognitive funneling structure: logo/banner, badges, one-liner, demo, features, quick start, table of contents, the why, installation, usage, API reference, contributing, license, acknowledgements.",
		"6. Create any companion files the user asked for (LICENSE, CONTRIBUTING.md, CODE_OF_CONDUCT.md, SECURITY.md).",
		"7. Run readme_score, fix the highest-impact failures, and repeat until >= 80 or the remaining gaps need user input.",
		"8. Finish with the score summary and the list of files changed.",
		"",
		"Follow the banger-readme skill for content rules, visual rules, and anti-patterns. Prefer real commands and output over placeholder text. Keep non-code lines under 80 characters.",
	];

	return [...intro, ...byMode[mode], ...tail].join("\n");
}

function parseMode(args: string): { mode: Mode; rest: string } {
	const tokens = args.trim().split(/\s+/).filter(Boolean);
	let mode: Mode = "analyze";
	const rest: string[] = [];
	for (const token of tokens) {
		if (token === "--create") mode = "create";
		else if (token === "--improve") mode = "improve";
		else if (token === "--logo") mode = "logo";
		else if (token === "--score") mode = "score";
		else rest.push(token);
	}
	return { mode, rest: rest.join(" ") };
}

/* ------------------------------------------------------------------------- */
/* Skill discovery                                                            */
/* ------------------------------------------------------------------------- */

function bundledSkillPath(): string | undefined {
	const globalSkills = resolve(homedir(), ".pi", "agent", "skills");
	const candidates = [
		resolve(EXT_DIR, "..", "skills", "banger-readme"),
		resolve(EXT_DIR, "skills", "banger-readme"),
	];
	for (const candidate of candidates) {
		if (!existsSync(join(candidate, "SKILL.md"))) continue;
		// Do not duplicate a skill that Pi already auto-discovers from the global dir.
		if (candidate === globalSkills || candidate.startsWith(globalSkills + sep)) continue;
		return candidate;
	}
	return undefined;
}

/* ------------------------------------------------------------------------- */
/* Extension                                                                  */
/* ------------------------------------------------------------------------- */

export default function bangerReadme(pi: ExtensionAPI) {
	pi.registerTool(createReadmeScore(pi));
	pi.registerTool(readmeAsk);
	pi.registerTool(readmeSvg);

	pi.on("resources_discover", () => {
		const skill = bundledSkillPath();
		return skill ? { skillPaths: [skill] } : undefined;
	});

	pi.registerMessageRenderer("banger-readme-score", (message, { expanded }, theme) => {
		const details = message.details as ScoreDetails | undefined;
		if (!details) {
			return new Text(contentToText(message.content), 0, 0);
		}
		const color = details.passed ? "success" : "warning";
		let text =
			theme.fg(color, theme.bold(`README ${Math.round(details.score)}/100 [${details.grade}]`)) +
			theme.fg("muted", ` — ${details.label}`);
		if (expanded) {
			for (const rec of details.top) {
				text += `\n  ${theme.fg("warning", `+${rec.missing}`)} ${rec.name} — ${rec.message}`;
			}
		} else {
			text += `\n${theme.fg("dim", "(expand to see top fixes)")}`;
		}
		return new Text(text, 0, 0);
	});

	pi.registerCommand("banger-readme", {
		description:
			"Author or improve a high-scoring README (logo, badges, 14 sections) and iterate with rmb.",
		getArgumentCompletions: (prefix) => {
			const flags = ["--create", "--improve", "--logo", "--score"];
			const matches = flags.filter((flag) => flag.startsWith(prefix));
			return matches.length > 0 ? matches.map((value) => ({ value, label: value })) : null;
		},
		handler: async (args, ctx) => {
			const { mode } = parseMode(args);

			if (mode === "score") {
				const rmb = await findRmb(
					(command, cmdArgs, options) => pi.exec(command, cmdArgs, options),
					ctx.cwd,
				);
				if (!rmb) {
					ctx.ui.notify(INSTALL_HINT, "error");
					return;
				}
				const result = await pi.exec(
					rmb.command,
					[...rmb.prefix, "score", ctx.cwd, "--json"],
					{ cwd: ctx.cwd, timeout: 120_000 },
				);
				const report = parseReport(result.stdout);
				if (!report) {
					ctx.ui.notify("Could not parse rmb output.", "error");
					return;
				}
				const details: ScoreDetails = {
					score: report.score,
					grade: report.grade,
					label: report.label,
					threshold: A_GRADE,
					passed: report.score >= A_GRADE,
					top: collectRecommendations(report).slice(0, 8),
				};
				pi.sendMessage({
					customType: "banger-readme-score",
					content: summarizeReport(report, A_GRADE, false),
					display: true,
					details,
				});
				return;
			}

			pi.sendUserMessage(buildWorkflowPrompt(mode));
		},
	});
}
