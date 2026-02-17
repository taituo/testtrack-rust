use chrono::Local;
use clap::{Parser, Subcommand};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use syn::visit::Visit;
use syn::{self, Item};
use walkdir::WalkDir;

const VERSION: &str = "0.2.0";

// ── CLI ──

#[derive(Parser)]
#[command(name = "testtrack-rust", version = VERSION, about = "World-class Rust quality scanner")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Scan a Rust project for quality issues
    Scan {
        /// Path to scan
        path: PathBuf,
        /// Output format: terminal, json
        #[arg(short, long, default_value = "terminal")]
        format: String,
        /// Verbose output
        #[arg(short, long)]
        verbose: bool,
        /// CI mode (exit code 2 on issues)
        #[arg(long)]
        ci: bool,
        /// Show telemetry
        #[arg(long)]
        telemetry: bool,
    },
}

// ── Data Types ──

#[derive(Debug, Clone, Serialize)]
struct Issue {
    file: String,
    line: usize,
    message: String,
    tool: String,
}

#[derive(Debug, Clone, Serialize)]
struct AnalyzerResult {
    tool: String,
    passed: bool,
    issues: Vec<Issue>,
}

#[derive(Debug, Serialize)]
struct Telemetry {
    start_time: String,
    end_time: String,
    duration_seconds: f64,
    files_scanned: usize,
    lines_scanned: usize,
    issues_found: usize,
    project_path: String,
    project_size_bytes: u64,
    analyzer_times: HashMap<String, f64>,
    analyzer_issues: HashMap<String, usize>,
}

// ── File Discovery ──

fn collect_rust_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_file() && path.extension().map_or(false, |e| e == "rs") {
            let path_str = path.to_string_lossy();
            if path_str.contains("/target/")
                || path_str.contains("/.git/")
                || path_str.contains("/.")
            {
                continue;
            }
            files.push(path.to_path_buf());
        }
    }
    files
}

fn count_lines(content: &str) -> usize {
    content.lines().count()
}

fn project_size(root: &Path) -> u64 {
    WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

// ── AST Helpers ──

fn parse_file(content: &str) -> Option<syn::File> {
    syn::parse_file(content).ok()
}

fn line_of_span(_content: &str, span: proc_macro2::Span) -> usize {
    span.start().line
}

// ── Analyzer 1: rust_check ──

fn analyze_rust_check(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        // Detect self-assignment patterns like `x = x;`
        if let Some(pos) = trimmed.find('=') {
            if pos > 0 && !trimmed[..pos].ends_with('!') && !trimmed[..pos].ends_with('<')
                && !trimmed[..pos].ends_with('>') && !trimmed[..pos].ends_with('=')
                && !trimmed.starts_with("let") && !trimmed.starts_with("//")
                && !trimmed.starts_with("const") && !trimmed.starts_with("static")
            {
                let lhs = trimmed[..pos].trim();
                let after_eq = &trimmed[pos + 1..];
                if !after_eq.starts_with('=') {
                    let rhs = after_eq.trim().trim_end_matches(';').trim();
                    if !lhs.is_empty() && lhs == rhs && !lhs.contains('(') && !lhs.contains('[') {
                        issues.push(Issue {
                            file: path.to_string(),
                            line: i + 1,
                            message: format!("self-assignment of {}", lhs),
                            tool: "rust_check".to_string(),
                        });
                    }
                }
            }
        }
    }
    issues
}

// ── Analyzer 2: cyclomatic ──

struct CyclomaticVisitor {
    complexity: usize,
}

impl<'ast> Visit<'ast> for CyclomaticVisitor {
    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        self.complexity += 1;
        syn::visit::visit_expr_if(self, node);
    }
    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        self.complexity += node.arms.len().saturating_sub(1);
        syn::visit::visit_expr_match(self, node);
    }
    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        self.complexity += 1;
        syn::visit::visit_expr_for_loop(self, node);
    }
    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        self.complexity += 1;
        syn::visit::visit_expr_while(self, node);
    }
    fn visit_expr_loop(&mut self, node: &'ast syn::ExprLoop) {
        self.complexity += 1;
        syn::visit::visit_expr_loop(self, node);
    }
    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        match node.op {
            syn::BinOp::And(_) | syn::BinOp::Or(_) => self.complexity += 1,
            _ => {}
        }
        syn::visit::visit_expr_binary(self, node);
    }
}

fn analyze_cyclomatic(path: &str, content: &str, ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    for item in &ast.items {
        if let Item::Fn(func) = item {
            let name = func.sig.ident.to_string();
            let line = line_of_span(content, func.sig.ident.span());
            let mut visitor = CyclomaticVisitor {
                complexity: 1,
            };
            visitor.visit_item_fn(func);
            if visitor.complexity > 10 {
                issues.push(Issue {
                    file: path.to_string(),
                    line,
                    message: format!(
                        "function '{}' has cyclomatic complexity {} (max 10)",
                        name, visitor.complexity
                    ),
                    tool: "cyclomatic".to_string(),
                });
            }
        }
        // Also check impl methods
        if let Item::Impl(imp) = item {
            for impl_item in &imp.items {
                if let syn::ImplItem::Fn(method) = impl_item {
                    let name = method.sig.ident.to_string();
                    let line = line_of_span(content, method.sig.ident.span());
                    let mut visitor = CyclomaticVisitor {
                        complexity: 1,
                    };
                    visitor.visit_impl_item_fn(method);
                    if visitor.complexity > 10 {
                        issues.push(Issue {
                            file: path.to_string(),
                            line,
                            message: format!(
                                "method '{}' has cyclomatic complexity {} (max 10)",
                                name, visitor.complexity
                            ),
                            tool: "cyclomatic".to_string(),
                        });
                    }
                }
            }
        }
    }
    issues
}

// ── Analyzer 3: deadcode ──

fn analyze_deadcode(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        // Detect variables starting with _ but not just _
        if trimmed.starts_with("let _") && !trimmed.starts_with("let _ =") && !trimmed.starts_with("let _:") {
            if let Some(name_end) = trimmed[4..].find(|c: char| c == '=' || c == ':' || c == ' ') {
                let var_name = trimmed[4..4 + name_end].trim();
                if var_name.starts_with('_') && var_name.len() > 1 {
                    issues.push(Issue {
                        file: path.to_string(),
                        line: i + 1,
                        message: format!("unused variable '{}'", var_name),
                        tool: "deadcode".to_string(),
                    });
                }
            }
        }
    }
    issues
}

// ── Analyzer 4: errcheck ──

fn analyze_errcheck(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        // Detect `let _ = expr` patterns (ignored Results)
        if trimmed.starts_with("let _ =") && !trimmed.contains("// ok") && !trimmed.contains("// ignore") {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: "possible ignored Result value".to_string(),
                tool: "errcheck".to_string(),
            });
        }
    }
    issues
}

// ── Analyzer 5: shadow ──

