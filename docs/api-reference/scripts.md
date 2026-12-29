# API Catalog: scripts

由源码自动生成。检索结果只负责候选召回，是否复用必须继续阅读真实源码。

## `scripts/validate_pmskill.py`

### `scripts.validate_pmskill.fail`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:31`
- Signature: `fail(msg: str) -> None`

Stop the structural check at the first violation.

Args:
    msg: Diagnostic to write to standard output.

Returns:
    Never returns. Exits with status 1.

### `scripts.validate_pmskill.read`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:44`
- Signature: `read(path: str | Path) -> str`

Read UTF-8 text from the repository.

Args:
    path: File name relative to the workspace root.

Returns:
    Decoded text with line endings normalized.

### `scripts.validate_pmskill.check_no_mojibake_paths`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:56`
- Signature: `check_no_mojibake_paths() -> None`

Reject repository paths containing known encoding artifacts.

Returns:
    None. Fails on the first suspicious name.

### `scripts.validate_pmskill.frontmatter`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:69`
- Signature: `frontmatter(path: Path) -> tuple[dict[str, object], list[str], str]`

Parse the scalar and metadata fields supported by V1 skills.

Args:
    path: Skill Markdown file to read as UTF-8.

Returns:
    Parsed fields, ordered top-level keys and original header text. Duplicate keys terminate the check.

### `scripts.validate_pmskill.check_skills`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:119`
- Signature: `check_skills() -> None`

Check skill counts, invocation roles and visible entry paths.

Returns:
    None. Terminates on a missing field or a role mismatch.

### `scripts.validate_pmskill.check_skill_indexes`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:168`
- Signature: `check_skill_indexes() -> None`

Compare shipped skills with bucket indexes and the root README.

Returns:
    None. Fails if a skill is absent or listed under the wrong role.

### `scripts.validate_pmskill.check_plugins`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:212`
- Signature: `check_plugins() -> None`

Check the V1 plugin manifests against the ordered public skill paths.

Returns:
    None. An inconsistent list or a missing skill terminates validation.

### `scripts.validate_pmskill.check_docs_and_routes`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:230`
- Signature: `check_docs_and_routes() -> None`

Check the required V1 terminology and routing contracts in the skill instructions.

Returns:
    None. Reports the first missing instruction or reference.

### `scripts.validate_pmskill.check_evals`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:339`
- Signature: `check_evals() -> None`

Check formal scenarios and their fixture references for each skill.

Returns:
    None. Unreadable JSON or incomplete scenarios fail validation.

### `scripts.validate_pmskill.main`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/validate_pmskill.py:367`
- Signature: `main() -> None`

Run the V1 repository checks before reporting success.

Returns:
    None. Validation stops on the first failed contract.

## `scripts/visual_audit_prototype.py`

### `scripts.visual_audit_prototype.Finding`

- Kind: `class`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:68`
- Signature: `class Finding`

One serializable result from the preserved V1 static visual checks.

Carries the severity and code plus optional color-pair measurements.
The CLI serializes these declared fields through dataclasses.asdict.

### `scripts.visual_audit_prototype.parse_color`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:84`
- Signature: `parse_color(raw: str) -> tuple[int, int, int] | None`

Parse supported literal colors into integer RGB channels.

Args:
    raw: CSS hex or rgb/rgba color expression.
Returns:
    Three channels, or None when the expression cannot be parsed.

### `scripts.visual_audit_prototype.srgb_channel`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:115`
- Signature: `srgb_channel(c: int) -> float`

Convert an sRGB channel to linear light for contrast calculation.

Args:
    c: Integer color channel from 0 to 255.
Returns:
    Linearized channel intensity.

### `scripts.visual_audit_prototype.luminance`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:127`
- Signature: `luminance(rgb: tuple[int, int, int]) -> float`

Calculate relative luminance from an RGB triple.

Args:
    rgb: Three integer sRGB channels.
Returns:
    Weighted relative luminance.

### `scripts.visual_audit_prototype.contrast_ratio`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:139`
- Signature: `contrast_ratio(a: tuple[int, int, int], b: tuple[int, int, int]) -> float`

Compare two RGB colors using relative luminance.

Args:
    a: First RGB color.
    b: Second RGB color.
Returns:
    Contrast ratio with the lighter color as numerator.

### `scripts.visual_audit_prototype.read_targets`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:153`
- Signature: `read_targets(paths: Iterable[Path]) -> str`

Collect the V1 supported source files in caller and extension order.

Args:
    paths: Files or directories selected for static inspection.
Returns:
    Source text annotated with each originating file path.

### `scripts.visual_audit_prototype.collect_vars`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:182`
- Signature: `collect_vars(text: str) -> dict[str, str]`

Collect CSS custom property declarations in source order.

Args:
    text: Combined prototype source.
Returns:
    Property names mapped to their last observed values.

### `scripts.visual_audit_prototype.resolve_var`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:196`
- Signature: `resolve_var(value: str, vars_: dict[str, str], depth: int = 0) -> str`

Expand the V1 supported var expressions with a bounded depth.

Args:
    value: CSS expression to resolve.
    vars_: Custom properties collected from the source.
    depth: Current recursion level, bounded to prevent cyclic expansion.
Returns:
    Expanded value, or remaining expression after the depth limit.

### `scripts.visual_audit_prototype.interactive_elements`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:215`
- Signature: `interactive_elements(text: str) -> list[tuple[str, set[str], str | None]]`

Return the tag, classes, and id for statically inspectable controls.

Args:
    text: Prototype markup containing opening control tags.
Returns:
    Tag, class set and optional ID for each recognized control.

### `scripts.visual_audit_prototype.selector_matches_control`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:241`
- Signature: `selector_matches_control(selector: str, controls: list[tuple[str, set[str], str | None]]) -> bool`

Conservatively match a CSS selector's target compound to a control.

Args:
    selector: CSS selector or comma separated selector list.
    controls: Static control tuples returned by interactive_elements.
Returns:
    Whether any recognized target compound matches a control.

### `scripts.visual_audit_prototype.add_pair_finding`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:273`
- Signature: `add_pair_finding(findings: list[Finding], code: str, label: str, fg_name: str, bg_name: str, fg_raw: str, bg_raw: str, threshold: float) -> None`

Append a finding when a required color pair is invalid or low contrast.

Args:
    findings: Mutable output collection.
    code: Failure code used for low contrast.
    label: Description of the checked pair.
    fg_name: Foreground token or property name.
    bg_name: Background token or property name.
    fg_raw: Resolved foreground expression.
    bg_raw: Resolved background expression.
    threshold: Minimum contrast required by the V1 contract.
Returns:
    None. Findings are appended to the provided collection.

### `scripts.visual_audit_prototype.audit`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:327`
- Signature: `audit(text: str) -> dict[str, object]`

Inspect prototype source and report V1 deterministic visual checks.

Args:
    text: Combined markup, style and supported source text.
Returns:
    Status, check counts and serializable failure findings.

### `scripts.visual_audit_prototype.main`

- Kind: `function`
- Visibility: `public`
- Source: `scripts/visual_audit_prototype.py:553`
- Signature: `main() -> None`

Run the command line visual gate and print a structured report.

Returns:
    None. The process exits nonzero on unreadable input or failed checks.
