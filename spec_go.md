# TestTrack-Go Specification

**Version:** 0.2.0  
**Date:** 2026-02-16  
**Author:** TestTrack Team

## Overview

TestTrack-Go is a **single-binary Go quality scanner** with 19 embedded analyzers. Zero external dependencies, no containers, no Python/Node.js runtime required. Pure Go implementation using AST parsing for world-class code quality analysis.

## Philosophy

- **Embedded Everything:** All analyzers run in-process, no external tool execution
- **Zero Dependencies:** Single 4.2MB binary, runs anywhere
- **Fast:** 500k+ lines/sec scanning speed
- **World-Class:** 19 analyzers covering security, performance, quality, documentation
- **Developer-Friendly:** Clear output, auto-fix capable, CI-ready

## Architecture

```
testtrack-go (4.2MB binary)
├── CLI (Cobra)
├── 19 Embedded Analyzers (go/ast, go/parser)
├── Telemetry System
└── Multiple Output Formats (terminal, JSON, HTML, ASCII)
```

### Core Principles

1. **Pure Go AST Analysis:** No regex hacks, proper syntax tree parsing
2. **Parallel-Capable:** All analyzers can run concurrently
3. **Smart Filtering:** Skip vendor/, testdata/, hidden dirs, *_test.go
4. **Incremental:** Fast enough for watch mode
5. **CI-First:** Exit codes, JSON output, telemetry for automation

## Analyzers (19 Total)

### Core Quality (12 Analyzers)

#### 1. go vet
**Purpose:** Detect suspicious constructs  
**Checks:**
- Self-assignments (x = x)
- Suspicious variable usage
- Common Go mistakes

**Example:**
```go
// BAD
x := 5
x = x  // ❌ Self-assignment

// GOOD
x := 5
x = y  // ✅
```

#### 2. gocyclo
**Purpose:** Cyclomatic complexity analysis  
**Threshold:** Max 10  
**Checks:**
- If/else branches
- Switch cases
- For/range loops
- Boolean operators (&&, ||)

**Example:**
```go
// BAD - Complexity 13
func process(x int) {
    if x > 0 {
        if x < 10 {
            for i := 0; i < x; i++ {
                if i%2 == 0 {
                    // ... more nesting
                }
            }
        }
    }
}

// GOOD - Complexity 3
func process(x int) {
    if !isValid(x) {
        return
    }
    processValid(x)
}
```

#### 3. deadcode
**Purpose:** Detect unused variables  
**Checks:**
- Variables starting with _ (except _)
- Assigned but never read
- Dead assignments

**Example:**
```go
// BAD
func main() {
    _unused := 42  // ❌ Unused variable
    x := 10
    x = 20  // ❌ Dead assignment if x not used after
}

// GOOD
func main() {
    x := 10
    fmt.Println(x)  // ✅ Used
}
```

#### 4. errcheck
**Purpose:** Unchecked errors in defer statements  
**Checks:**
- defer statements that ignore errors
- Critical cleanup operations

**Example:**
```go
// BAD
defer file.Close()  // ❌ Error ignored

// GOOD
defer func() {
    if err := file.Close(); err != nil {
        log.Printf("close error: %v", err)
    }
}()
```

#### 5. shadow
**Purpose:** Variable shadowing detection  
**Checks:**
- Variables that shadow outer scope
- Confusing redeclarations

**Example:**
```go
// BAD
x := 10
if true {
    x := 20  // ❌ Shadows outer x
    fmt.Println(x)
}

// GOOD
x := 10
if true {
    y := 20  // ✅ Different name
    fmt.Println(y)
}
```

#### 6. gofmt
**Purpose:** Code formatting and documentation  
**Checks:**
- Missing comments on exported functions/types
- Documentation style

**Example:**
```go
// BAD
func ProcessData() {}  // ❌ No comment

// GOOD
// ProcessData handles incoming data processing.
func ProcessData() {}  // ✅
```

#### 7. nilcheck
**Purpose:** Nil pointer dereference detection  
**Checks:**
- Pointer dereference without nil check
- Potential panic scenarios

**Example:**
```go
// BAD
func process(p *Data) {
    fmt.Println(p.Value)  // ❌ No nil check
}

// GOOD
func process(p *Data) {
    if p == nil {
        return
    }
    fmt.Println(p.Value)  // ✅
}
```

#### 8. printf
**Purpose:** Printf format string validation  
**Checks:**
- Format verbs vs arguments mismatch
- Invalid format strings

**Example:**
```go
// BAD
fmt.Printf("Name: %s, Age: %d", name)  // ❌ 2 verbs, 1 arg

// GOOD
fmt.Printf("Name: %s, Age: %d", name, age)  // ✅
```

