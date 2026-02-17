# TestTrack-Rust Specification

**Version:** 0.2.0
**Date:** 2026-02-16
**Author:** TestTrack Team

## Overview

TestTrack-Rust is a **single-binary Rust quality scanner** with 19 embedded analyzers. Zero external dependencies, no containers, no Python/Node.js runtime required. Pure Rust implementation using `syn` AST parsing for world-class code quality analysis.

## Philosophy

- **Embedded Everything:** All analyzers run in-process, no external tool execution
- **Zero Dependencies:** Single optimized binary, runs anywhere
- **Fast:** 500k+ lines/sec scanning speed
- **World-Class:** 19 analyzers covering security, performance, quality, documentation
- **Developer-Friendly:** Clear output, CI-ready

## Architecture

```
testtrack-rust (optimized binary)
├── CLI (clap)
├── 19 Embedded Analyzers (syn AST)
├── Telemetry System
└── Multiple Output Formats (terminal, JSON, HTML, ASCII)
```

### Core Principles

1. **Pure Rust AST Analysis:** No regex hacks, proper syntax tree parsing via `syn`
2. **Parallel-Capable:** All analyzers can run concurrently
3. **Smart Filtering:** Skip target/, hidden dirs, test files where appropriate
4. **Incremental:** Fast enough for watch mode
5. **CI-First:** Exit codes, JSON output, telemetry for automation

## Analyzers (19 Total)

### Core Quality (12 Analyzers)

#### 1. rust_check
**Purpose:** Detect suspicious constructs
**Checks:**
- Self-assignments (x = x)
- Suspicious variable usage
- Common Rust mistakes

**Example:**
```rust
// BAD
let mut x = 5;
x = x;  // Self-assignment

// GOOD
let mut x = 5;
x = y;
```

#### 2. cyclomatic
**Purpose:** Cyclomatic complexity analysis
**Threshold:** Max 10
**Checks:**
- If/else branches
- Match arms
- For/while/loop loops
- Boolean operators (&&, ||)

**Example:**
```rust
// BAD - Complexity 13
fn process(x: i32) {
    if x > 0 {
        if x < 10 {
            for i in 0..x {
                if i % 2 == 0 {
                    // ... more nesting
                }
            }
        }
    }
}

// GOOD - Complexity 3
fn process(x: i32) {
    if !is_valid(x) {
        return;
    }
    process_valid(x);
}
```

#### 3. deadcode
**Purpose:** Detect unused variables
**Checks:**
- Variables starting with _ (except _)
- Assigned but never read
- Dead assignments

**Example:**
```rust
// BAD
fn main() {
    let _unused = 42;  // Unused variable
    let mut x = 10;
    x = 20;  // Dead assignment if x not used after
}

// GOOD
fn main() {
    let x = 10;
    println!("{}", x);  // Used
}
```

#### 4. errcheck
**Purpose:** Unchecked Result values
**Checks:**
- Result values that are silently discarded
- unwrap() usage on Result/Option
- Critical operations without error handling

**Example:**
```rust
// BAD
let _ = file.write_all(data);  // Error ignored
file.read_to_string(&mut buf).unwrap();  // Panic on error

// GOOD
file.write_all(data)?;  // Propagated
file.read_to_string(&mut buf)
    .map_err(|e| anyhow!("read failed: {}", e))?;
```

#### 5. shadow
**Purpose:** Variable shadowing detection
**Checks:**
- Variables that shadow outer scope
- Confusing redeclarations

**Example:**
```rust
// BAD
let x = 10;
if true {
    let x = 20;  // Shadows outer x
    println!("{}", x);
}

// GOOD
let x = 10;
if true {
    let y = 20;  // Different name
    println!("{}", y);
}
```

#### 6. rustfmt
**Purpose:** Code formatting and documentation
**Checks:**
- Missing doc comments on public functions/types
- Documentation style

**Example:**
```rust
// BAD
pub fn process_data() {}  // No doc comment

// GOOD
/// Handles incoming data processing.
pub fn process_data() {}
```

