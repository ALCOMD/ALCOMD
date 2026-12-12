# Transient MCP transport observations

On protected native IPC, hello may select the restricted `mcp-transport-observer` role. That connection can only publish `mcp.transport.report` using `mcp.transport.report.v1`. The MCP business connection uses its own restricted local role.

A report atomically replaces the reporter's in-memory snapshot. It includes a bounded set of actual connections, request stages and subscription streams. An optional bounded client name is display metadata. Core assigns public IDs and observation times. Reports exclude headers, request arguments, results, URLs and paths. The adjacent Schema and Core limits define maximum counts and bytes. Bad or unavailable observations do not block business.

`mcp.transport.snapshot({limit?})` uses `mcp.transport.read.v1`. Connection, request and stream groups require their respective read permissions. Core checks the principal of the calling connection or managed request. Rows have an adapter-reported source and expose freshness and truncation. Closing an IPC reporter forgets its rows, and stale reports expire. The Core runtime snapshot separately covers actual MCP adapter IPC.