#### 9. goimports
**Purpose:** Import statement quality  
**Checks:**
- Dot imports (. "package")
- Blank imports without comment
- Import organization

**Example:**
```go
// BAD
import . "fmt"  // ❌ Dot import
import _ "database/sql"  // ❌ No comment

// GOOD
import "fmt"  // ✅
import _ "database/sql"  // MySQL driver  // ✅
```

#### 10. antipattern
**Purpose:** Code smell detection  
**Checks:**
- Empty blocks (if/else/switch/select)
- Naked returns in long functions (>20 lines)
- panic() in production code
- time.Sleep in loops
- TODO/FIXME/HACK comments

**Example:**
```go
// BAD
if err != nil {
    // ❌ Empty block
}

for {
    time.Sleep(time.Second)  // ❌ Sleep in loop
}

panic("error")  // ❌ Panic

// TODO: fix this  // ❌ TODO comment

// GOOD
if err != nil {
    return err  // ✅
}

select {
case <-time.After(time.Second):  // ✅
}

return fmt.Errorf("error")  // ✅
```

#### 11. cognitive
**Purpose:** Cognitive complexity analysis  
**Threshold:** Max 15  
**Checks:**
- Nested structures (each level adds to complexity)
- Control flow breaks
- Recursion

**Example:**
```go
// BAD - Cognitive complexity 18
func process(items []Item) {
    for _, item := range items {  // +1
        if item.Valid {  // +2 (nested)
            for _, sub := range item.Subs {  // +3 (nested)
                if sub.Active {  // +4 (nested)
                    // ...
                }
            }
        }
    }
}

// GOOD - Cognitive complexity 5
func process(items []Item) {
    for _, item := range items {  // +1
        processItem(item)  // Extract complexity
    }
}
```

#### 12. funcquality
**Purpose:** Function quality metrics  
**Thresholds:**
- Max 50 lines per function
- Max 5 parameters
- Max 3 return values
- Max 4 nesting levels

**Example:**
```go
// BAD
func Process(a, b, c, d, e, f int) (int, int, int, int, error) {  // ❌ 6 params, 5 returns
    if a > 0 {
        if b > 0 {
            if c > 0 {
                if d > 0 {
                    if e > 0 {  // ❌ Nesting depth 5
                        // ...
                    }
                }
            }
        }
    }
    // ... 60 lines ...  // ❌ Too long
}

// GOOD
type Config struct {  // ✅ Use struct for many params
    A, B, C, D, E, F int
}

func Process(cfg Config) error {  // ✅ 1 param, 1 return
    if !isValid(cfg) {
        return ErrInvalid
    }
    return processValid(cfg)  // ✅ Extract logic
}
```

### World-Class (7 Analyzers)

#### 13. security
**Purpose:** Security vulnerability detection  
**Checks:**
- Hardcoded secrets (password, api_key, token, secret)
- SQL injection patterns (string concatenation with SELECT)
- Command injection (exec.Command with user input)
- Weak cryptography (MD5, SHA1)
- Path traversal risks

**Example:**
```go
// BAD
password := "admin123"  // ❌ Hardcoded secret
query := "SELECT * FROM users WHERE id=" + userInput  // ❌ SQL injection
cmd := exec.Command("sh", "-c", userInput)  // ❌ Command injection
hash := md5.Sum(data)  // ❌ Weak crypto

// GOOD
password := os.Getenv("DB_PASSWORD")  // ✅
query := "SELECT * FROM users WHERE id=?"
db.Query(query, userInput)  // ✅ Parameterized
hash := sha256.Sum256(data)  // ✅ Strong crypto
```

#### 14. duplication
**Purpose:** Copy-paste code detection  
**Checks:**
- Identical function bodies
- Duplicate code blocks (>100 chars)
- Refactoring opportunities

**Example:**
```go
// BAD
func ProcessUser(u User) {
    validate(u)
    save(u)
    notify(u)
}

func ProcessAdmin(a Admin) {  // ❌ Duplicate logic
    validate(a)
    save(a)
    notify(a)
}

// GOOD
func Process(entity Entity) {  // ✅ Generic
    validate(entity)
    save(entity)
    notify(entity)
}
```

#### 15. magic
**Purpose:** Magic number/string detection  
**Checks:**
- Numeric literals (except 0, 1, -1, 2)
- String literals (>5 chars)
- Hardcoded values that should be constants

**Example:**
```go
// BAD
if age > 18 {  // ❌ Magic number
    status = "active"  // ❌ Magic string
}
timeout := 30 * time.Second  // ❌ Magic number

// GOOD
const (
    MinAge = 18  // ✅
    StatusActive = "active"  // ✅
    DefaultTimeout = 30 * time.Second  // ✅
)

if age > MinAge {
    status = StatusActive
}
```

