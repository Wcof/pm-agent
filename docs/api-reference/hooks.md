# API Catalog: hooks

由源码自动生成。检索结果只负责候选召回，是否复用必须继续阅读真实源码。

## `hooks/post_generation.py`

### `hooks.post_generation.Finding`

- Kind: `class`
- Visibility: `public`
- Source: `hooks/post_generation.py:54`
- Signature: `class Finding`

Describe an invalid artifact.

The code identifies the check and the path identifies the input to repair.

### `hooks.post_generation.PageStats`

- Kind: `class`
- Visibility: `public`
- Source: `hooks/post_generation.py:66`
- Signature: `class PageStats`

Collect route content while parsing a static prototype.

Counts and accumulated text are used together to detect navigation shells.

### `hooks.post_generation.PrototypeParser`

- Kind: `class`
- Visibility: `public`
- Source: `hooks/post_generation.py:78`
- Signature: `class PrototypeParser(HTMLParser)`

Inspect trace-marked sections without executing prototype scripts.

Nested elements contribute to the closest enclosing named route.

### `hooks.post_generation.PrototypeParser.__init__`

- Kind: `method`
- Visibility: `public`
- Source: `hooks/post_generation.py:84`
- Signature: `PrototypeParser.__init__(self) -> None`

Start a fresh document with no active route.

Returns:
    None. Page counters are local to this parser.

### `hooks.post_generation.PrototypeParser.handle_starttag`

- Kind: `method`
- Visibility: `public`
- Source: `hooks/post_generation.py:94`
- Signature: `PrototypeParser.handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None`

Count references, business controls and interactions for the active page.

Args:
    tag: Opening element name.
    attrs: Parsed attributes with optional string values.

Returns:
    None. Entering a section also updates the route stack.

### `hooks.post_generation.PrototypeParser.handle_startendtag`

- Kind: `method`
- Visibility: `public`
- Source: `hooks/post_generation.py:126`
- Signature: `PrototypeParser.handle_startendtag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None`

Count self-closing elements using the opening tag rules.

Args:
    tag: Element name.
    attrs: Attributes provided by HTMLParser.

Returns:
    None. Updates counters for the enclosing route.

### `hooks.post_generation.PrototypeParser.handle_endtag`

- Kind: `method`
- Visibility: `public`
- Source: `hooks/post_generation.py:138`
- Signature: `PrototypeParser.handle_endtag(self, tag: str) -> None`

Leave the most recent section when present.

Args:
    tag: Closing element name.

Returns:
    None. Unmatched closing tags leave the stack unchanged.

### `hooks.post_generation.PrototypeParser.handle_data`

- Kind: `method`
- Visibility: `public`
- Source: `hooks/post_generation.py:150`
- Signature: `PrototypeParser.handle_data(self, data: str) -> None`

Collect textual content for shell detection.

Args:
    data: Text fragment from the HTML parser.

Returns:
    None. Text outside named sections is ignored.

### `hooks.post_generation.load_json`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:164`
- Signature: `load_json(path: Path, findings: list[Finding]) -> dict[str, Any] | None`

Read a required UTF-8 JSON object.

Args:
    path: Artifact file to inspect.
    findings: Receives missing, invalid and unreadable input diagnostics.

Returns:
    Parsed object or None when the file failed validation.

### `hooks.post_generation.validate_artifact_schemas`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:208`
- Signature: `validate_artifact_schemas(paths: dict[str, Path], data: dict[str, dict[str, Any] | None], findings: list[Finding]) -> None`

Check the design source and profile fields needed by prototype generation.

Args:
    paths: File names indexed by artifact role.
    data: Previously decoded objects keyed by role.
    findings: Collects malformed artifact diagnostics.

Returns:
    None. Input files remain untouched.

### `hooks.post_generation.validate_shared`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:300`
- Signature: `validate_shared(root: Path) -> list[Finding]`

Check for the nonempty PMContext required by both workflows.

Args:
    root: Artifact directory containing pm-context.md.

Returns:
    An empty list on success or a missing-context finding.

### `hooks.post_generation.validate_content_plan`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:320`
- Signature: `validate_content_plan(path: Path, data: dict[str, Any] | None, findings: list[Finding]) -> list[dict[str, Any]]`

Check planned routes and the actions each page must expose.

Args:
    path: Plan location used in diagnostics.
    data: Decoded content plan, if available.
    findings: Receives plan, route and action errors.

Returns:
    Page records available for subsequent prototype checks.

### `hooks.post_generation.validate_visual_report`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:409`
- Signature: `validate_visual_report(path: Path, data: dict[str, Any] | None, findings: list[Finding]) -> None`