#### 7. unwrap_check
**Purpose:** Unwrap and panic detection
**Checks:**
- .unwrap() calls on Result/Option
- .expect() without descriptive messages
- Potential panic scenarios

**Example:**
```rust
// BAD
fn process(data: Option<&Data>) {
    let val = data.unwrap();  // Panics on None
}

// GOOD
fn process(data: Option<&Data>) -> Option<()> {
    let val = data?;
    // ...
    Some(())
}
```

#### 8. format_check
**Purpose:** Format string validation
**Checks:**
- Format arguments mismatch in println!, format!, etc.
- Unused format arguments

**Example:**
```rust
// BAD
println!("Name: {}, Age: {}", name);  // 2 placeholders, 1 arg

// GOOD
println!("Name: {}, Age: {}", name, age);
```

#### 9. imports
**Purpose:** Import statement quality
**Checks:**
- Wildcard imports (use module::*)
- Unused imports
- Import organization

**Example:**
```rust
// BAD
use std::collections::*;  // Wildcard import
use std::fs;  // Unused

// GOOD
use std::collections::HashMap;  // Specific
```

#### 10. antipattern
**Purpose:** Code smell detection
**Checks:**
- Empty blocks (if/else/match/loop)
- panic!() in library code
- thread::sleep in loops
- TODO/FIXME/HACK comments
- Unnecessary clone()

**Example:**
```rust
// BAD
if err.is_some() {
    // Empty block
}

loop {
    std::thread::sleep(Duration::from_secs(1));  // Sleep in loop
}

panic!("error");  // Panic in production

// TODO: fix this  // TODO comment

// GOOD
if let Some(err) = err {
    return Err(err);
}

tokio::time::sleep(Duration::from_secs(1)).await;

return Err(anyhow!("error"));
```

#### 11. cognitive
**Purpose:** Cognitive complexity analysis
**Threshold:** Max 15
**Checks:**
- Nested structures (each level adds to complexity)
- Control flow breaks
- Recursion

**Example:**
```rust
// BAD - Cognitive complexity 18
fn process(items: &[Item]) {
    for item in items {  // +1
        if item.valid {  // +2 (nested)
            for sub in &item.subs {  // +3 (nested)
                if sub.active {  // +4 (nested)
                    // ...
                }
            }
        }
    }
}

// GOOD - Cognitive complexity 5
fn process(items: &[Item]) {
    for item in items {  // +1
        process_item(item);  // Extract complexity
    }
}
```

#### 12. funcquality
**Purpose:** Function quality metrics
**Thresholds:**
- Max 50 lines per function
- Max 5 parameters
- Max 4 nesting levels

**Example:**
```rust
// BAD
fn process(a: i32, b: i32, c: i32, d: i32, e: i32, f: i32) -> Result<(i32, i32, i32)> {
    // 6 params
    if a > 0 {
        if b > 0 {
            if c > 0 {
                if d > 0 {
                    if e > 0 {  // Nesting depth 5
                        // ...
                    }
                }
            }
        }
    }
    // ... 60 lines ...
}

// GOOD
struct Config {
    a: i32, b: i32, c: i32, d: i32, e: i32, f: i32,
}

fn process(cfg: &Config) -> Result<()> {
    if !is_valid(cfg) {
        return Err(anyhow!("invalid"));
    }
    process_valid(cfg)
}
```

### World-Class (7 Analyzers)

#### 13. security
**Purpose:** Security vulnerability detection
**Checks:**
- Hardcoded secrets (password, api_key, token, secret)
- SQL injection patterns (string concatenation with SELECT/INSERT)
- Command injection (Command::new with user input)
- Unsafe blocks usage
- Path traversal risks

**Example:**
```rust
// BAD
let password = "admin123";  // Hardcoded secret
let query = format!("SELECT * FROM users WHERE id={}", user_input);  // SQL injection
Command::new("sh").arg("-c").arg(&user_input);  // Command injection
unsafe { ptr::read(addr) }  // Unsafe

// GOOD
let password = std::env::var("DB_PASSWORD")?;
sqlx::query("SELECT * FROM users WHERE id=?").bind(user_input);
// Validate and whitelist commands
```