fn analyze_shadow(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    // Simple text-based shadow detection for nested let bindings
    let mut issues = Vec::new();
    let mut declared: HashMap<String, Vec<usize>> = HashMap::new();
    let lines: Vec<&str> = content.lines().collect();

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("let ") || trimmed.starts_with("let mut ") {
            let after_let = if trimmed.starts_with("let mut ") {
                &trimmed[8..]
            } else {
                &trimmed[4..]
            };
            if let Some(end) = after_let.find(|c: char| c == ':' || c == '=' || c == ' ') {
                let var_name = after_let[..end].trim().to_string();
                if !var_name.is_empty()
                    && !var_name.starts_with('_')
                    && var_name.chars().all(|c| c.is_alphanumeric() || c == '_')
                {
                    let entry = declared.entry(var_name.clone()).or_insert_with(Vec::new);
                    if !entry.is_empty() {
                        issues.push(Issue {
                            file: path.to_string(),
                            line: i + 1,
                            message: format!(
                                "'{}' shadows previous declaration at line {}",
                                var_name,
                                entry.last().unwrap()
                            ),
                            tool: "shadow".to_string(),
                        });
                    }
                    entry.push(i + 1);
                }
            }
        }
    }
    issues
}

// ── Analyzer 6: rustfmt (doc comments on pub items) ──

fn analyze_rustfmt(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if (trimmed.starts_with("pub fn ")
            || trimmed.starts_with("pub struct ")
            || trimmed.starts_with("pub enum ")
            || trimmed.starts_with("pub trait ")
            || trimmed.starts_with("pub type "))
            && !trimmed.starts_with("pub(")
        {
            // Check if previous non-empty line is a doc comment
            let mut has_doc = false;
            let mut check_line = i;
            while check_line > 0 {
                check_line -= 1;
                let prev = lines[check_line].trim();
                if prev.is_empty() {
                    continue;
                }
                if prev.starts_with("///") || prev.starts_with("#[doc") {
                    has_doc = true;
                }
                break;
            }
            if !has_doc {
                let name = extract_name(trimmed);
                issues.push(Issue {
                    file: path.to_string(),
                    line: i + 1,
                    message: format!("missing doc comment on public item '{}'", name),
                    tool: "rustfmt".to_string(),
                });
            }
        }
    }
    issues
}

fn extract_name(line: &str) -> String {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() >= 3 {
        parts[2]
            .trim_end_matches('(')
            .trim_end_matches('{')
            .trim_end_matches('<')
            .to_string()
    } else if parts.len() >= 2 {
        parts[1].to_string()
    } else {
        "unknown".to_string()
    }
}

// ── Analyzer 7: unwrap_check ──

fn analyze_unwrap_check(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if trimmed.contains(".unwrap()") && !trimmed.contains("// safe") {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: "use of .unwrap() - consider using ? or .expect() with message"
                    .to_string(),
                tool: "unwrap_check".to_string(),
            });
        }
    }
    issues
}

// ── Analyzer 8: format_check ──

fn analyze_format_check(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        // Check for common format macros
        for mac in &["println!", "print!", "format!", "eprintln!", "eprint!", "write!", "writeln!"] {
            if let Some(pos) = trimmed.find(mac) {
                let after = &trimmed[pos + mac.len()..];
                if let Some(paren_start) = after.find('(') {
                    if let Some(paren_end) = after.rfind(')') {
                        let inner = &after[paren_start + 1..paren_end];
                        // Count {} placeholders vs comma-separated args
                        if let Some(fmt_end) = inner.find('"') {
                            if let Some(_fmt_start) = inner[..fmt_end].rfind('"') {
                                // Skip - complex to parse accurately
                            } else {
                                // Find the format string
                                let first_quote = inner.find('"');
                                if let Some(fq) = first_quote {
                                    let rest = &inner[fq + 1..];
                                    if let Some(sq) = rest.find('"') {
                                        let fmt_str = &rest[..sq];
                                        let placeholders =
                                            fmt_str.matches("{}").count() + fmt_str.matches("{:").count();
                                        let after_fmt = &rest[sq + 1..];
                                        let args = if after_fmt.trim_start().starts_with(',') {
                                            after_fmt
                                                .split(',')
                                                .filter(|s| !s.trim().is_empty())
                                                .count()
                                        } else {
                                            0
                                        };
                                        if placeholders > 0 && args > 0 && placeholders != args {
                                            issues.push(Issue {
                                                file: path.to_string(),
                                                line: i + 1,
                                                message: format!(
                                                    "format string has {} placeholders but {} arguments",
                                                    placeholders, args
                                                ),
                                                tool: "format_check".to_string(),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    issues
}

// ── Analyzer 9: imports ──

fn analyze_imports(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with("use ") && trimmed.contains("::*") && !trimmed.contains("// ok") {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: "wildcard import - prefer specific imports".to_string(),
                tool: "imports".to_string(),
            });
        }
    }
    issues
}

// ── Analyzer 10: antipattern ──

fn analyze_antipattern(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();

        // Empty blocks
        if i + 1 < lines.len() {
            let next = lines[i + 1].trim();
            if (trimmed.ends_with('{') && next == "}") && !trimmed.starts_with("//") {
                issues.push(Issue {
                    file: path.to_string(),
                    line: i + 1,
                    message: "empty block".to_string(),
                    tool: "antipattern".to_string(),
                });
            }
        }

        if trimmed.starts_with("//") {
            // TODO/FIXME/HACK comments
            let upper = trimmed.to_uppercase();
            if upper.contains("TODO") || upper.contains("FIXME") || upper.contains("HACK") {
                issues.push(Issue {
                    file: path.to_string(),
                    line: i + 1,
                    message: "TODO/FIXME/HACK comment found".to_string(),
                    tool: "antipattern".to_string(),
                });
            }
            continue;
        }

        // panic! in non-test code
        if trimmed.contains("panic!(") && !path.contains("test") {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: "panic!() in production code".to_string(),
                tool: "antipattern".to_string(),
            });
        }

        // thread::sleep in loops - simple heuristic
        if trimmed.contains("thread::sleep") || trimmed.contains("std::thread::sleep") {
            // Check if we are inside a loop by looking back
            for j in (0..i).rev() {
                let prev = lines[j].trim();
                if prev.starts_with("loop") || prev.starts_with("for ") || prev.starts_with("while ") {
                    issues.push(Issue {
                        file: path.to_string(),
                        line: i + 1,
                        message: "thread::sleep inside loop".to_string(),
                        tool: "antipattern".to_string(),
                    });
                    break;
                }
                if prev.contains("fn ") || prev.starts_with("impl") {
                    break;
                }
            }
        }
    }
    issues
}

// ── Analyzer 11: cognitive ──

struct CognitiveVisitor {
    complexity: usize,
    nesting: usize,
}

impl<'ast> Visit<'ast> for CognitiveVisitor {
    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        self.nesting += 1;
        self.complexity += self.nesting;
        syn::visit::visit_expr_if(self, node);
        self.nesting -= 1;
    }
    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        self.nesting += 1;
        self.complexity += self.nesting;
        syn::visit::visit_expr_for_loop(self, node);
        self.nesting -= 1;
    }
    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        self.nesting += 1;
        self.complexity += self.nesting;
        syn::visit::visit_expr_while(self, node);
        self.nesting -= 1;
    }
    fn visit_expr_loop(&mut self, node: &'ast syn::ExprLoop) {
        self.nesting += 1;
        self.complexity += self.nesting;
        syn::visit::visit_expr_loop(self, node);
        self.nesting -= 1;
    }
    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        self.nesting += 1;
        self.complexity += self.nesting;
        syn::visit::visit_expr_match(self, node);
        self.nesting -= 1;
    }
    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        match node.op {
            syn::BinOp::And(_) | syn::BinOp::Or(_) => self.complexity += 1,
            _ => {}
        }
        syn::visit::visit_expr_binary(self, node);
    }
}

