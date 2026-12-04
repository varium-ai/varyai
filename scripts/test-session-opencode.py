#!/usr/bin/env python3
"""Verify OpenCode 1.x imports and subsequent prompts on macOS with an in-process, offline provider."""

import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile


TEST = "session_manager::history::handoff::opencode::tests::installed_v1_import_and_export_both_sources"
SESSIONS = {"Codex": "ses_0123456789abcdefABCDEFGHIJ", "Claude": "ses_1123456789abcdefABCDEFGHIJ"}

OFFLINE_PROVIDER = """
export function createOffline() {
  return {
    languageModel(modelId) {
      return {
        specificationVersion: "v3", provider: "fixture", modelId, supportedUrls: {},
        async doStream({prompt}) {
          const history = JSON.stringify(prompt);
          const verified = ["Fixture prompt", "Fixture reply", "Followup probe"]
            .every(text => history.includes(text));
          const answer = (verified ? "Verified continuation " : "Selected model ") + modelId;
          const stream = new ReadableStream({
            start(controller) {
              const id = "answer";
              for (const part of [
                {type: "stream-start", warnings: []},
                {type: "text-start", id},
                {type: "text-delta", id, delta: answer},
                {type: "text-end", id},
                {type: "finish", finishReason: {unified: "stop", raw: "stop"},
                 usage: {inputTokens: {total: 0}, outputTokens: {total: 0}}}
              ]) controller.enqueue(part);
              controller.close();
            }
          });
          return {stream};
        }
      };
    }
  };
}
"""


def fixture(work, binary, repo, configured):
    cli = work / "sandboxed-cli"
    profile = '(version 1)(allow default)(deny network*)(deny file-read* file-write* (subpath "/Users"))'
    cli.write_text(f'#!/bin/sh\nexec /usr/bin/sandbox-exec -p {shlex.quote(profile)} {shlex.quote(binary)} "$@"\n')
    cli.chmod(0o700)
    provider = work / "offline.mjs"
    provider.write_text(OFFLINE_PROVIDER)
    env = {"PATH": os.environ["PATH"], "HOME": str(work), "TMPDIR": str(work),
           "XDG_DATA_HOME": str(work / "data"), "XDG_CONFIG_HOME": str(work / "config"),
           "XDG_CACHE_HOME": str(work / "cache"), "XDG_STATE_HOME": str(work / "state"),
           "OPENCODE_DISABLE_MODELS_FETCH": "1", "OPENCODE_DISABLE_AUTOUPDATE": "1",
           "OPENCODE_DISABLE_PROJECT_CONFIG": "1", "OPENCODE_PURE": "1", "NO_COLOR": "1"}
    if configured:
        env["OPENCODE_DB"] = str(work / "external.db")
    config_file = work / "config/opencode/opencode.json"
    config_file.parent.mkdir(parents=True)

    def install_transport(pid, mid):
        sdk = provider.as_uri()
        model = {"name": mid, "provider": {"npm": sdk}}
        config = {"enabled_providers": [pid], "provider": {pid: {"npm": sdk, "models": {mid: model}}}}
        if configured:
            config["model"] = f"{pid}/{mid}"
        config_file.write_text(json.dumps(config))

    if configured:
        install_transport("fixture", "offline · QA")
    test_env = {k: v for k, v in os.environ.items()
                if not k.startswith(("OPENCODE_", "XDG_"))}
    test_env.update({k: v for k, v in env.items() if k not in ("HOME", "TMPDIR")})
    test_env.update(VARY_TEST_OPENCODE=str(cli), VARY_TEST_OPENCODE_DIR=str(work),
                    CC_SWITCH_TEST_HOME=str(work))
    test_exe = os.environ.get("VARY_TEST_RUST_EXECUTABLE")
    args = ([test_exe, TEST, "--ignored", "--exact"] if test_exe else
            ["cargo", "test", "--offline", "--manifest-path", "src-tauri/Cargo.toml", "--lib",
             TEST, "--", "--ignored", "--exact"])
    subprocess.run(args, cwd=repo, check=True, env=test_env)

    def native(*args):
        result = subprocess.run([cli, *args], cwd=work / "fixture space & (project)",
                                env=env, capture_output=True, timeout=30, check=True)
        return result.stdout.decode()

    exported = json.loads(native("export", SESSIONS["Codex"]))
    selected = exported["messages"][0]["info"]["model"]
    pid, mid = selected["providerID"], selected["modelID"]
    if configured:
        assert (pid, mid) == ("fixture", "offline · QA")
    else:
        # At carry time the target was empty. Replace only the transport for
        # its discovered model, leaving the native default selection unset.
        install_transport(pid, mid)
    assert f"Selected model {mid}" in native("run", "Independent fresh session")
    for source, session in SESSIONS.items():
        assert f"Verified continuation {mid}" in native("run", "--session", session, "Followup probe")
        print(f"{'Configured' if configured else 'Clean'} {source} to OpenCode passed using {pid}/{mid}")


def main():
    if sys.platform != "darwin":
        sys.exit("This sandbox-exec native check requires macOS.")
    binary = shutil.which("opencode")
    if not binary:
        sys.exit("Install the OpenCode CLI to run this check.")
    repo = Path(__file__).resolve().parents[1]
    for configured in (False, True):
        with tempfile.TemporaryDirectory(prefix="vary-opencode-test-") as temporary:
            fixture(Path(temporary).resolve(), binary, repo, configured)


if __name__ == "__main__":
    main()
