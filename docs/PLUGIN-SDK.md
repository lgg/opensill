# Declarative plugin SDK v1

Import a local JSON manifest in Custom actions; inspect it, then explicitly save. No automatic execution or network access. Each button must be clicked; URL, process and script actions require confirmation. Native binary plugin hosting, version negotiation and a registry are still pending.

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
