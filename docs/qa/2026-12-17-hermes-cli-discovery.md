# Hermes source CLI discovery

After uninstalling Desktop and installing the official source CLI, the native
macOS host had a real executable at the effective Hermes home under
hermes-agent/.hermes/bin/hermes. Its user-facing ~/.local/bin/hermes link still
targeted the removed Desktop bundle. Upstream source completion preserves a
convenience command owned by a different installation, so successful installation
does not guarantee that PATH points to the new launcher.

Add the official source install's stable .hermes/bin directory to the shared
search path used by presence detection and CLI enumeration/version discovery.
Use the effective Hermes home/hermes-agent default or explicit HERMES_INSTALL_DIR.
macOS/Linux use hermes; Windows retains its existing hermes.cmd/exe candidates.
Only an actual command file establishes presence: configuration, managed runtime
directories and broken links alone remain insufficient. Do not overwrite user
shell links, modify configuration, execute setup or change PATH during detection.

The existing Hermes/all-Agent coverage matrix records this follow-up before
implementation. Other Agent adapters, presentation and lifecycle are unchanged.
Synthetic regressions cover the default/custom source checkout, absent command,
installed command and removal, alongside the prior retained-data uninstall case.
Native macOS visual confirmation and Windows CI results are recorded separately.

On the native macOS host, reopened the rebuilt development VaryAI instance.
Tools / Agent showed 20 installed / 1 uninstalled and the Hermes CLI row with
its existing model selector and enabled connection. No Desktop Launch button
was introduced. The broken Desktop convenience link and CLI installation were
left untouched, and the gateway was running. This verifies installation presence,
not a native CLI conversation or Windows execution.

Final local checks on macOS arm64 at 459a9efe plus this change: all 17 presence
tests, full workspace Rust tests (backend 6182 passed / 2 ignored; history 350
passed / 6 ignored and remaining integration/library suites), workspace Clippy,
cargo check, Rust formatting, typecheck, renderer build, all 5165 frontend tests,
frontend formatting, production audit and CI-policy/sharding/installer helper
tests passed. Windows native acceptance is pending for the pushed revision.
