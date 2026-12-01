"""One-shot UTF-8 JSON-RPC v1 example; package as a Windows .exe to use it."""
import json
import sys

LIMIT = 256 * 1024


def error(request_id, code, message):
    return {"jsonrpc": "2.0", "id": request_id, "error": {"code": code, "message": message}}


def handle(request):
    if not isinstance(request, dict):
        return error(None, -32600, "Invalid request")
    request_id = request.get("id")
    if request.get("jsonrpc") != "2.0" or type(request_id) is not int or request_id != 1:
        return error(None, -32600, "Invalid request")
    method = request.get("method")
    if method not in ("transform", "join_paths"):
        return error(request_id, -32601, "Method not found")
    params = request.get("params")
    if not isinstance(params, dict):
        return error(request_id, -32602, "Invalid params")
    text, app, files = params.get("selection"), params.get("application"), params.get("files")
    if not isinstance(text, str) or not isinstance(app, str) or not isinstance(files, list) or len(files) > 100:
        return error(request_id, -32602, "Invalid params")
    if any(not isinstance(path, str) for path in files) or any("\0" in value for value in [text, app, *files]):
        return error(request_id, -32602, "Invalid params")
    try:
        if len(text.encode("utf-8")) > 65536 or len(app.encode("utf-8")) > 260 or sum(len(path.encode("utf-8")) for path in files) > 65536:
            return error(request_id, -32602, "Invalid params")
    except UnicodeError:
        return error(request_id, -32602, "Invalid Unicode")
    result = text.upper() if method == "transform" else "\n".join(files)
    return {"jsonrpc": "2.0", "id": request_id, "result": {"text": result}}


def encode(response):
    data = json.dumps(response, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    if len(data) + 1 > LIMIT:
        return json.dumps(error(response.get("id"), -32000, "Result exceeds size limit"), separators=(",", ":")).encode("utf-8")
    return data


def main():
    # The host writes one bounded request plus newline and closes stdin.
    # Binary streams avoid Windows locale-dependent pipe encodings.
    data = sys.stdin.buffer.read(LIMIT + 2)
    try:
        if len(data) > LIMIT + 1:
            response = error(None, -32600, "Request exceeds size limit")
        else:
            response = handle(json.loads(data.decode("utf-8")))
    except (ValueError, UnicodeError, RecursionError):
        response = error(None, -32700, "Parse error")
    sys.stdout.buffer.write(encode(response) + b"\n")


if __name__ == "__main__":
    main()