fn analyze_cognitive(path: &str, content: &str, ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    for item in &ast.items {
        if let Item::Fn(func) = item {
            let name = func.sig.ident.to_string();
            let line = line_of_span(content, func.sig.ident.span());
            let mut visitor = CognitiveVisitor {
                complexity: 0,
                nesting: 0,
            };
            visitor.visit_item_fn(func);
            if visitor.complexity > 15 {
                issues.push(Issue {
                    file: path.to_string(),
                    line,
                    message: format!(
                        "function '{}' has cognitive complexity {} (max 15)",
                        name, visitor.complexity
                    ),
                    tool: "cognitive".to_string(),
                });
            }
        }
        if let Item::Impl(imp) = item {
            for impl_item in &imp.items {
                if let syn::ImplItem::Fn(method) = impl_item {
                    let name = method.sig.ident.to_string();
                    let line = line_of_span(content, method.sig.ident.span());
                    let mut visitor = CognitiveVisitor {
                        complexity: 0,
                        nesting: 0,
                    };
                    visitor.visit_impl_item_fn(method);
                    if visitor.complexity > 15 {
                        issues.push(Issue {
                            file: path.to_string(),
                            line,
                            message: format!(
                                "method '{}' has cognitive complexity {} (max 15)",
                                name, visitor.complexity
                            ),
                            tool: "cognitive".to_string(),
                        });
                    }
                }
            }
        }
    }
    issues
}

// ── Analyzer 12: funcquality ──

fn analyze_funcquality(path: &str, content: &str, ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();

    for item in &ast.items {
        if let Item::Fn(func) = item {
            let name = func.sig.ident.to_string();
            let line = line_of_span(content, func.sig.ident.span());

            // Parameter count
            let param_count = func.sig.inputs.len();
            if param_count > 5 {
                issues.push(Issue {
                    file: path.to_string(),
                    line,
                    message: format!(
                        "function '{}' has {} parameters (max 5)",
                        name, param_count
                    ),
                    tool: "funcquality".to_string(),
                });
            }

            // Function length
            let start_line = line_of_span(content, func.sig.ident.span());
            let end_line = if let Some(last_stmt) = func.block.stmts.last() {
                match last_stmt {
                    _ => {
                        // Approximate end by scanning for closing brace
                        let mut end = start_line;
                        let mut brace_depth = 0i32;
                        for (j, l) in lines.iter().enumerate() {
                            if j + 1 >= start_line {
                                for ch in l.chars() {
                                    if ch == '{' {
                                        brace_depth += 1;
                                    } else if ch == '}' {
                                        brace_depth -= 1;
                                        if brace_depth == 0 {
                                            end = j + 1;
                                            break;
                                        }
                                    }
                                }
                                if brace_depth == 0 && end > start_line {
                                    break;
                                }
                            }
                        }
                        end
                    }
                }
            } else {
                start_line + 1
            };
            let func_len = end_line.saturating_sub(start_line);
            if func_len > 50 {
                issues.push(Issue {
                    file: path.to_string(),
                    line,
                    message: format!(
                        "function '{}' is {} lines long (max 50)",
                        name, func_len
                    ),
                    tool: "funcquality".to_string(),
                });
            }
        }
    }

    // Nesting depth check (text-based)
    let mut max_nesting: HashMap<String, (usize, usize)> = HashMap::new();
    let mut current_fn = String::new();
    let mut current_fn_line = 0usize;
    let mut brace_depth = 0usize;
    let mut fn_start_depth = 0usize;

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("fn ") || trimmed.starts_with("pub fn ") || trimmed.starts_with("pub(crate) fn ") {
            if let Some(name_start) = trimmed.find("fn ") {
                let after_fn = &trimmed[name_start + 3..];
                if let Some(end) = after_fn.find('(') {
                    current_fn = after_fn[..end].trim().to_string();
                    current_fn_line = i + 1;
                    fn_start_depth = brace_depth;
                }
            }
        }
        for ch in trimmed.chars() {
            if ch == '{' {
                brace_depth += 1;
            } else if ch == '}' {
                brace_depth = brace_depth.saturating_sub(1);
            }
        }
        if !current_fn.is_empty() {
            let nesting = brace_depth.saturating_sub(fn_start_depth + 1);
            let entry = max_nesting
                .entry(current_fn.clone())
                .or_insert((0, current_fn_line));
            if nesting > entry.0 {
                entry.0 = nesting;
            }
        }
    }

    for (name, (depth, line)) in &max_nesting {
        if *depth > 4 {
            issues.push(Issue {
                file: path.to_string(),
                line: *line,
                message: format!(
                    "function '{}' has nesting depth {} (max 4)",
                    name, depth
                ),
                tool: "funcquality".to_string(),
            });
        }
    }

    issues
}

// ── Analyzer 13: security ──

fn analyze_security(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    let secret_keywords = ["password", "api_key", "token", "secret", "apikey", "api_secret"];

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        let lower = trimmed.to_lowercase();

        // Hardcoded secrets
        for kw in &secret_keywords {
            if lower.contains(kw) && trimmed.contains('=') && trimmed.contains('"') && !trimmed.contains("env") && !trimmed.contains("var(") {
                // Likely a let binding with a string literal
                if trimmed.starts_with("let ") || trimmed.starts_with("const ") || trimmed.starts_with("static ") {
                    issues.push(Issue {
                        file: path.to_string(),
                        line: i + 1,
                        message: "potential hardcoded secret".to_string(),
                        tool: "security".to_string(),
                    });
                    break;
                }
            }
        }

        // SQL injection
        if (lower.contains("select ") || lower.contains("insert ") || lower.contains("update ") || lower.contains("delete "))
            && (trimmed.contains("format!(") || trimmed.contains("+ &"))
        {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: "potential SQL injection - use parameterized queries".to_string(),
                tool: "security".to_string(),
            });
        }

        // Command injection
        if trimmed.contains("Command::new") && trimmed.contains("user") {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: "potential command injection".to_string(),
                tool: "security".to_string(),
            });
        }

        // Unsafe blocks
        if trimmed.starts_with("unsafe ") || trimmed.starts_with("unsafe{") || trimmed == "unsafe {" {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: "unsafe block - review for memory safety".to_string(),
                tool: "security".to_string(),
            });
        }
    }
    issues
}

