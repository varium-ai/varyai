# Bundled official Hermes bootstrap

These unmodified upstream files come from NousResearch/hermes-agent commit
`b692dd169daf51821ea42d57d12e4f5aa5402f41`, retrieved on 2026-12-16.
`manifest.json` records their SHA-256 digests. The upstream MIT license and notice
are retained in `LICENSE`; VaryAI does not distribute upstream OAuth credentials.

The application embeds both scripts using `include_bytes!`, releases them into
a per-run temporary directory and invokes them with noninteractive arguments.
Windows uses `install.ps1`; macOS/Linux and Windows-to-WSL use `install.sh`. WSL
receives the translated path through `WSLENV`. A missing staged file fails instead
of downloading or falling back to a system pip installation. The temporary files
remain alive until the lifecycle child is finished or cancellation cleanup ends.

This removes the initial raw.githubusercontent.com bootstrap download. It does
not provide offline installation: upstream repository, runtime, tool and package
downloads still use the official installer's network behavior. Existing Hermes
updates still prefer `hermes update`; installer fallback uses this snapshot. The
bootstrap revision does not pin the installed Hermes release or all dependencies.

To update the snapshot, select and review one upstream commit; retrieve both
scripts and the license from that exact commit, without modifying them; update
the manifest; run digest, shell-syntax, PowerShell parse and lifecycle tests; and
record native Windows/macOS/WSL results separately. Never update from mutable
`main` at application runtime.