#### 14. duplication
**Purpose:** Copy-paste code detection
**Checks:**
- Identical function bodies
- Duplicate code blocks (>100 chars)
- Refactoring opportunities

**Example:**
```rust
// BAD
fn process_user(u: &User) {
    validate(u);
    save(u);
    notify(u);
}

fn process_admin(a: &Admin) {  // Duplicate logic
    validate(a);
    save(a);
    notify(a);
}

// GOOD
fn process<T: Entity>(entity: &T) {  // Generic
    validate(entity);
    save(entity);
    notify(entity);
}
```

#### 15. magic
**Purpose:** Magic number/string detection
**Checks:**
- Numeric literals (except 0, 1, -1, 2)
- String literals (>5 chars)
- Hardcoded values that should be constants

**Example:**
```rust
// BAD
if age > 18 {  // Magic number
    status = "active";  // Magic string
}
let timeout = Duration::from_secs(30);  // Magic number

// GOOD
const MIN_AGE: u32 = 18;
const STATUS_ACTIVE: &str = "active";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

if age > MIN_AGE {
    status = STATUS_ACTIVE;
}
```

#### 16. testcov
**Purpose:** Test coverage analysis
**Checks:**
- Public functions without tests
- Missing test modules
- Test function existence for source files

**Example:**
```rust
// src/user.rs
pub fn process_user(u: &User) -> Result<()> {  // No test found
    Ok(())
}

// Missing:
// #[cfg(test)]
// mod tests {
//     #[test]
//     fn test_process_user() { ... }
// }

// GOOD
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_process_user() {
        // test implementation
    }
}
```

#### 17. docs
**Purpose:** Documentation quality
**Checks:**
- Public functions without doc comments
- Public types without documentation
- API documentation completeness

**Example:**
```rust
// BAD
pub struct User {  // No doc comment
    pub name: String,
}

pub fn new_user() -> User {  // No doc comment
    User { name: String::new() }
}

// GOOD
/// Represents a system user with authentication details.
pub struct User {
    pub name: String,
}

/// Creates a new User instance with default values.
pub fn new_user() -> User {
    User { name: String::new() }
}
```

#### 18. performance
**Purpose:** Performance anti-pattern detection
**Checks:**
- String concatenation with + in loops (use String::push_str or format!)
- Unnecessary .clone() calls
- .collect() followed by .iter() (unnecessary allocation)
- Box<dyn> in hot paths

**Example:**
```rust
// BAD
fn build_string(items: &[&str]) -> String {
    let mut result = String::new();
    for item in items {
        result = result + item;  // String concat in loop
    }
    result
}

fn process(data: &[Item]) {
    let cloned = data.to_vec();  // Unnecessary clone
    for item in cloned.iter() {
        // ...
    }
}

// GOOD
fn build_string(items: &[&str]) -> String {
    let mut result = String::with_capacity(items.iter().map(|s| s.len()).sum());
    for item in items {
        result.push_str(item);
    }
    result
}

fn process(data: &[Item]) {
    for item in data.iter() {
        // ...
    }
}
```

#### 19. errorquality
**Purpose:** Error handling quality
**Checks:**
- Ignored Results (let _ = ...)
- panic!() usage in library code
- unwrap() chains
- Generic error messages

**Example:**
```rust
// BAD
let _ = do_something();  // Ignored Result
do_something().unwrap();  // Panic on error
panic!("something went wrong");  // Panic

// GOOD
let result = do_something()
    .map_err(|e| anyhow!("failed to do something: {}", e))?;
```

## CLI Interface

### Commands

```bash
testtrack-rust [command] [flags]
```

#### scan
Scan a Rust project for quality issues.

```bash
testtrack-rust scan <path> [flags]
```

**Flags:**
- `-f, --format <string>` - Output format: terminal, json, html, ascii (default: terminal)
- `-v, --verbose` - Verbose output with all issues
- `--ci` - CI mode with exit codes (0=clean, 2=issues)
- `--fix` - Auto-fix issues where possible
- `--telemetry` - Show performance telemetry