Require a passing report and nonempty results for each visual check.

Args:
    path: Report location for diagnostics.
    data: Parsed report or None after a read failure.
    findings: Receives missing, empty and failed check details.

Returns:
    None. Parsing errors are already recorded by the loader.

### `hooks.post_generation.validate_digests`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:456`
- Signature: `validate_digests(artifacts: dict[str, tuple[Path, dict[str, Any] | None]], findings: list[Finding]) -> str | None`

Compare the token identifiers of related design artifacts.

Args:
    artifacts: Mapping of roles to file paths and decoded documents.
    findings: Collects missing and inconsistent digest diagnostics.

Returns:
    First supplied digest for subsequent checks or None if absent.

### `hooks.post_generation.route_shell_reason`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:489`
- Signature: `route_shell_reason(stats: PageStats) -> str | None`

Identify routes whose markup lacks substantive business content.

Args:
    stats: Trace, control, interaction and text statistics for a page.

Returns:
    Joined failure reasons or None when the page satisfies the checks.

### `hooks.post_generation.validate_simple`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:513`
- Signature: `validate_simple(path: Path, pages: list[dict[str, Any]], findings: list[Finding]) -> None`

Check static HTML against the planned business pages.

Args:
    path: Simple prototype input.
    pages: Planned page records to look up by trace identity.
    findings: Collects missing pages and shell diagnostics.

Returns:
    None. Page contents are inspected without running scripts.

### `hooks.post_generation.extract_trace_root`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:545`
- Signature: `extract_trace_root(text: str, attribute_start: int) -> str`

Extract the balanced HTML or JSX element carrying the page trace.

Args:
    text: Source containing the trace attribute.
    attribute_start: Character offset of the attribute in the supplied source.

Returns:
    Source slice through the matching closing tag or an empty string if unbalanced.

### `hooks.post_generation.validate_scaffold`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:575`
- Signature: `validate_scaffold(path: Path, pages: list[dict[str, Any]], findings: list[Finding]) -> None`

Inspect scaffold source for traced route content.

Args:
    path: Scaffold folder to inspect.
    pages: Planned pages whose source elements are required.
    findings: Receives missing or incomplete implementation details.

Returns:
    None. Checks use source markup without rendering the application.

### `hooks.post_generation.validate_pencil`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:667`
- Signature: `validate_pencil(path: Path, data: dict[str, Any] | None, pages: list[dict[str, Any]], digest: str | None, findings: list[Finding]) -> None`

Compare the Pencil manifest with the planned pages and interactions.

Args:
    path: Manifest location used in diagnostics.
    data: Decoded manifest or None after a read error.
    pages: Business routes required by the plan.
    digest: Reference token digest when available.
    findings: Receives manifest and export discrepancies.

Returns:
    None. The manifest is checked without modifying the design.

### `hooks.post_generation.validate_sketch`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:820`
- Signature: `validate_sketch(root: Path) -> list[Finding]`

Check the prototype plan, design inputs and generated deliverables.

Args:
    root: Artifact root containing the sketch directory.

Returns:
    All findings collected across the available prototype outputs.

### `hooks.post_generation.validate_need_auto`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:885`
- Signature: `validate_need_auto(root: Path) -> list[Finding]`

Check the process records and downstream documents for automatic delivery.

Args:
    root: Root holding the generated PMContext and its views.

Returns:
    Findings for missing or incomplete automatic workflow outputs.

### `hooks.post_generation.make_report`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:926`
- Signature: `make_report(status: str, skill: str, root: Path, findings: list[Finding]) -> dict[str, Any]`

Build the machine-readable completion report.

Args:
    status: Gate result for this invocation.
    skill: Requested skill name.
    root: Artifact root inspected by the gate.
    findings: Diagnostics in inspection order.

Returns:
    Serializable report containing the result, count and finding records.

### `hooks.post_generation.validate`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:949`
- Signature: `validate(skill: str, root: Path, auto: bool = False) -> tuple[int, dict[str, Any]]`

Evaluate the requested workflow and return its completion status.

Args:
    skill: Name of the workflow under inspection.
    root: Artifact directory to inspect.
    auto: Whether the automatic workflow was requested.

Returns:
    Exit code and report. Codes 0, 1 and 2 mean passed, failed and invalid input.

### `hooks.post_generation.main`

- Kind: `function`
- Visibility: `public`
- Source: `hooks/post_generation.py:995`
- Signature: `main() -> None`

Run the completion hook and write one JSON report to standard output.

Returns:
    Exits with the validation code or 2 on input and inspection errors.
