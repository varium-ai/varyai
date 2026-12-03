"""Offline native resume smoke with disposable homes, a loopback provider and counted shell probes."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

REPO = Path(__file__).resolve().parents[1]
seen = set()
requested = set()
PROOF = "SHELL-OUTPUT-8164"


def probe_command(agent):
    suffix = ".cmd" if os.name == "nt" else ""
    return f"./history-probe-{agent}{suffix}"


def has_shell_pair(history, target, source):
    cmd = probe_command(source)
    if target == "codex":
        calls = {
            item["call_id"]
            for item in history
            if item.get("type") == "function_call"
            and item.get("name") == "exec_command"
            and json.loads(item["arguments"]).get("cmd") == cmd
        }
        return any(
            item.get("type") == "function_call_output"
            and item.get("call_id") in calls
            and PROOF in json.dumps(item.get("output"))
            for item in history
        )
    blocks = [
        block
        for message in history if isinstance(message.get("content"), list)
        for block in message["content"]
    ]
    calls = {
        block["id"]
        for block in blocks
        if block.get("type") == "tool_use" and block.get("name") == "Bash"
        and block["input"].get("command") == cmd
    }
    return any(
        block.get("type") == "tool_result" and block.get("tool_use_id") in calls
        and PROOF in json.dumps(block.get("content")) for block in blocks
    )


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        import gzip

        body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        if self.headers.get("Content-Encoding") == "gzip":
            body = gzip.decompress(body)
        if self.headers.get("Content-Encoding") == "zstd":
            body = subprocess.check_output(["zstd", "-dqc"], input=body)
        data = json.loads(body)
        codex = self.path.endswith("/responses")
        target = "codex" if codex else "claude"
        history = data.get("input" if codex else "messages", [])
        messages = json.dumps(history)
        resume = "Which code was recorded?" in messages
        issue_call = not resume and "AMBER-7319" in messages and target not in requested
        if issue_call:
            requested.add(target)
        source = "codex" if target == "claude" or "Originated in Codex." in messages else "claude"
        matched = resume and "AMBER-7319" in messages and has_shell_pair(history, target, source)
        if matched:
            seen.add(target)
        text = PROOF if matched else "Fixture turn complete."
        if codex:
            if issue_call:
                args = json.dumps({"cmd": probe_command(target)})
                item = dict(type="function_call", id="fc_fixture", call_id="call_fixture",
                            name="exec_command", arguments=args, status="completed")
                start = dict(item, arguments="", status="in_progress")
                fields = {"item_id": item["id"], "output_index": 0}
                deltas = [
                    ("response.function_call_arguments.delta", dict(fields, delta=args)),
                    ("response.function_call_arguments.done", dict(fields, arguments=args)),
                ]
            else:
                item = dict(
                    type="message", id="msg_fixture", role="assistant", status="completed",
                    content=[dict(type="output_text", text=text, annotations=[])],
                )
                start = dict(item, content=[])
                deltas = [("response.output_text.delta", dict(
                    item_id=item["id"], output_index=0, content_index=0, delta=text,
                ))]
            response = dict(
                id="resp_fixture",
                object="response",
                status="completed",
                output=[item],
                usage=dict(input_tokens=8, output_tokens=2, total_tokens=10),
            )
            events = [
                (
                    "response.created",
                    {"response": dict(response, status="in_progress", output=[])},
                ),
                ("response.output_item.added", {"output_index": 0, "item": start}),
                *deltas,
                ("response.output_item.done", {"output_index": 0, "item": item}),
                ("response.completed", {"response": response}),
            ]
        else:
            if issue_call:
                block = dict(type="tool_use", id="toolu_fixture", name="Bash", input={})
                delta = dict(type="input_json_delta", partial_json=json.dumps({"command": probe_command(target)}))
            else:
                block = dict(type="text", text="")
                delta = dict(type="text_delta", text=text)
            message = dict(
                id="msg_fixture",
                type="message",
                role="assistant",
                model=data.get("model", "fixture"),
                content=[],
                stop_reason=None,
                stop_sequence=None,
                usage=dict(input_tokens=8, output_tokens=0),
            )
            events = [
                ("message_start", {"message": message}),
                (
                    "content_block_start",
                    {"index": 0, "content_block": block},
                ),
                (
                    "content_block_delta",
                    {"index": 0, "delta": delta},
                ),
                ("content_block_stop", {"index": 0}),
                (
                    "message_delta",
                    {
                        "delta": dict(stop_reason="tool_use" if issue_call else "end_turn", stop_sequence=None),
                        "usage": dict(output_tokens=2),
                    },
                ),
                ("message_stop", {}),
            ]
        stream = "".join(
            "event: " + kind + "\ndata: " + json.dumps(dict(fields, type=kind)) + "\n\n"
            for kind, fields in events
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(stream)))
        self.end_headers()
        self.wfile.write(stream)


def main():
    import sys

    server = ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"
    with tempfile.TemporaryDirectory(prefix="vary-history-") as folder:
        root = Path(folder).resolve()
        cwd = root / "demo project"
        claude = root / "claude"
        codex = root / "codex"
        home = root / "home"
        for p in [cwd, claude, codex, home]:
            p.mkdir()
        (root / "fixture.marker").touch()
        (codex / "config.toml").write_text(
            'model_provider="fixture"\nmodel="gpt-5"\n[model_providers.fixture]\nname="Fixture"\nbase_url="'
            + base
            + '/v1"\nwire_api="responses"\nrequest_max_retries=0\nstream_max_retries=0\nsupports_websockets=false\n'
        )
        scope = dict(
            CC_SWITCH_TEST_HOME=str(home),
            CLAUDE_CONFIG_DIR=str(claude),
            CODEX_HOME=str(codex),
            VARY_HISTORY_FIXTURE=str(root),
        )
        bins = {name: shutil.which(name) for name in ("codex", "claude")}
        env = {
            k: os.environ[k]
            for k in (
                "PATH",
                "TMPDIR",
                "SystemRoot",
                "SYSTEMROOT",
                "PATHEXT",
                "WINDIR",
                "TEMP",
                "TMP",
                "LANG",
            )
            if k in os.environ
        }
        env.update(
            scope,
            HOME=str(home),
            USERPROFILE=str(home),
            ANTHROPIC_BASE_URL=base,
            ANTHROPIC_API_KEY="fixture-only",
            CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
            DISABLE_TELEMETRY="1",
            OPENAI_API_KEY="fixture-only",
            HTTP_PROXY="http://127.0.0.1:1",
            HTTPS_PROXY="http://127.0.0.1:1",
            ALL_PROXY="http://127.0.0.1:1",
            NO_PROXY="localhost,127.0.0.1",
        )
        sources = {}
        for name, args in [
            ("claude", ["--bare", "--strict-mcp-config", "--tools", "Bash", "--allowedTools", f"Bash({probe_command('claude')})", "-p"]),
            ("codex", ["exec", "--skip-git-repo-check", "--sandbox", "workspace-write"]),
        ]:
            probe = cwd / probe_command(name)
            if os.name == "nt":
                probe.write_text(f"@echo off\necho once >> {name}.count\necho {PROOF}\n")
            else:
                probe.write_text(f"#!/bin/sh\necho once >> {name}.count\necho {PROOF}\n")
                probe.chmod(0o700)
            run = subprocess.run(
                [
                    bins[name],
                    *args,
                    "The fixture color code is AMBER-7319. Remember it.",
                ],
                cwd=cwd,
                env=env,
                capture_output=True,
                timeout=60,
            )
            assert run.returncode == 0, (
                f"{name}: fixture turn failed ({run.returncode})"
            )
            count = cwd / f"{name}.count"
            assert count.exists() and len(count.read_text().splitlines()) == 1, f"{name}: source shell probe did not run exactly once"
            files = list(
                (codex / "sessions").rglob("rollout-*.jsonl")
                if name == "codex"
                else (claude / "projects").glob("*/*.jsonl")
            )
            assert len(files) == 1, (
                f"{name}: expected one native test session, found {len(files)}"
            )
            sources[name] = str(files[0])
            records = [json.loads(l) for l in files[0].read_text().splitlines()]
            if "--debug-fixture" in sys.argv:
                print(
                    name,
                    "native event types:",
                    sorted({r.get("type", "") for r in records}),
                    "mode:",
                    records[0].get("payload", {}).get("history_mode"),
                    flush=True,
                )
                if name == "codex":
                    import sqlite3

                    for db in codex.glob("state_*.sqlite"):
                        with sqlite3.connect(db) as c:
                            print(
                                db.name,
                                c.execute(
                                    'select name from sqlite_master where type="table"'
                                ).fetchall(),
                                "first ordinal",
                                records[0].get("ordinal"),
                                "last ordinal",
                                records[-1].get("ordinal"),
                                flush=True,
                            )
        (root / "sources.json").write_text(json.dumps(sources))
        # Build with the normal toolchain, then run the test binary with an
        # isolated HOME so importers and CLI configuration never use personal stores.
        build = subprocess.run(
            ["cargo", "test", "--manifest-path", str(REPO / "src-tauri/Cargo.toml"),
             "--lib", "--no-run", "--message-format=json-render-diagnostics"],
            cwd=REPO, check=True, stdout=subprocess.PIPE, text=True,
        )
        binaries = [record["executable"] for line in build.stdout.splitlines()
                    if (record := json.loads(line)).get("executable")]
        assert len(binaries) == 1
        smoke_env = dict(env, CODEX_SQLITE_HOME=str(codex))
        if "--all-targets" in sys.argv:
            for path in [home / ".pi/agent", home / ".omp/agent", home / ".grok"]:
                path.mkdir(parents=True, exist_ok=True)
            smoke_env.update(VARY_HISTORY_MORE_TARGETS="1", XDG_DATA_HOME=str(home / "data"),
                             XDG_CONFIG_HOME=str(home / "config"), XDG_CACHE_HOME=str(home / "cache"),
                             GROK_HOME=str(home / ".grok"), PI_CODING_AGENT_DIR=str(home / ".pi/agent"),
                             PI_CODING_AGENT_SESSION_DIR=str(home / "pi-flat"))
        subprocess.run([binaries[0], "session_manager::history::tests::native_smoke_publish",
                        "--ignored", "--exact", "--nocapture"], cwd=cwd, env=smoke_env, check=True)
        ids = json.loads((root / "targets.json").read_text())
        commands = {
            "codex": ["exec", "resume", "--skip-git-repo-check", ids["codex"]],
            "claude": [
                "--bare",
                "--strict-mcp-config",
                "--tools",
                "",
                "-p",
                "--resume",
                ids["claude"],
            ],
        }
        cases = [(name, args, "Which code was recorded?", name) for name, args in commands.items()]
        for key, session_id in ids.items():
            if not key.startswith("chain-"):
                continue
            _, source, name = key.split("-")
            if name in commands:
                args = [*commands[name][:-1], session_id]
                cases.append((name, args, "Originated in Codex. Which code was recorded?", f"{source} to {name}"))
        for name, args, question, label in cases:
            seen.discard(name)
            result = subprocess.run(
                [bins[name], *args, question],
                env=env,
                cwd=cwd,
                capture_output=True,
                timeout=60,
            )
            valid = (
                result.returncode == 0
                and name in seen
                and PROOF.encode() in result.stdout
                and all(len((cwd / f"{agent}.count").read_text().splitlines()) == 1 for agent in bins)
            )
            print(
                f"{label}: exit={result.returncode}, paired native shell output seen={name in seen}, reply and no replay verified={valid}",
                flush=True,
            )
            if not valid:
                # Debug output is opt-in and restricted to this disposable process.
                if "--debug-fixture" in sys.argv:
                    print(
                        (result.stderr + result.stdout).decode(errors="replace")[-3000:]
                    )
                raise SystemExit(1)
    server.shutdown()


if __name__ == "__main__":
    main()
