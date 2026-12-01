# Declarative plugin SDK v1

Import a local JSON manifest in Custom actions; inspect it, then explicitly save. No automatic execution or network access. Each button must be clicked; URL, process and script actions require confirmation. The one-shot external JSON-RPC executable host is implemented experimentally. Long-running plugins, version negotiation, registry and OS sandboxing are still pending.

Example:
~~~json
{
  "schema": 1,
  "id": "web-tools",
  "name": "Web tools",
  "version": "1.0.0",
  "actions": [{
    "id": "search",
    "name": "Search selection",
    "trigger": {"type": "text_regex", "pattern": ".+"},
    "action": {"type": "url", "template": "https://www.google.com/search?q={selection}"}
  }]
}
~~~

Triggers: always, kind (empty/text/url/path/json), text_regex, application (executable basename), file_extension (without dot).
Actions: url (encoded selection), copy, program (absolute .exe + separate argument strings), power_shell (fixed command, no dynamic shell injection), ai (instruction opens explicit AI dialog).

## External RPC actions
Action type: rpc, fields executable (absolute .exe), args (literal array), method (identifier). OpenSill sends one JSON-RPC 2.0 object and closes stdin. Return one JSON object on stdout:
~~~json
{"jsonrpc":"2.0","id":1,"result":{"text":"result"}}
~~~
The input params contain selection and application. The executable runs only after native consent, with user permissions; it is NOT sandboxed. A 10-second timeout and 256 KB output cap protect the host, not the OS. Do not install unknown executables. Text results are shown and copied only explicitly. See examples/plugins/rpc-example.py.

Additional action types: http (url and method get/post; selection query parameter or JSON body, TLS/loopback only, confirmation), shortcut (chord such as Ctrl+Alt+M, confirmation, target app must still be active).

## Lifecycle
Rules and manifests may specify `enabled` (defaults to true for existing saved configurations). Imported and updated plugins enter the local catalog disabled; inspect, explicitly enable and save to activate. Installed manifests can be inspected, disabled, replaced or exported without running code. A user rule can be edited in place and validated before save. Filter custom actions by name, trigger or action type. Clear the filter to reorder custom rules; plugin manifests can also be reordered. A duplicated rule gets a distinct ID and starts disabled. Ordering, duplication and activation are not persisted until Save changes. The sample preview runs the actual core trigger matcher and template planner on manually entered test data, including source, application and paths. It never uses live clipboard/selection, runs a command, sends a request or writes settings. Native runtime review and validation still apply. Program and RPC rule drafts have a local executable picker; a picked path is not a permission grant and still requires the ordinary runtime review. Export writes a new file without overwriting existing files. The Custom actions editor can also export an explicitly checked subset of 1–40 authored actions as a reusable schema-1 manifest, with a chosen ID, name and version. The manifest starts disabled, preserves the selected rules' order and individual enabled states, and does not save settings or execute actions. Native authoring validation and the same bounded, non-overwriting file export apply.

## Built-in plugins
The independent core owns the built-in context action registry in `builtins.rs` (text, links, files, developer, AI). The desktop panel receives typed action IDs and binds them to local commands. Individual groups can be disabled in settings; extra translation languages are configurable. Disabled built-ins are removed from the context menu, not a security sandbox for IPC. The host still validates inputs and prompts for side effects.

On Windows the process host also creates a kill-on-close Job Object (maximum eight active processes), attaches the executable before sending selection data, and terminates attached descendants on completion/timeout. Launch and attachment are not atomic; this is lifetime containment for trusted plugins, not a sandbox or defense against hostile executables. If containment cannot be established, the action is rejected.

File-extension triggers also match copied multi-file lists (at least one matching extension). URL, copy and program arguments may use `{file}` for exactly one path or `{files}` for newline-separated paths; expansion is bounded and non-recursive. HTTP POST and RPC receive a `files` array; HTTP GET receives repeated `file` query parameters. Explicit consent covers path disclosure as well as text. Fixed PowerShell scripts cannot interpolate any placeholder.

When the selection or current clipboard is a single path in text form, it supplies the same path parameters as a copied file list. An explicit file list wins over text; actions requiring `{file}` are hidden when there is no single path. These are path strings, not proof of existence or permission. Native filesystem actions must still perform their own local-path checks.

### Additional context triggers

Schema 1 also accepts `{"type":"has_paths"}`, `{"type":"has_image"}`, and `{"type":"source","source":"selection"}` or `clipboard`. Paths include an explicit copied file list or a single selected textual path. `has_image` means native clipboard image availability, not image-file extension. It does not expose image bytes, grant filesystem access or upload an image; existing action payloads remain text, application name and path strings. Source triggers require actual content (text, paths or an available image); a paused/empty capture does not qualify. Older manifests remain valid.

HTTP confirmation shows the method and complete configured canonical endpoint (including its fixed query parameters), with the number of captured text bytes and paths. GET sends input in the query, which may be logged by the receiving server; POST sends JSON. Neither sends file contents or clipboard image bytes. Input-size limits are checked in both matching and dispatch; AI actions require nonblank usable text and an instruction. Fixed commands without dynamic arguments can remain available without a matching payload.

Installed plugin actions can be copied into the Custom actions editor as independent disabled rules with new identities, preserving their action/trigger definitions. This does not edit the installed manifest, activate copied actions or save preferences. The editor checks the existing catalog limits before duplication, authoring and import; native validation remains authoritative.

The sample-preview button can test a disabled rule by passing an enabled temporary copy to the pure preview planner. The editor labels this as a test of a disabled draft; the catalog entry, activation state and settings remain unchanged. No execution or external request occurs.


## Runnable reference plugin

The reference Python process in [rpc-example.py](../examples/plugins/rpc-example.py) supports two methods: `transform` uppercases the text and `join_paths` joins reviewed path strings without accessing the filesystem. It reads a single UTF-8 JSON request from stdin until EOF, then emits one UTF-8 JSON response to stdout (including a newline). Keep diagnostics off stdout. Both directions have a 256 KiB serialized payload budget; the input may contain at most 64 KiB of text and 64 KiB of path strings before JSON encoding, and the final encoded request is checked before the action is offered. A larger escaped JSON body can exceed the transport limit even when raw inputs fit.

[RPC manifest example](../examples/plugins/rpc-example.json) is disabled and points to an illustrative local executable, not an installed binary. To use it, build/package the Python example as a Windows executable using your own trusted development tools, replace both executable paths with the actual absolute local .exe path, import the manifest, inspect its rules and explicitly enable/save it. No Python runtime or packaging tool is installed or bundled by OpenSill. This example is not a security sandbox.

The protocol example can be exercised independently with Python 3 (no dependencies). Host matching, sample preview and dispatch use the same Rust RPC request encoder and size checks. HTTP matching and dispatch likewise use the same exact native consent text and destination planner.

Run the dependency-free example checks locally with `python examples/plugins/test_rpc_example.py -v`. The Rust core tests also load the checked-in manifest and validate its trigger and protocol plans. These checks do not install the plugin or execute any external service.
