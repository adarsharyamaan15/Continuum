# Contributing to Continuum

Read the [architecture](docs/ARCHITECTURE.md), [provider integrations](docs/PROVIDER_INTEGRATIONS.md), and [security model](docs/SECURITY.md) before changing related behavior. Document architectural changes in an ADR under `docs/adr/`.

## Development conventions

- Use explicit error handling and strict types. Avoid `unwrap()` in production code.
- Explain new dependencies in the pull request.
- Spawn processes with argument vectors, without shell interpolation.
- Preserve workspace safety checks and provider-managed authentication.
- Distinguish live verification, documented behavior, and simulation in provider claims.
- Label simulated data as mock.

## Validation

Follow the [development checks](README.md#development-checks) for both Cargo workspaces and the desktop frontend. Include the checks run and any remaining limitations in the pull request. Live provider tests are opt-in and may consume provider usage; they are excluded from default test runs.

## Documentation changes

Keep current behavior separate from planned features and historical test results. Check implementation claims against the relevant source, preserve provider and security limitations, and omit local account details, machine-specific paths, and internal planning instructions. Documentation-only changes should include a check of relative links and examples; provider execution is not required.

## License

Continuum is licensed under [MIT](LICENSE). Submit contributions under the same license.
