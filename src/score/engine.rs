use crate::score::antipatterns;
use crate::score::content;
use crate::score::funnel;
use crate::score::hygiene;
use crate::score::image_heuristics;
#[cfg(feature = "deep")]
use crate::score::image_similarity;
#[cfg(feature = "links")]
use crate::score::link_check;
#[cfg(feature = "multi-lang")]
use crate::score::multi_lang;
use crate::score::report::ScoredReport;
use crate::score::rules;
use crate::score::text_quality;
use crate::score::visuals;
use anyhow::{Context, Result};
use std::path::Path;

/// Fetch README content from a URL or local path.
pub fn fetch_readme(target: &str) -> Result<(String, Option<String>)> {
    if target.starts_with("http://") || target.starts_with("https://") {
        // Fetch from URL
        let client = reqwest::blocking::Client::builder()
            .user_agent("rmb-readme-scorer/0.1")
            .build()
            .context("Failed to build HTTP client")?;

        let resp = client
            .get(target)
            .send()
            .context(format!("Failed to fetch URL: {target}"))?
            .error_for_status()
            .context(format!("HTTP error fetching URL: {target}"))?;

        let url = resp.url().to_string();
        let body = resp
            .text()
            .context(format!("Failed to read response body from {target}"))?;

        Ok((body, Some(url)))
    } else {
        // Read from local file
        let path = Path::new(target);
        let body = std::fs::read_to_string(path)
            .context(format!("Failed to read file: {}", path.display()))?;
        Ok((body, None))
    }
}

/// Find README in a directory.
pub fn find_readme(dir: &Path) -> Option<std::path::PathBuf> {
    for name in &["README.md", "README", "readme.md", "Readme.md", "README.MD"] {
        let path = dir.join(name);
        if path.exists() {
            return Some(path);
        }
    }
    None
}

/// Run the full scoring pipeline against a README.
pub fn score_readme(
    raw: &str,
    repo_dir: Option<&Path>,
    deep: bool,
    links: bool,
    multi_lang: bool,
) -> ScoredReport {
    let structure = content::parse_structure(raw);

    let content_result = content::analyze(&structure);
    let visual_result = visuals::analyze(&structure);
    let hygiene_result = hygiene::analyze(&structure, repo_dir);
    let funnel_result = funnel::analyze(&structure);
    let antipattern_result = antipatterns::analyze(&structure);
    let text_quality_result = text_quality::analyze(&structure);
    let image_heuristics_result = image_heuristics::analyze(&structure, repo_dir);

    // Image similarity is gated behind --deep
    let image_similarity_result = if deep {
        #[cfg(feature = "deep")]
        {
            Some(image_similarity::analyze(&structure, repo_dir))
        }
        #[cfg(not(feature = "deep"))]
        {
            None
        }
    } else {
        None
    };

    // Link checking is gated behind --links
    let link_check_result = if links {
        #[cfg(feature = "links")]
        {
            Some(link_check::analyze(&structure, repo_dir))
        }
        #[cfg(not(feature = "links"))]
        {
            None
        }
    } else {
        None
    };

    // Multi-language is gated behind --multi-lang
    let multi_lang_result = if multi_lang {
        #[cfg(feature = "multi-lang")]
        {
            Some(multi_lang::analyze(&structure, repo_dir))
        }
        #[cfg(not(feature = "multi-lang"))]
        {
            None
        }
    } else {
        None
    };

    #[allow(unused_mut)]
    let mut raw_score = content_result.score
        + visual_result.score
        + hygiene_result.score
        + funnel_result.score
        + text_quality_result.score
        + image_heuristics_result.score;

    #[cfg(feature = "deep")]
    if let Some(ref r) = image_similarity_result {
        raw_score += r.score;
    }

    #[cfg(feature = "links")]
    if let Some(ref r) = link_check_result {
        raw_score += r.score;
    }

    #[cfg(feature = "multi-lang")]
    if let Some(ref r) = multi_lang_result {
        raw_score += r.score;
    }
    let penalty = antipattern_result.penalty;
    let final_score = (raw_score - penalty).max(0.0);
    let (grade, label) = rules::grade(final_score);

    ScoredReport {
        score: final_score,
        grade: grade.to_string(),
        label: label.to_string(),
        content: content_result,
        visuals: visual_result,
        hygiene: hygiene_result,
        funnel: funnel_result,
        antipatterns: antipattern_result,
        text_quality: text_quality_result,
        image_heuristics: image_heuristics_result,
        image_similarity: image_similarity_result,
        link_check: link_check_result,
        multi_lang: multi_lang_result,
    }
}
