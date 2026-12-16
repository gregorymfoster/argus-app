"""Check the helper inside the actual .app with a disposable, empty Library."""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from jsonschema import Draft202012Validator


def catalog(exe, library, env, version, compact):
    command = [exe, "mcp", "--library", library]
    if compact:
        command.append("--compact")
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          env=env, text=True) as child:
        def send(method, number=None, params=None):
            message = dict(jsonrpc="2.0", method=method, params=params or {})
            if number is not None:
                message["id"] = number
            print(json.dumps(message), file=child.stdin, flush=True)
            if number is not None:
                response = json.loads(child.stdout.readline())
                assert response["id"] == number and "result" in response, response
                return response["result"]

        hello = send("initialize", 1, dict(protocolVersion="2025-06-18", capabilities={},
                                          clientInfo=dict(name="release", version="1")))
        assert hello["serverInfo"]["version"] == version, hello["serverInfo"]
        send("notifications/initialized")
        listing = send("tools/list", 2)
        names = set()
        for tool in listing["tools"]:
            assert tool["name"] not in names, tool["name"]
            names.add(tool["name"])
            Draft202012Validator.check_schema(tool["inputSchema"])
        assert {"agent_status", "render_photo", "review_selection", "run_export"} <= names
        if compact:
            assert {"find_tools", "read_tool", "run_tool"} <= names
            assert len(json.dumps(listing, separators=(",", ":")).encode()) < 17000
        else:
            assert {"inspect_export", "save_handoff", "import_folder"} <= names
        reply = send("tools/call", 3, dict(name="agent_status", arguments={}))
        status = json.loads(reply["content"][0]["text"])
        assert status["version"] == version and Path(status["library"]).samefile(library)
        child.stdin.close()
        assert child.wait(timeout=10) == 0
        print("Validated", len(names), "compact" if compact else "full", "tool schemas")


if __name__ == "__main__":
    exe, version = sys.argv[1:]
    with TemporaryDirectory() as tmp:
        library = Path(tmp) / "library"
        env = dict(os.environ, ARGUS_QUEUE="off", ARGUS_LOG_DIR=tmp)
        subprocess.run([exe, "list", "--library", library], env=env, check=True,
                       stdout=subprocess.DEVNULL)
        for compact in (False, True):
            catalog(exe, library, env, version, compact)