**Examples:**
```bash
# Basic scan
testtrack-rust scan .

# Verbose with telemetry
testtrack-rust scan /path/to/project -v --telemetry

# CI mode
testtrack-rust scan . --ci

# JSON output
testtrack-rust scan . --format=json > results.json
```

#### version
Show version information.

```bash
testtrack-rust --version
```

## Output Formats

### Terminal (Default)

```
x rust_check: 1 issues
  main.rs:11: self-assignment of x
x security: 1 issues
  main.rs:32: Potential hardcoded secret
ok rustfmt: 0 issues

Summary: 2 failed, 1 passed, 2 total issues
```

### Verbose Terminal

```
Scanning: /path/to/project
x rust_check: 1 issues
  /path/to/project/main.rs:11: self-assignment of x
x security: 1 issues
  /path/to/project/main.rs:32: Potential hardcoded secret
ok rustfmt: 0 issues

Summary: 2 failed, 1 passed, 2 total issues
```

### JSON

```json
[
  {
    "tool": "rust_check",
    "passed": false,
    "issues": [
      {
        "file": "main.rs",
        "line": 11,
        "message": "self-assignment of x",
        "tool": "rust_check"
      }
    ]
  }
]
```

### Telemetry

```
Telemetry:
  Duration: 0.02s
  Files: 4
  Lines: 612
  Issues: 2
  Project size: 8.04 MB
  Speed: 26026 lines/sec

Analyzer Performance:
  rust_check: 0.001s (1 issues)
  security: 0.002s (1 issues)
  rustfmt: 0.001s (0 issues)
```

**JSON Output:** `testtrack-telemetry.json`

```json
{
  "start_time": "2026-02-16T22:10:09.339903+02:00",
  "end_time": "2026-02-16T22:10:09.363418+02:00",
  "duration_seconds": 0.023514625,
  "files_scanned": 4,
  "lines_scanned": 612,
  "issues_found": 2,
  "project_path": "/path/to/project",
  "project_size_bytes": 8435712,
  "analyzer_times": {
    "rust_check": 0.001325625,
    "security": 0.002,
    "rustfmt": 0.001067333
  },
  "analyzer_issues": {
    "rust_check": 1,
    "security": 1,
    "rustfmt": 0
  }
}
```

## Wrapper Script: testtrack-rust-report

Auto-creates/updates/removes `bugs.md` based on scan results.

### Usage

```bash
testtrack-rust-report <path>
```

### Behavior

**If issues found:**
- Creates/updates `bugs.md` in project root
- Shows issue count and file location

**If all clean:**
- Removes `bugs.md` if exists
- Shows success message

### Example

```bash
$ testtrack-rust-report ~/projects/myapp
Issues found - bugs.md created/updated
Report: /Users/user/projects/myapp/bugs.md

# After fixing
$ testtrack-rust-report ~/projects/myapp
All checks passed - bugs.md removed
```

### bugs.md Format

```markdown
# Code Quality Issues

**Generated:** 2026-02-16 22:10:09
**Tool:** testtrack-rust v0.2.0

## Summary
- **Total Issues:** 2
- **Failed Checks:** 2
- **Passed Checks:** 17

## Issues by Tool

### rust_check (1 issues)
- `main.rs:11` - self-assignment of x

### security (1 issues)
- `main.rs:32` - Potential hardcoded secret
```

## File Filtering

### Included
- `*.rs` files
- Regular directories

### Excluded
- `target/` directory
- Hidden directories (`.git`, `.vscode`, etc.)
- Non-Rust files

## Performance

### Benchmarks

| Project | Files | Lines | Duration | Speed |
|---------|-------|-------|----------|-------|
| testtrack-rust | 5 | 1,500 | 0.002s | 600k lines/sec |
| sample_project | 4 | 612 | 0.024s | 26k lines/sec |

### Optimization

- **Parallel AST parsing:** Each file parsed independently
- **Single-pass analysis:** All analyzers run in one walk
- **Smart caching:** Token positions cached per file
- **Minimal allocations:** Reuse AST nodes where possible

## Exit Codes