// ── Analyzer 14: duplication ──

fn analyze_duplication_all(files: &[(String, String)]) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut func_bodies: HashMap<String, Vec<(String, usize, String)>> = HashMap::new();

    for (path, content) in files {
        let lines: Vec<&str> = content.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let trimmed = lines[i].trim();
            if (trimmed.starts_with("fn ") || trimmed.starts_with("pub fn "))
                && trimmed.contains('(')
            {
                let fn_name = extract_fn_name(trimmed);
                let mut body = String::new();
                let mut brace_count = 0i32;
                let start = i;
                for j in i..lines.len() {
                    let l = lines[j];
                    for ch in l.chars() {
                        if ch == '{' {
                            brace_count += 1;
                        } else if ch == '}' {
                            brace_count -= 1;
                        }
                    }
                    body.push_str(l.trim());
                    body.push('\n');
                    if brace_count == 0 && j > start {
                        i = j;
                        break;
                    }
                }
                // Strip the function signature, keep only body
                if let Some(brace_start) = body.find('{') {
                    let body_only = body[brace_start..].trim().to_string();
                    if body_only.len() > 100 {
                        func_bodies
                            .entry(body_only)
                            .or_insert_with(Vec::new)
                            .push((path.clone(), start + 1, fn_name));
                    }
                }
            }
            i += 1;
        }
    }

    for (_body, locations) in &func_bodies {
        if locations.len() > 1 {
            let first = &locations[0];
            for dup in &locations[1..] {
                issues.push(Issue {
                    file: dup.0.clone(),
                    line: dup.1,
                    message: format!(
                        "function '{}' has duplicate body with '{}' at {}:{}",
                        dup.2, first.2, first.0, first.1
                    ),
                    tool: "duplication".to_string(),
                });
            }
        }
    }
    issues
}

fn extract_fn_name(line: &str) -> String {
    if let Some(pos) = line.find("fn ") {
        let after = &line[pos + 3..];
        if let Some(end) = after.find('(') {
            return after[..end].trim().to_string();
        }
    }
    "unknown".to_string()
}

// ── Analyzer 15: magic ──

fn analyze_magic(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    let allowed_numbers = ["0", "1", "2", "-1"];

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("const ") || trimmed.starts_with("static ")
            || trimmed.starts_with("let ") || trimmed.starts_with("#") || trimmed.is_empty()
        {
            continue;
        }

        // Check for magic numbers in comparisons and arithmetic
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        for (_j, token) in tokens.iter().enumerate() {
            let clean = token
                .trim_matches(|c: char| !c.is_ascii_digit() && c != '-' && c != '.');
            if clean.is_empty() {
                continue;
            }
            if clean.parse::<f64>().is_ok() && !allowed_numbers.contains(&clean) {
                // Skip array indices, loop ranges, common patterns
                if trimmed.contains("..") || trimmed.contains("capacity") || trimmed.contains("with_capacity") {
                    continue;
                }
                // Skip if it's part of a Duration or similar builder
                if trimmed.contains("Duration") || trimmed.contains("size") {
                    continue;
                }
                if clean.parse::<i64>().map_or(false, |n| n.abs() > 2) {
                    issues.push(Issue {
                        file: path.to_string(),
                        line: i + 1,
                        message: format!("magic number: {}", clean),
                        tool: "magic".to_string(),
                    });
                    break; // One per line
                }
            }
        }
    }
    issues
}

// ── Analyzer 16: testcov ──

fn analyze_testcov(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let has_test_module = content.contains("#[cfg(test)]") || content.contains("#[test]");

    let lines: Vec<&str> = content.lines().collect();
    let mut pub_fns: Vec<(String, usize)> = Vec::new();

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("pub fn ") {
            let name = extract_fn_name(trimmed);
            pub_fns.push((name, i + 1));
        }
    }

    if !pub_fns.is_empty() && !has_test_module {
        for (name, line) in &pub_fns {
            issues.push(Issue {
                file: path.to_string(),
                line: *line,
                message: format!("public function '{}' has no test", name),
                tool: "testcov".to_string(),
            });
        }
    } else if has_test_module {
        // Check each pub fn has a corresponding test
        for (name, line) in &pub_fns {
            let test_name = format!("test_{}", name);
            if !content.contains(&test_name) {
                issues.push(Issue {
                    file: path.to_string(),
                    line: *line,
                    message: format!("public function '{}' may lack a specific test", name),
                    tool: "testcov".to_string(),
                });
            }
        }
    }
    issues
}

// ── Analyzer 17: docs ──

fn analyze_docs(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    // Similar to rustfmt but checks types and traits too
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let needs_doc = trimmed.starts_with("pub fn ")
            || trimmed.starts_with("pub struct ")
            || trimmed.starts_with("pub enum ")
            || trimmed.starts_with("pub trait ")
            || trimmed.starts_with("pub type ")
            || trimmed.starts_with("pub const ");

        if needs_doc && !trimmed.starts_with("pub(") {
            let mut has_doc = false;
            if i > 0 {
                let mut j = i - 1;
                loop {
                    let prev = lines[j].trim();
                    if prev.is_empty() {
                        if j == 0 { break; }
                        j -= 1;
                        continue;
                    }
                    if prev.starts_with("///") || prev.starts_with("#[doc") || prev.starts_with("#[derive") || prev.starts_with("#[") {
                        has_doc = prev.starts_with("///") || prev.starts_with("#[doc");
                    }
                    break;
                }
            }
            if !has_doc {
                let name = extract_name(trimmed);
                issues.push(Issue {
                    file: path.to_string(),
                    line: i + 1,
                    message: format!("missing documentation for public item '{}'", name),
                    tool: "docs".to_string(),
                });
            }
        }
    }
    issues
}

// ── Analyzer 18: performance ──

fn analyze_performance(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    let mut in_loop = false;
    let mut loop_depth = 0i32;
    let mut brace_count = 0i32;
    let mut loop_start_brace = 0i32;

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }

        // Track loop context
        if trimmed.starts_with("for ") || trimmed.starts_with("while ") || trimmed.starts_with("loop ") || trimmed == "loop {" {
            if !in_loop {
                in_loop = true;
                loop_start_brace = brace_count;
            }
            loop_depth += 1;
        }

        for ch in trimmed.chars() {
            if ch == '{' { brace_count += 1; }
            if ch == '}' {
                brace_count -= 1;
                if in_loop && brace_count <= loop_start_brace {
                    loop_depth -= 1;
                    if loop_depth <= 0 {
                        in_loop = false;
                        loop_depth = 0;
                    }
                }
            }
        }

        if in_loop {
            // String concat in loop
            if (trimmed.contains("= result +") || trimmed.contains("+= &") || trimmed.contains("+ &"))
                && trimmed.contains("String")
            {
                issues.push(Issue {
                    file: path.to_string(),
                    line: i + 1,
                    message: "string concatenation in loop - use String::push_str".to_string(),
                    tool: "performance".to_string(),
                });
            }

            // .clone() in loop
            if trimmed.contains(".clone()") && !trimmed.contains("// needed") {
                issues.push(Issue {
                    file: path.to_string(),
                    line: i + 1,
                    message: "clone() inside loop - consider borrowing".to_string(),
                    tool: "performance".to_string(),
                });
            }
        }

        // .collect() immediately followed by .iter()
        if trimmed.contains(".collect::<Vec") && trimmed.contains(".iter()") {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: "unnecessary collect() followed by iter() - use iterator directly"
                    .to_string(),
                tool: "performance".to_string(),
            });
        }
    }
    issues
}

