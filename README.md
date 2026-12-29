# m1-typecheck

The semantic-analysis layer of the MoTeC M1 (`.m1scr`) toolchain. Where
`m1-core` (syntax) and `m1-lint` (style) know nothing about what a name *is*,
`m1-typecheck` loads the project's **symbol model** and uses it to resolve
identifiers, type expressions, and emit diagnostics that are impossible
without that knowledge — unresolved references, type mismatches, non-exhaustive
`when` blocks, NaN propagation into safety-critical values, and more.

It is both a **library** (consumed by `m1-lsp` for hover, completion, and as a
diagnostic source) and a **CLI** (the type-checking gate in
[m1-ci](https://github.com/C-Nucifora/m1-ci)).

## Install

Prebuilt binaries for Linux, macOS, and Windows are attached to each
[release](https://github.com/C-Nucifora/m1-typecheck/releases). Each release
includes the checker and the `m1-cfg-export` configuration exporter:

| Platform | Checker asset | Exporter asset |
| --- | --- | --- |
| Linux x86_64 | `m1-typecheck-x86_64-unknown-linux-gnu` | `m1-cfg-export-x86_64-unknown-linux-gnu` |
| macOS Apple Silicon | `m1-typecheck-aarch64-apple-darwin` | `m1-cfg-export-aarch64-apple-darwin` |
| Windows x86_64 | `m1-typecheck-x86_64-pc-windows-msvc.exe` | `m1-cfg-export-x86_64-pc-windows-msvc.exe` |

Download the desired tools, remove the target suffix, and put them on your
`PATH`. Keep `.exe` on Windows. On Unix, mark them executable with `chmod +x`;
on macOS, clear download quarantine with `xattr -d com.apple.quarantine`.
Verify downloads against the release's `SHA256SUMS` manifest.

Or build both tools from source:

```sh
cargo install --git https://github.com/C-Nucifora/m1-typecheck.git --tag <latest>
```

## Usage

```sh
m1-typecheck --whole-project                    # nearest project above this directory
m1-typecheck --project Project.m1prj            # every script owned by this project
m1-typecheck Scripts/*.m1scr                     # project + cfg auto-discovered
m1-typecheck --audit-names Scripts/*.m1scr       # opt-in project naming audit
m1-typecheck --format sarif Scripts/*.m1scr      # SARIF for GitHub code scanning
m1-typecheck --explain Demo.Rate Scripts/*.m1scr # trace a channel's NaN provenance
m1-typecheck --explain-units Demo.Rate Scripts/*.m1scr # trace a channel's unit provenance
m1-typecheck --modules-dir ../Modules Scripts/*.m1scr # selected-module search directory
m1-typecheck --rules                             # the full T-code catalogue
```

With positional files, the checker reports file diagnostics for those scripts
and runs project audits over every script in their project. Use
`--whole-project` without file arguments to check every script in the
nearest project, or pass `--project PATH` alone to choose a project. The
`M1_PROJECT` environment variable works like `--project`. You can pass a
standalone script with `--project` to check it against the selected model.
Only the project's own scripts contribute to inference, audits and coverage.
Standalone scripts also support projectless checks. Run separate invocations
for scripts owned by different projects. A mixed batch exits with status 2.

Discovery ignores ASCII case in project markers and file extensions.
It skips symlinks, `.git` and directories containing another `Project.m1prj`.
This keeps archived scripts and CAN databases out of the analysis.
A project can inherit `parameters.m1cfg` from a shared ancestor up to the
next enclosing project. Use `--config PATH` or `M1_CONFIG` to override it.
The checker reports findings in human, JSON or SARIF format and returns
a nonzero exit status for errors.

Selected module metadata is discovered from the project and standard module
directories. Repeat `--modules-dir PATH` to add search directories. Native
State and IO tag violations produce T112 warnings; missing selected module
metadata produces a project-level T113 warning so incomplete coverage is
visible. Library callers can use `Project::load_with_module_dirs` or
`Project::from_xml_with_module_dirs` for the same checks, including edited XML.

For CI gating, `--strict` fails the run on **any** finding (not just
error-severity ones), and `-W`/`--no-warnings` drops warning-severity findings
entirely (so a team can gate on errors while triaging warnings). Per-symbol
suppression is `--ignore-symbol CODE:Symbol.Path` (overlaying the
`[diagnostics] ignore_symbols` list from `m1-tools.toml`).

Run `m1-typecheck --rules` for the complete catalogue of checks with
descriptions, and `--help` for all flags (rule selection, per-symbol ignores,
explicit project/config paths).

### Complete library pipeline

Library consumers should call `m1_typecheck::project_check::check` rather than
copying the CLI's pass list. Supply the fully loaded `Project`, the complete
project script set parsed once with `parsed::parse_all`, and the source buffers
whose file-level findings are needed. `ProjectCheckOptions::discover` applies
the nearest `m1-tools.toml` diagnostics policy, including opt-in selections,
global ignores, and symbol-scoped ignores. The result keeps source and project
diagnostics separate while guaranteeing that both came from the same model,
cross-script solve, rule registry, and filter.

## How it works

The `.m1prj` (plus `parameters.m1cfg` for parameter value types and units, and
any `.m1dbc` files for CAN signals) is parsed into a symbol table keyed by
fully-qualified dotted path. References resolve the way M1 Build resolves
them: local → absolute → group-relative → built-in.

The central design rule is that **`Unknown` is absorbing and silent**: a check
fires only when every type or enum it needs is *known*, so gaps in the symbol
data (un-modelled firmware libraries, untyped parameters) produce silence, not
false positives. Real-world corpora run clean by construction, and every
diagnostic you do see is grounded in something the project actually declares.

The checks cover name resolution, type compatibility, the compile-time rules
the M1 Development Manual specifies (exhaustive `when` over enums, `static
local` initialisers, `expand` bounds, …), control-flow checks like
multiple-assignment, scheduling audits, and an annotation-driven NaN/Inf
provenance analysis: mark a channel `// @m1:safety-critical` and any
unsanitised invalid value that can reach it — including through channels
written by *other* scripts — is reported with its full backward provenance
chain.

The project audits also report flash-backed channels when no scheduled call
path reaches `System.Preserve()`. The diagnostic names affected channels and
reminds callers that preserve cadence must stay at 1 Hz or slower.

Individual findings can be suppressed in source with `// @m1:allow(T0xx)` on
the construct, or filtered project-wide via the `[diagnostics]` section of the
workspace `m1-tools.toml` (see the
[m1-tools configuration docs](https://github.com/C-Nucifora/m1-tools#configuration)).

## `m1-cfg-export`

A second binary that reuses the symbol model to export the parameter list a
project expects as `.m1cfg` XML, JSON, or CSV — to seed a new calibration
file, or inspect coverage with `--baseline parameters.m1cfg --missing-only`.
The export and T041 compare the same resolved project paths. Both accept
`Gain` and `Root.Gain` for a parameter declared as `Root.Gain`. A matching
path in another namespace stays intact. A baseline with duplicate paths
or a name matching two project components fails before any output is written.
Full inventories and XML exports also reject names that would become
ambiguous after removing the implicit `Root.` prefix.
A successful export can contain missing parameters. Use
`m1-typecheck --project Project.m1prj --select T041 --strict` to fail CI
when coverage is incomplete.

## Development

The CI gate is `cargo test`, `cargo clippy --all-targets -- -D warnings`, and
`cargo fmt --all -- --check`. A corpus gate (`tests/corpus.rs`) checks every
script of a real project pointed to by `M1_PROJECT`/`M1_CORPUS_PATH` (or a
sibling `m1-example/` checkout) and skips when absent. `docs/OBJECTS.md`
documents the M1 object model the symbol table implements. Example
identifiers in docs and fixtures are synthetic placeholders, not drawn from
any real project.

## License

GPL-3.0-or-later — see [LICENSE](LICENSE).

## Trademark

Independent, community-built open-source tooling for the MoTeC® M1 script
language. Not affiliated with, authorised, or endorsed by MoTeC Pty Ltd.
"MoTeC" and "M1" are trademarks of MoTeC Pty Ltd.

### M1 Build version selection

The project file selects validation automatically from its root `ProductVersion`.
Use `--completeness` to see the selected version.

`--m1-build-version 1.4.4.0981` selects the stable project-format profile;
`--m1-build-version 1.4.5.0556` selects the Beta profile. Without an override,
supported root `ProductVersion` metadata selects the profile. Missing or
unrecognized metadata defaults to 1.4.5.0556. An unsupported explicit version
is an error. This choice is independent of `--firmware`, which selects the
intrinsic catalogue.

Projects declaring a newer numeric FileFormat are rejected before checking.
Stable supports formats through 10108, and Beta through 10109.

Stable recognizes scalar `Signature ReturnType` declarations. Beta also
recognizes ordered `Returns/Return` declarations. Stable does not infer a
return type from a body when a signature is present. Legacy scalar return
checks apply in both profiles. For a known table and floating-point input,
`XAxisIndex` returns a float in stable and an integer in Beta. Other table
methods and unmodeled arguments remain unknown.

These profiles cover the verified signature and X-axis index differences; they do not promise complete compiler parity or multiple
return-value validation.

Library consumers can use `Project::load_for_build` or
`Project::from_xml_for_build` to override metadata, and `Project::build_version`
to inspect the selected profile. Profiles are stored per project.