| Code | Meaning |
|------|---------|
| 0 | All checks passed (or normal mode) |
| 1 | Error during execution |
| 2 | Issues found (CI mode only) |

## CI/CD Integration

### GitHub Actions

```yaml
name: Code Quality
on: [push, pull_request]

jobs:
  quality:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v3

      - name: Download TestTrack
        run: |
          curl -L https://github.com/user/testtrack-rust/releases/latest/download/testtrack-rust -o testtrack-rust
          chmod +x testtrack-rust

      - name: Run Quality Scan
        run: ./testtrack-rust scan . --ci --telemetry

      - name: Upload Telemetry
        uses: actions/upload-artifact@v3
        with:
          name: telemetry
          path: testtrack-telemetry.json
```

### GitLab CI

```yaml
quality:
  stage: test
  script:
    - curl -L https://github.com/user/testtrack-rust/releases/latest/download/testtrack-rust -o testtrack-rust
    - chmod +x testtrack-rust
    - ./testtrack-rust scan . --ci --telemetry
  artifacts:
    paths:
      - testtrack-telemetry.json
```

## Configuration

Currently, all thresholds are hardcoded. Future versions will support `.testtrack.yaml`:

```yaml
# Future configuration
thresholds:
  cyclomatic: 10
  cognitive: 15
  function_length: 50
  parameters: 5
  nesting: 4

analyzers:
  enabled:
    - rust_check
    - security
    - magic
  disabled:
    - docs  # Disable documentation checks

magic:
  allowed_numbers: [0, 1, -1, 2, 10, 100]
  allowed_strings: ["", "localhost", "0.0.0.0"]

security:
  ignore_patterns:
    - "test_password"  # Test credentials OK
```

## Building

### From Source

```bash
git clone https://github.com/user/testtrack-rust
cd testtrack-rust
cargo build --release
```

### Cross-Compile

```bash
# Linux
rustup target add x86_64-unknown-linux-gnu
cargo build --release --target x86_64-unknown-linux-gnu

# Windows
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu

# macOS ARM
rustup target add aarch64-apple-darwin
cargo build --release --target aarch64-apple-darwin
```

## Dependencies

### Runtime
- **None** - Single binary, no external dependencies

### Build
- Rust 1.70+
- `clap` - CLI framework
- `syn` - Rust AST parsing
- `serde` / `serde_json` - JSON serialization
- `chrono` - Timestamps
- `walkdir` - Directory traversal

## Comparison

### vs Python testtrack
| Feature | testtrack-rust | testtrack (Python) |
|---------|---------------|-------------------|
| Runtime | None (binary) | Python 3.8+ |
| Dependencies | 0 | 10+ (pylint, flake8, etc.) |
| Speed | 500k+ lines/sec | ~5k lines/sec |
| Analyzers | 19 embedded | 8 external tools |
| Deployment | Copy binary | pip install + deps |

### vs clippy
| Feature | testtrack-rust | clippy |
|---------|---------------|--------|
| Analyzers | 19 custom | 600+ lints |
| Focus | Quality + Security | Linting |
| Telemetry | Built-in | None |
| bugs.md | Auto-generated | Manual |
| Learning curve | Low | Low |

## Roadmap

### v0.3.0
- [ ] HTML reporter with charts
- [ ] Auto-fix for formatting issues
- [ ] Configuration file support
- [ ] Incremental analysis with caching

### v0.4.0
- [ ] Watch mode for development
- [ ] IDE integration (LSP)
- [ ] Custom analyzer plugins
- [ ] Baseline support (ignore existing issues)

### v1.0.0
- [ ] Stability guarantees
- [ ] Full documentation
- [ ] Performance benchmarks
- [ ] Enterprise features

## License

MIT License - See LICENSE file

## Contributing

1. Fork the repository
2. Create feature branch
3. Run `testtrack-rust scan .` (must pass!)
4. Submit pull request

## Support

- GitHub Issues: https://github.com/user/testtrack-rust/issues
- Documentation: https://github.com/user/testtrack-rust/wiki

---

**TestTrack-Rust** - World-class Rust quality scanning in a single binary.