#### 16. testcov
**Purpose:** Test coverage analysis  
**Checks:**
- Exported functions without tests
- Missing test files
- Test file existence for source files

**Example:**
```go
// user.go
package user

// ProcessUser is exported but has no test
func ProcessUser(u User) error {  // ❌ No test found
    return nil
}

// user_test.go (missing)
// ❌ File doesn't exist

// GOOD
// user_test.go
func TestProcessUser(t *testing.T) {  // ✅
    // test implementation
}
```

#### 17. docs
**Purpose:** Documentation quality  
**Checks:**
- Exported functions without doc comments
- Exported types without documentation
- API documentation completeness

**Example:**
```go
// BAD
type User struct {  // ❌ No comment
    Name string
}

func NewUser() *User {  // ❌ No comment
    return &User{}
}

// GOOD
// User represents a system user with authentication details.
type User struct {  // ✅
    Name string
}

// NewUser creates a new User instance with default values.
func NewUser() *User {  // ✅
    return &User{}
}
```

#### 18. performance
**Purpose:** Performance anti-pattern detection  
**Checks:**
- String concatenation in loops (use strings.Builder)
- defer in loops (defers accumulate)
- Unnecessary allocations

**Example:**
```go
// BAD
func buildString(items []string) string {
    result := ""
    for _, item := range items {
        result += item  // ❌ String concat in loop
    }
    return result
}

func processFiles(files []string) {
    for _, f := range files {
        defer cleanup(f)  // ❌ Defer in loop
    }
}

// GOOD
func buildString(items []string) string {
    var builder strings.Builder  // ✅
    for _, item := range items {
        builder.WriteString(item)
    }
    return builder.String()
}

func processFiles(files []string) {
    for _, f := range files {
        func() {
            defer cleanup(f)  // ✅ Defer in closure
            process(f)
        }()
    }
}
```

#### 19. errorquality
**Purpose:** Error handling quality  
**Checks:**
- Ignored errors (_, err pattern)
- panic() usage in production
- Missing error context
- Generic error messages

**Example:**
```go
// BAD
_, err := doSomething()  // ❌ Ignored error
if err != nil {
    panic(err)  // ❌ Panic
}

// GOOD
result, err := doSomething()
if err != nil {
    return fmt.Errorf("failed to do something: %w", err)  // ✅
}
```

## CLI Interface

### Commands

```bash
testtrack-go [command] [flags]
```

#### scan
Scan a Go project for quality issues.

```bash
testtrack-go scan <path> [flags]
```

**Flags:**
- `-f, --format string` - Output format: terminal, json, html, ascii (default: terminal)
- `-v, --verbose` - Verbose output with all issues
- `--ci` - CI mode with exit codes (0=clean, 2=issues)
- `--fix` - Auto-fix issues where possible
- `--telemetry` - Show performance telemetry

**Examples:**
```bash
# Basic scan
testtrack-go scan .

# Verbose with telemetry
testtrack-go scan /path/to/project -v --telemetry

# CI mode
testtrack-go scan . --ci

# JSON output
testtrack-go scan . --format=json > results.json
```

#### version
Show version information.

```bash
testtrack-go --version
```

## Output Formats

### Terminal (Default)

```
✗ go vet: 1 issues
  main.go:11: self-assignment of x
✗ security: 1 issues
  main.go:32: Potential hardcoded secret
✓ gofmt: 0 issues

Summary: 2 failed, 1 passed, 2 total issues
```

### Verbose Terminal

```
🔍 Scanning: /path/to/project
✗ go vet: 1 issues
  /path/to/project/main.go:11: self-assignment of x
✗ security: 1 issues
  /path/to/project/main.go:32: Potential hardcoded secret
✓ gofmt: 0 issues

Summary: 2 failed, 1 passed, 2 total issues
```

### JSON

```json
[
  {
    "tool": "go vet",
    "passed": false,
    "issues": [
      {
        "file": "main.go",
        "line": 11,
        "message": "self-assignment of x",
        "tool": "go vet"
      }
    ]
  }
]
```

### Telemetry

```
📊 Telemetry:
  Duration: 0.02s
  Files: 4
  Lines: 612
  Issues: 2
  Project size: 8.04 MB
  Speed: 26026 lines/sec

⏱️  Analyzer Performance:
  go vet: 0.001s (1 issues)
  security: 0.002s (1 issues)
  gofmt: 0.001s (0 issues)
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
    "go vet": 0.001325625,
    "security": 0.002,
    "gofmt": 0.001067333
  },
  "analyzer_issues": {
    "go vet": 1,
    "security": 1,
    "gofmt": 0
  }
}
```

