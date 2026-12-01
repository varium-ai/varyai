"""Offline native resume smoke. No personal sessions, tools, tokens or cloud provider."""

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
        messages = json.dumps(data.get("input" if codex else "messages", []))
        matched = all(s in messages for s in ["AMBER-7319", "Which code was recorded?"])
        if matched:
            seen.add("codex" if codex else "claude")
        text = "AMBER-7319" if matched else "NO_CONTEXT"
        if codex:
            item = dict(
                type="message",
                id="msg_fixture",
                role="assistant",
                status="completed",
                content=[dict(type="output_text", text=text, annotations=[])],
            )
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
                (
                    "response.output_item.added",
                    {"output_index": 0, "item": dict(item, content=[])},
                ),
                (
                    "response.output_text.delta",
                    {
                        "item_id": item["id"],
                        "output_index": 0,
                        "content_index": 0,
                        "delta": text,
                    },
                ),
                ("response.output_item.done", {"output_index": 0, "item": item}),
                ("response.completed", {"response": response}),
            ]
        else:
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
                    {"index": 0, "content_block": dict(type="text", text="")},
                ),
                (
                    "content_block_delta",
                    {"index": 0, "delta": dict(type="text_delta", text=text)},
                ),
                ("content_block_stop", {"index": 0}),
                (
                    "message_delta",
                    {
                        "delta": dict(stop_reason="end_turn", stop_sequence=None),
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
            ("claude", ["--bare", "--strict-mcp-config", "--tools", "", "-p"]),
            ("codex", ["exec", "--skip-git-repo-check"]),
        ]:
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
        subprocess.run(
            [
                "cargo",
                "test",
                "--manifest-path",
                str(REPO / "src-tauri/Cargo.toml"),
                "--lib",
                "session_manager::history::tests::native_smoke_publish",
                "--",
                "--ignored",
                "--exact",
            ],
            env=dict(os.environ, **scope, CODEX_SQLITE_HOME=str(codex)),
            cwd=REPO,
            check=True,
        )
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
        for name, args in commands.items():
            result = subprocess.run(
                [bins[name], *args, "Which code was recorded?"],
                env=env,
                cwd=cwd,
                capture_output=True,
                timeout=60,
            )
            valid = (
                result.returncode == 0
                and name in seen
                and b"AMBER-7319" in result.stdout
            )
            print(
                f"{name}: exit={result.returncode}, earlier and next turn seen={name in seen}, reply verified={valid}",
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
