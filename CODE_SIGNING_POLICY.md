# Code signing policy

## Current status

A free code-signing application has been submitted to the
[SignPath Foundation](https://signpath.org/) and is **pending approval**.
Until it is approved, Windows binaries are **unsigned** and Windows
SmartScreen may show a warning on first run. Once approved:

Free code signing provided by SignPath.io, certificate by SignPath Foundation.

## What gets signed

Only Windows binaries built by GitHub Actions
(`.github/workflows/build-windows.yml`) from tagged releases of
https://github.com/intN9/intn9-music-warehouse are submitted for signing.
No locally built binaries are signed. The maintainer reviews and approves
each signing request manually in SignPath before a signed binary is
published.

## How CI is wired

The workflow contains a signing step that is skipped unless all of the
following are configured in the repository (Settings → Secrets and
variables → Actions), so CI stays green while approval is pending:

- Secret `SIGNPATH_API_TOKEN`
- Variable `SIGNPATH_ORGANIZATION_ID`
- Variable `SIGNPATH_PROJECT_SLUG`
- Variable `SIGNPATH_SIGNING_POLICY_SLUG`
- Variable `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG`

When configured, CI uploads the unsigned build as an artifact, submits
that exact artifact to SignPath via
`signpath/github-action-submit-signing-request`, waits for the
maintainer's manual approval, and uploads the signed result as a
separate artifact. The unsigned artifact is always produced, signed or
not, so every release binary is traceable to a public CI run.
