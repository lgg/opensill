"""Local protocol smoke tests. Run with Python 3; no dependencies or CI."""
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest

SCRIPT = Path(__file__).with_name("rpc-example.py")
LIMIT = 256 * 1024


def request(method="transform", text="Привет ёж", files=None):
    return {"jsonrpc": "2.0", "id": 1, "method": method,
            "params": {"selection": text, "application": "editor.exe", "files": files or []}}


class ProtocolTests(unittest.TestCase):
    def run_plugin(self, data):
        if not isinstance(data, bytes):
            data = json.dumps(data, ensure_ascii=False).encode("utf-8") + b"\n"
        result = subprocess.run([sys.executable, str(SCRIPT)], input=data,
                                capture_output=True, check=True, timeout=5,
                                env={**os.environ, "PYTHONIOENCODING": "cp1252"})
        self.assertEqual(result.stderr, b"")
        self.assertLessEqual(len(result.stdout), LIMIT)
        self.assertEqual(len(result.stdout.splitlines()), 1)
        return json.loads(result.stdout.decode("utf-8"))

    def test_unicode(self):
        self.assertEqual(self.run_plugin(request())["result"]["text"], "ПРИВЕТ ЁЖ")

    def test_paths_are_literal_strings(self):
        paths = ["C:/Привет.txt", "D:/missing file.txt"]
        self.assertEqual(self.run_plugin(request("join_paths", files=paths))["result"]["text"], "\n".join(paths))

    def test_unknown_method(self):
        self.assertEqual(self.run_plugin(request("unknown"))["error"]["code"], -32601)

    def test_invalid_params(self):
        for item in [request(text="a\0b"), request(files=[1]), request(text="x" * 65537)]:
            with self.subTest(item_type=type(item)):
                self.assertEqual(self.run_plugin(item)["error"]["code"], -32602)

    def test_invalid_request(self):
        self.assertEqual(self.run_plugin([])["error"]["code"], -32600)
        invalid = request()
        invalid["id"] = True
        self.assertEqual(self.run_plugin(invalid)["error"]["code"], -32600)

    def test_malformed_and_oversized_input(self):
        self.assertEqual(self.run_plugin(b"not JSON")["error"]["code"], -32700)
        self.assertEqual(self.run_plugin(b"\xff")["error"]["code"], -32700)
        self.assertEqual(self.run_plugin(b"x" * (LIMIT + 2))["error"]["code"], -32600)

    def test_escaped_payload(self):
        self.assertEqual(self.run_plugin(request(text="\x01" * 40000))["result"]["text"], "\x01" * 40000)

    def test_disabled_manifest_matches_methods(self):
        manifest = json.loads(SCRIPT.with_suffix(".json").read_text(encoding="utf-8"))
        self.assertIs(manifest["enabled"], False)
        self.assertEqual(manifest["schema"], 1)
        self.assertEqual({rule["action"]["method"] for rule in manifest["actions"]}, {"transform", "join_paths"})
        self.assertTrue(all(rule["action"]["type"] == "rpc" for rule in manifest["actions"]))


if __name__ == "__main__":
    unittest.main()
