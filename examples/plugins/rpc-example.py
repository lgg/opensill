"""Reference JSON-RPC protocol. Package as an executable before using on Windows."""
import json
import sys

def handle(request):
    if request.get("jsonrpc") != "2.0" or request.get("method") != "transform":
        return {"jsonrpc": "2.0", "id": request.get("id"), "error": {"code": -32601, "message": "Method not found"}}
    text = request.get("params", {}).get("selection", "")
    return {"jsonrpc": "2.0", "id": request["id"], "result": {"text": text.upper()}}

if __name__ == "__main__":
    print(json.dumps(handle(json.loads(sys.stdin.readline())), ensure_ascii=False))
