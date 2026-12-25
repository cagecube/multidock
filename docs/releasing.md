# Making a release

1. Set the new version in the root `Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, and merge that into `main`.
2. Tag that commit with the same version, such as `git tag v0.2.0 && git push origin v0.2.0`.

GitHub Actions then runs all tests, builds the installers, installs, starts and uninstalls each one, and publishes them with a `SHA256SUMS` file. If any step fails, nothing is published. The app tells its users about the new version.

A pull request that changes the program builds and tests the installers too, without publishing.

To build installers for your own system, run `npm ci && npm run package` in `app/`. They appear in `target/release/bundle/`.

## Signing

The installers aren't signed yet, so macOS and Windows warn about them. Signing starts once these secrets exist under *Settings > Secrets and variables > Actions* on GitHub. **None of this has been tried**, because it needs accounts that the project doesn't have.

### Apple

Needs a paid Apple Developer account and a "Developer ID Application" certificate.

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE` | The certificate and its key, exported as a `.p12` file, in base64 |
| `APPLE_CERTIFICATE_PASSWORD` | The password of that file |
| `APPLE_SIGNING_IDENTITY` | The certificate's full name, `Developer ID Application: … (TEAMID)` |
| `APPLE_ID` | The email address of the Apple account, for notarization |
| `APPLE_PASSWORD` | An app-specific password for that account |
| `APPLE_TEAM_ID` | The team's ID |

### Windows

Needs a code signing certificate. Their keys usually live in a cloud service or on a device, and each provider has its own signing program.

| Secret | Value |
|---|---|
| `WINDOWS_SIGN_COMMAND` | The provider's command, with `%1` where the file goes |

The provider's program and its login must also be set up in `.github/workflows/release.yml`, before the step that builds the installers.