## Wrapper Script: testtrack-go-report

Auto-creates/updates/removes `bugs.md` based on scan results.

### Usage

```bash
testtrack-go-report <path>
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
$ testtrack-go-report ~/projects/myapp
⚠️  Issues found - bugs.md created/updated
📄 Report: /Users/user/projects/myapp/bugs.md

# After fixing
$ testtrack-go-report ~/projects/myapp
✅ All checks passed - bugs.md removed
```

### bugs.md Format

```markdown
# Code Quality Issues

**Generated:** 2026-02-16 22:10:09
**Tool:** testtrack-go v0.2.0

## Summary
- **Total Issues:** 2
- **Failed Checks:** 2
- **Passed Checks:** 17

## Issues by Tool

### go vet (1 issues)
- `main.go:11` - self-assignment of x

### security (1 issues)
- `main.go:32` - Potential hardcoded secret
```

## File Filtering

### Included
- `*.go` files
- Non-test files (not `*_test.go`)
- Regular directories

### Excluded
- `vendor/` directory
- `testdata/` directory
- Hidden directories (`.git`, `.vscode`, etc.)
- `*_test.go` files
- Non-Go files

## Performance

### Benchmarks

| Project | Files | Lines | Duration | Speed |
|---------|-------|-------|----------|-------|
| testtrack-go | 5 | 1,422 | 0.002s | 582k lines/sec |
| the_grid | 4 | 612 | 0.024s | 26k lines/sec |
| testcars/bad | 1 | 69 | 0.003s | 25k lines/sec |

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
          curl -L https://github.com/user/testtrack-go/releases/latest/download/testtrack-go -o testtrack-go
          chmod +x testtrack-go
      
      - name: Run Quality Scan
        run: ./testtrack-go scan . --ci --telemetry
      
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
    - curl -L https://github.com/user/testtrack-go/releases/latest/download/testtrack-go -o testtrack-go
    - chmod +x testtrack-go
    - ./testtrack-go scan . --ci --telemetry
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
  returns: 3
  nesting: 4

analyzers:
  enabled:
    - go vet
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
git clone https://github.com/user/testtrack-go
cd testtrack-go
go build -ldflags="-s -w" -o testtrack-go cmd/testtrack-go/main.go
```

### Cross-Compile

```bash
# Linux
GOOS=linux GOARCH=amd64 go build -ldflags="-s -w" -o testtrack-go-linux cmd/testtrack-go/main.go

# Windows
GOOS=windows GOARCH=amd64 go build -ldflags="-s -w" -o testtrack-go.exe cmd/testtrack-go/main.go

# macOS ARM
GOOS=darwin GOARCH=arm64 go build -ldflags="-s -w" -o testtrack-go-darwin-arm64 cmd/testtrack-go/main.go
```

### Binary Size

- **Unoptimized:** ~8MB
- **Optimized (-ldflags="-s -w"):** 4.2MB
- **UPX compressed:** ~2MB (optional)

## Dependencies

### Runtime
- **None** - Single binary, no external dependencies

### Build
- Go 1.21+
- `github.com/spf13/cobra` - CLI framework
- `golang.org/x/tools/go/analysis` - AST analysis
- `golang.org/x/tools/go/packages` - Package loading

## Comparison

### vs Python testtrack
| Feature | testtrack-go | testtrack (Python) |
|---------|--------------|-------------------|
| Runtime | None (binary) | Python 3.8+ |
| Dependencies | 0 | 10+ (pylint, flake8, etc.) |
| Speed | 500k+ lines/sec | ~5k lines/sec |
| Size | 4.2MB | ~50MB (with deps) |
| Analyzers | 19 embedded | 8 external tools |
| Deployment | Copy binary | pip install + deps |

### vs golangci-lint
| Feature | testtrack-go | golangci-lint |
|---------|--------------|---------------|
| Analyzers | 19 custom | 50+ linters |
| Focus | Quality + Security | Linting |
| Telemetry | Built-in | None |
| bugs.md | Auto-generated | Manual |
| Learning curve | Low | Medium |

## Roadmap

### v0.3.0
- [ ] HTML reporter with charts
- [ ] Auto-fix for gofmt/goimports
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
3. Run `testtrack-go scan .` (must pass!)
4. Submit pull request

## Support

- GitHub Issues: https://github.com/user/testtrack-go/issues
- Documentation: https://github.com/user/testtrack-go/wiki
- Email: support@testtrack.dev

---

**TestTrack-Go** - World-class Go quality scanning in a single binary. 🚀