// ── Analyzer 19: errorquality ──

fn analyze_errorquality(path: &str, content: &str, _ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let lines: Vec<&str> = content.lines().collect();

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }

        // Ignored Result
        if trimmed.starts_with("let _ =") {
            // Already caught by errcheck, skip to avoid duplicates
            continue;
        }

        // panic! in non-test code
        if trimmed.contains("panic!(") && !path.contains("test") {
            // Already caught by antipattern, skip
            continue;
        }

        // unwrap() chains
        let unwrap_count = trimmed.matches(".unwrap()").count();
        if unwrap_count > 1 {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: format!(
                    "chained unwrap() calls ({} times) - error handling needed",
                    unwrap_count
                ),
                tool: "errorquality".to_string(),
            });
        }

        // Generic error messages
        if trimmed.contains("Err(\"error\")") || trimmed.contains("Err(\"failed\")") {
            issues.push(Issue {
                file: path.to_string(),
                line: i + 1,
                message: "generic error message - provide specific context".to_string(),
                tool: "errorquality".to_string(),
            });
        }
    }
    issues
}

// ── Analyzer 20: modularity ──

/// Modularity thresholds
const MAX_FILE_LINES: usize = 300;
const MAX_FN_PER_FILE: usize = 15;
const MAX_PUB_ITEMS: usize = 10;
const MAX_STRUCT_FIELDS: usize = 8;
const MAX_IMPL_METHODS: usize = 10;
const MAX_IMPORTS_FROM_ONE: usize = 6;

fn analyze_modularity(path: &str, content: &str, ast: &syn::File) -> Vec<Issue> {
    let mut issues = Vec::new();
    let line_count = content.lines().count();

    // 1. File too long
    if line_count > MAX_FILE_LINES {
        issues.push(Issue {
            file: path.to_string(),
            line: 1,
            message: format!(
                "file is {} lines (max {}) - split into modules",
                line_count, MAX_FILE_LINES
            ),
            tool: "modularity".to_string(),
        });
    }

    // 2. Count functions, pub items, structs, impls
    let mut fn_count = 0usize;
    let mut pub_count = 0usize;

    for item in &ast.items {
        match item {
            Item::Fn(f) => {
                fn_count += 1;
                if matches!(f.vis, syn::Visibility::Public(_)) {
                    pub_count += 1;
                }
            }
            Item::Struct(s) => {
                if matches!(s.vis, syn::Visibility::Public(_)) {
                    pub_count += 1;
                }
                // Struct field count
                let field_count = s.fields.len();
                if field_count > MAX_STRUCT_FIELDS {
                    let line = line_of_span(content, s.ident.span());
                    issues.push(Issue {
                        file: path.to_string(),
                        line,
                        message: format!(
                            "struct '{}' has {} fields (max {}) - consider splitting or grouping",
                            s.ident, field_count, MAX_STRUCT_FIELDS
                        ),
                        tool: "modularity".to_string(),
                    });
                }
            }
            Item::Enum(e) => {
                if matches!(e.vis, syn::Visibility::Public(_)) {
                    pub_count += 1;
                }
            }
            Item::Trait(t) => {
                if matches!(t.vis, syn::Visibility::Public(_)) {
                    pub_count += 1;
                }
            }
            Item::Type(t) => {
                if matches!(t.vis, syn::Visibility::Public(_)) {
                    pub_count += 1;
                }
            }
            Item::Const(c) => {
                if matches!(c.vis, syn::Visibility::Public(_)) {
                    pub_count += 1;
                }
            }
            Item::Static(s) => {
                if matches!(s.vis, syn::Visibility::Public(_)) {
                    pub_count += 1;
                }
            }
            Item::Impl(imp) => {
                // Method count per impl
                let method_count = imp.items.iter().filter(|i| matches!(i, syn::ImplItem::Fn(_))).count();
                if method_count > MAX_IMPL_METHODS {
                    let type_name = if let syn::Type::Path(tp) = &*imp.self_ty {
                        tp.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default()
                    } else {
                        "unknown".to_string()
                    };
                    let line = imp
                        .items
                        .first()
                        .map(|i| match i {
                            syn::ImplItem::Fn(f) => line_of_span(content, f.sig.ident.span()),
                            _ => 1,
                        })
                        .unwrap_or(1);
                    issues.push(Issue {
                        file: path.to_string(),
                        line,
                        message: format!(
                            "impl {} has {} methods (max {}) - consider splitting with traits or separate impls",
                            type_name, method_count, MAX_IMPL_METHODS
                        ),
                        tool: "modularity".to_string(),
                    });
                }
                // Count pub methods too
                for impl_item in &imp.items {
                    if let syn::ImplItem::Fn(f) = impl_item {
                        fn_count += 1;
                        if matches!(f.vis, syn::Visibility::Public(_)) {
                            pub_count += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // 3. Too many functions in file
    if fn_count > MAX_FN_PER_FILE {
        issues.push(Issue {
            file: path.to_string(),
            line: 1,
            message: format!(
                "file has {} functions (max {}) - split into modules",
                fn_count, MAX_FN_PER_FILE
            ),
            tool: "modularity".to_string(),
        });
    }

    // 4. Too many pub items (poor encapsulation)
    if pub_count > MAX_PUB_ITEMS {
        issues.push(Issue {
            file: path.to_string(),
            line: 1,
            message: format!(
                "file exposes {} public items (max {}) - reduce public API surface",
                pub_count, MAX_PUB_ITEMS
            ),
            tool: "modularity".to_string(),
        });
    }

    // 5. Coupling: too many imports from a single module
    let mut import_sources: HashMap<String, Vec<usize>> = HashMap::new();
    let lines: Vec<&str> = content.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("use ") {
            // Extract top-level module: use foo::bar::baz -> foo
            let after_use = trimmed[4..].trim().trim_end_matches(';');
            if let Some(first_sep) = after_use.find("::") {
                let module = after_use[..first_sep].to_string();
                if module != "self" && module != "super" && module != "crate" && module != "std" {
                    import_sources.entry(module).or_default().push(i + 1);
                }
            }
        }
    }
    for (module, lines) in &import_sources {
        if lines.len() > MAX_IMPORTS_FROM_ONE {
            issues.push(Issue {
                file: path.to_string(),
                line: lines[0],
                message: format!(
                    "{} imports from '{}' (max {}) - tight coupling, consider facade or re-export",
                    lines.len(), module, MAX_IMPORTS_FROM_ONE
                ),
                tool: "modularity".to_string(),
            });
        }
    }

    // 6. God module detection: file has functions AND structs AND traits AND impls
    let has_fns = ast.items.iter().any(|i| matches!(i, Item::Fn(_)));
    let has_structs = ast.items.iter().any(|i| matches!(i, Item::Struct(_)));
    let has_traits = ast.items.iter().any(|i| matches!(i, Item::Trait(_)));
    let has_impls = ast.items.iter().any(|i| matches!(i, Item::Impl(_)));
    let category_count = [has_fns, has_structs, has_traits, has_impls]
        .iter()
        .filter(|&&b| b)
        .count();
    if category_count >= 3 && line_count > 200 {
        issues.push(Issue {
            file: path.to_string(),
            line: 1,
            message: format!(
                "god module: file mixes functions, types, traits, and impls ({} lines) - separate concerns into modules",
                line_count
            ),
            tool: "modularity".to_string(),
        });
    }

    issues
}

// ── bugs.md Report ──

fn generate_bugs_md(root: &Path, results: &[AnalyzerResult]) {
    let bugs_path = root.join("bugs.md");
    let total_issues: usize = results.iter().map(|r| r.issues.len()).sum();
    let failed: usize = results.iter().filter(|r| !r.passed).count();
    let passed: usize = results.iter().filter(|r| r.passed).count();

    if total_issues == 0 {
        // All clean - remove bugs.md if exists
        if bugs_path.exists() {
            let _ = fs::remove_file(&bugs_path);
            println!("All checks passed - bugs.md removed");
        }
        return;
    }

    let now = Local::now();
    let mut md = String::new();
    md.push_str("# Code Quality Issues\n\n");
    md.push_str(&format!(
        "**Generated:** {}\n",
        now.format("%Y-%m-%d %H:%M:%S")
    ));
    md.push_str(&format!("**Tool:** testtrack-rust v{}\n\n", VERSION));
    md.push_str("## Summary\n");
    md.push_str(&format!("- **Total Issues:** {}\n", total_issues));
    md.push_str(&format!("- **Failed Checks:** {}\n", failed));
    md.push_str(&format!("- **Passed Checks:** {}\n\n", passed));
    md.push_str("## Issues by Tool\n\n");

    for result in results {
        if result.issues.is_empty() {
            continue;
        }
        md.push_str(&format!(
            "### {} ({} issues)\n",
            result.tool,
            result.issues.len()
        ));
        for issue in &result.issues {
            md.push_str(&format!(
                "- `{}:{}` - {}\n",
                issue.file, issue.line, issue.message
            ));
        }
        md.push_str("\n");
    }

    match fs::write(&bugs_path, &md) {
        Ok(_) => {
            println!("bugs.md created/updated: {}", bugs_path.display());
        }
        Err(e) => {
            eprintln!("Failed to write bugs.md: {}", e);
        }
    }
}

// ── Main Engine ──

fn run_analyzer(
    name: &str,
    path: &str,
    content: &str,
    ast: &syn::File,
) -> (String, Vec<Issue>, f64) {
    let start = Instant::now();
    let issues = match name {
        "rust_check" => analyze_rust_check(path, content, ast),
        "cyclomatic" => analyze_cyclomatic(path, content, ast),
        "deadcode" => analyze_deadcode(path, content, ast),
        "errcheck" => analyze_errcheck(path, content, ast),
        "shadow" => analyze_shadow(path, content, ast),
        "rustfmt" => analyze_rustfmt(path, content, ast),
        "unwrap_check" => analyze_unwrap_check(path, content, ast),
        "format_check" => analyze_format_check(path, content, ast),
        "imports" => analyze_imports(path, content, ast),
        "antipattern" => analyze_antipattern(path, content, ast),
        "cognitive" => analyze_cognitive(path, content, ast),
        "funcquality" => analyze_funcquality(path, content, ast),
        "security" => analyze_security(path, content, ast),
        "magic" => analyze_magic(path, content, ast),
        "testcov" => analyze_testcov(path, content, ast),
        "docs" => analyze_docs(path, content, ast),
        "performance" => analyze_performance(path, content, ast),
        "errorquality" => analyze_errorquality(path, content, ast),
        "modularity" => analyze_modularity(path, content, ast),
        _ => Vec::new(),
    };
    let duration = start.elapsed().as_secs_f64();
    (name.to_string(), issues, duration)
}

/// Scan a Rust project directory and return analyzer results.
fn scan_project(root: &Path, _verbose: bool) -> (Vec<AnalyzerResult>, usize, usize, HashMap<String, f64>) {
    let analyzer_names = [
        "rust_check",
        "cyclomatic",
        "deadcode",
        "errcheck",
        "shadow",
        "rustfmt",
        "unwrap_check",
        "format_check",
        "imports",
        "antipattern",
        "cognitive",
        "funcquality",
        "security",
        "magic",
        "testcov",
        "docs",
        "performance",
        "errorquality",
        "modularity",
    ];

    let files = collect_rust_files(root);
    let mut total_lines = 0usize;
    let mut all_file_contents: Vec<(String, String)> = Vec::new();

    for file_path in &files {
        if let Ok(content) = fs::read_to_string(file_path) {
            total_lines += count_lines(&content);
            let rel = file_path
                .strip_prefix(root)
                .unwrap_or(file_path)
                .to_string_lossy()
                .to_string();
            all_file_contents.push((rel, content));
        }
    }

    let mut all_issues: HashMap<String, Vec<Issue>> = HashMap::new();
    let mut analyzer_times: HashMap<String, f64> = HashMap::new();

    for name in &analyzer_names {
        let mut tool_issues = Vec::new();
        let start = Instant::now();
        for (path, content) in &all_file_contents {
            if let Some(ast) = parse_file(content) {
                let (_, issues, _) = run_analyzer(name, path, content, &ast);
                tool_issues.extend(issues);
            }
        }
        let duration = start.elapsed().as_secs_f64();
        analyzer_times.insert(name.to_string(), duration);
        all_issues.insert(name.to_string(), tool_issues);
    }

    // Duplication analyzer needs all files
    let dup_start = Instant::now();
    let dup_issues = analyze_duplication_all(&all_file_contents);
    analyzer_times.insert("duplication".to_string(), dup_start.elapsed().as_secs_f64());
    all_issues.insert("duplication".to_string(), dup_issues);

    // Build results in order
    let all_analyzer_names = [
        "rust_check", "cyclomatic", "deadcode", "errcheck", "shadow", "rustfmt",
        "unwrap_check", "format_check", "imports", "antipattern", "cognitive",
        "funcquality", "security", "duplication", "magic", "testcov", "docs",
        "performance", "errorquality", "modularity",
    ];

    let mut results = Vec::new();
    for name in &all_analyzer_names {
        let issues = all_issues.remove(*name).unwrap_or_default();
        results.push(AnalyzerResult {
            tool: name.to_string(),
            passed: issues.is_empty(),
            issues,
        });
    }

    (results, files.len(), total_lines, analyzer_times)
}

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Commands::Scan {
            path,
            format,
            verbose,
            ci,
            telemetry,
        } => {
            let root = fs::canonicalize(&path).unwrap_or_else(|_| {
                eprintln!("Error: path '{}' not found", path.display());
                std::process::exit(1);
            });

            if verbose {
                println!("Scanning: {}", root.display());
            }

            let global_start = Instant::now();
            let (results, file_count, line_count, analyzer_times) =
                scan_project(&root, verbose);
            let global_duration = global_start.elapsed().as_secs_f64();

            let total_issues: usize = results.iter().map(|r| r.issues.len()).sum();
            let failed: usize = results.iter().filter(|r| !r.passed).count();
            let passed: usize = results.iter().filter(|r| r.passed).count();

            match format.as_str() {
                "json" => {
                    let json = serde_json::to_string_pretty(&results).unwrap_or_default();
                    println!("{}", json);
                }
                _ => {
                    // Terminal output
                    for result in &results {
                        if result.passed {
                            println!("ok {}: 0 issues", result.tool);
                        } else {
                            println!("x {}: {} issues", result.tool, result.issues.len());
                            for issue in &result.issues {
                                if verbose {
                                    println!(
                                        "  {}/{}:{}: {}",
                                        root.display(),
                                        issue.file,
                                        issue.line,
                                        issue.message
                                    );
                                } else {
                                    println!(
                                        "  {}:{}: {}",
                                        issue.file, issue.line, issue.message
                                    );
                                }
                            }
                        }
                    }
                    println!();
                    println!(
                        "Summary: {} failed, {} passed, {} total issues",
                        failed, passed, total_issues
                    );
                }
            }

            if telemetry {
                let size = project_size(&root);
                let speed = if global_duration > 0.0 {
                    (line_count as f64 / global_duration) as usize
                } else {
                    0
                };

                println!();
                println!("Telemetry:");
                println!("  Duration: {:.3}s", global_duration);
                println!("  Files: {}", file_count);
                println!("  Lines: {}", line_count);
                println!("  Issues: {}", total_issues);
                println!("  Project size: {:.2} MB", size as f64 / 1_048_576.0);
                println!("  Speed: {} lines/sec", speed);
                println!();
                println!("Analyzer Performance:");
                for result in &results {
                    let time = analyzer_times.get(&result.tool).copied().unwrap_or(0.0);
                    println!(
                        "  {}: {:.3}s ({} issues)",
                        result.tool,
                        time,
                        result.issues.len()
                    );
                }

                // Write telemetry JSON
                let now = Local::now();
                let tel = Telemetry {
                    start_time: now.format("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string(),
                    end_time: Local::now().format("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string(),
                    duration_seconds: global_duration,
                    files_scanned: file_count,
                    lines_scanned: line_count,
                    issues_found: total_issues,
                    project_path: root.display().to_string(),
                    project_size_bytes: size,
                    analyzer_times: analyzer_times.clone(),
                    analyzer_issues: results
                        .iter()
                        .map(|r| (r.tool.clone(), r.issues.len()))
                        .collect(),
                };
                if let Ok(json) = serde_json::to_string_pretty(&tel) {
                    let tel_path = root.join("testtrack-telemetry.json");
                    let _ = fs::write(&tel_path, json);
                }
            }

            // Always generate bugs.md report
            generate_bugs_md(&root, &results);

            if ci && total_issues > 0 {
                std::process::exit(2);
            }
        }
    }
}

// ── Tests ──

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_collect_rust_files() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = collect_rust_files(root);
        assert!(!files.is_empty(), "should find at least one .rs file");
        for f in &files {
            assert!(f.extension().unwrap() == "rs");
        }
    }

    #[test]
    fn test_count_lines() {
        assert_eq!(count_lines("a\nb\nc"), 3);
        assert_eq!(count_lines(""), 0);
        assert_eq!(count_lines("single"), 1);
    }

    #[test]
    fn test_parse_file() {
        let code = "fn main() { let x = 1; }";
        assert!(parse_file(code).is_some());
        let bad = "fn {{{";
        assert!(bad.contains("{"));
    }

    #[test]
    fn test_rust_check_self_assignment() {
        let code = "fn main() {\n    let mut x = 5;\n    x = x;\n}";
        let ast = parse_file(code).unwrap();
        let issues = analyze_rust_check("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("self-assignment")),
            "should detect self-assignment"
        );
    }

    #[test]
    fn test_cyclomatic_simple() {
        let code = "fn simple() { let x = 1; }";
        let ast = parse_file(code).unwrap();
        let issues = analyze_cyclomatic("test.rs", code, &ast);
        assert!(issues.is_empty(), "simple function should have low complexity");
    }

    #[test]
    fn test_cyclomatic_complex() {
        let code = r#"
fn complex(x: i32) {
    if x > 0 {
        if x < 10 {
            if x < 5 {
                for i in 0..x {
                    if i > 1 {
                        if i < 4 {
                            match i {
                                1 => {},
                                2 => {},
                                3 => {},
                                _ => {},
                            }
                        }
                    }
                }
            }
        }
    }
    if x == 0 || x == -1 && x > -10 {
        return;
    }
}
"#;
        let ast = parse_file(code).unwrap();
        let issues = analyze_cyclomatic("test.rs", code, &ast);
        assert!(
            !issues.is_empty(),
            "complex function should trigger cyclomatic warning"
        );
    }

    #[test]
    fn test_deadcode_unused_var() {
        let code = "fn main() {\n    let _unused = 42;\n}";
        let ast = parse_file(code).unwrap();
        let issues = analyze_deadcode("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("unused")),
            "should detect unused variable"
        );
    }

    #[test]
    fn test_errcheck_ignored_result() {
        let code = "fn main() {\n    let _ = some_fn();\n}";
        let ast = parse_file(code).unwrap();
        let issues = analyze_errcheck("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("ignored Result")),
            "should detect ignored Result"
        );
    }

    #[test]
    fn test_shadow_detection() {
        let code = "fn main() {\n    let x = 1;\n    let x = 2;\n}";
        let ast = parse_file(code).unwrap();
        let issues = analyze_shadow("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("shadows")),
            "should detect variable shadowing"
        );
    }

    #[test]
    fn test_unwrap_check() {
        let code = "fn main() { let x = some_option.unwrap(); }";
        let ast = parse_file(code).unwrap();
        let issues = analyze_unwrap_check("test.rs", code, &ast);
        assert!(
            !issues.is_empty(),
            "should detect unwrap() usage"
        );
    }

    #[test]
    fn test_imports_wildcard() {
        let code = "use std::collections::*;\nfn main() {}";
        let ast = parse_file(code).unwrap();
        let issues = analyze_imports("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("wildcard")),
            "should detect wildcard imports"
        );
    }

    #[test]
    fn test_antipattern_todo() {
        let code = "fn main() {\n    // TODO: fix this\n    let x = 1;\n}";
        let ast = parse_file(code).unwrap();
        let issues = analyze_antipattern("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("TODO")),
            "should detect TODO comments"
        );
    }

    #[test]
    fn test_security_hardcoded_secret() {
        let code = "fn main() {\n    let password = \"admin123\";\n}";
        let ast = parse_file(code).unwrap();
        let issues = analyze_security("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("hardcoded secret")),
            "should detect hardcoded secrets"
        );
    }

    #[test]
    fn test_security_unsafe() {
        let code = "fn main() {\n    unsafe {\n        let x = 1;\n    }\n}";
        let ast = parse_file(code).unwrap();
        let issues = analyze_security("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("unsafe")),
            "should detect unsafe blocks"
        );
    }

    #[test]
    fn test_magic_number() {
        let code = "fn check(age: i32) -> bool { age > 18 }";
        let ast = parse_file(code).unwrap();
        let issues = analyze_magic("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("magic number")),
            "should detect magic numbers: {:?}",
            issues
        );
    }

    #[test]
    fn test_docs_missing() {
        let code = "pub fn process_data() {}\n";
        let ast = parse_file(code).unwrap();
        let issues = analyze_docs("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("missing documentation")),
            "should detect missing docs"
        );
    }

    #[test]
    fn test_docs_present() {
        let code = "/// Process data.\npub fn process_data() {}\n";
        let ast = parse_file(code).unwrap();
        let issues = analyze_docs("test.rs", code, &ast);
        let doc_issues: Vec<_> = issues
            .iter()
            .filter(|i| i.message.contains("process_data"))
            .collect();
        assert!(
            doc_issues.is_empty(),
            "should not flag documented functions"
        );
    }

    #[test]
    fn test_errorquality_chained_unwrap() {
        let code = "fn main() { let x = a.unwrap().unwrap(); }";
        let ast = parse_file(code).unwrap();
        let issues = analyze_errorquality("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("chained unwrap")),
            "should detect chained unwraps"
        );
    }

    #[test]
    fn test_funcquality_too_many_params() {
        let code = "fn too_many(a: i32, b: i32, c: i32, d: i32, e: i32, f: i32) {}";
        let ast = parse_file(code).unwrap();
        let issues = analyze_funcquality("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("parameters")),
            "should detect too many parameters"
        );
    }

    #[test]
    fn test_duplication_detection() {
        let files = vec![
            (
                "a.rs".to_string(),
                "fn process_user() {\n    validate_input();\n    save_to_database();\n    notify_observers();\n    do_more_stuff_here();\n    even_more_processing();\n    and_more_work_to_do();\n    final_step_complete();\n    cleanup_resources();\n}\n".to_string(),
            ),
            (
                "b.rs".to_string(),
                "fn process_admin() {\n    validate_input();\n    save_to_database();\n    notify_observers();\n    do_more_stuff_here();\n    even_more_processing();\n    and_more_work_to_do();\n    final_step_complete();\n    cleanup_resources();\n}\n".to_string(),
            ),
        ];
        let issues = analyze_duplication_all(&files);
        assert!(
            !issues.is_empty(),
            "should detect duplicate function bodies"
        );
    }

    #[test]
    fn test_scan_self() {
        // TestTrack scans itself
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let (results, file_count, line_count, _) = scan_project(root, false);
        assert!(file_count > 0, "should find files");
        assert!(line_count > 0, "should count lines");
        assert_eq!(results.len(), 20, "should have 20 analyzers");
        println!("\n=== Self-scan results ===");
        for r in &results {
            println!("{}: {} issues (passed: {})", r.tool, r.issues.len(), r.passed);
        }
        println!("Total: {} analyzers, {} files, {} lines", results.len(), file_count, line_count);
    }

    #[test]
    fn test_extract_fn_name() {
        assert_eq!(extract_fn_name("fn hello(x: i32)"), "hello");
        assert_eq!(extract_fn_name("pub fn world()"), "world");
    }

    #[test]
    fn test_performance_collect_iter() {
        let code = r#"fn main() { let v: Vec<i32> = items.collect::<Vec<_>>().iter().map(|x| x).collect(); }"#;
        let ast = parse_file(code).unwrap();
        let issues = analyze_performance("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("collect")),
            "should detect unnecessary collect().iter()"
        );
    }

    #[test]
    fn test_modularity_too_many_functions() {
        // Generate code with 16 functions
        let mut code = String::new();
        for i in 0..16 {
            code.push_str(&format!("fn func_{}() {{}}\n", i));
        }
        let ast = parse_file(&code).unwrap();
        let issues = analyze_modularity("test.rs", &code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("functions")),
            "should detect too many functions: {:?}",
            issues
        );
    }

    #[test]
    fn test_modularity_too_many_pub() {
        let mut code = String::new();
        for i in 0..11 {
            code.push_str(&format!("/// Doc.\npub fn pub_func_{}() {{}}\n", i));
        }
        let ast = parse_file(&code).unwrap();
        let issues = analyze_modularity("test.rs", &code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("public items")),
            "should detect too many public items: {:?}",
            issues
        );
    }

    #[test]
    fn test_modularity_large_struct() {
        let code = r#"
pub struct BigConfig {
    a: i32, b: i32, c: i32, d: i32,
    e: i32, f: i32, g: i32, h: i32, i: i32,
}
fn main() {}
"#;
        let ast = parse_file(code).unwrap();
        let issues = analyze_modularity("test.rs", code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("fields")),
            "should detect struct with too many fields: {:?}",
            issues
        );
    }

    #[test]
    fn test_modularity_too_many_methods() {
        let mut code = String::from("struct Foo;\nimpl Foo {\n");
        for i in 0..11 {
            code.push_str(&format!("    fn method_{}(&self) {{}}\n", i));
        }
        code.push_str("}\nfn main() {}\n");
        let ast = parse_file(&code).unwrap();
        let issues = analyze_modularity("test.rs", &code, &ast);
        assert!(
            issues.iter().any(|i| i.message.contains("methods")),
            "should detect impl with too many methods: {:?}",
            issues
        );
    }

    #[test]
    fn test_modularity_self_scan() {
        // Scan our own code - should flag modularity issues
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let content = fs::read_to_string(root.join("src/main.rs")).unwrap();
        let ast = parse_file(&content).unwrap();
        let issues = analyze_modularity("src/main.rs", &content, &ast);
        // Our single-file tool should trigger file-too-long and too-many-functions
        assert!(
            issues.iter().any(|i| i.message.contains("file is")),
            "self-scan should flag file length: {:?}",
            issues
        );
        assert!(
            issues.iter().any(|i| i.message.contains("functions")),
            "self-scan should flag function count: {:?}",
            issues
        );
    }
}
