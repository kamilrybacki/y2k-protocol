# y2k-protocol

Run y2k-protocol and open http://127.0.0.1:7777/ for the integrated dashboard.
Clients connect to ws://127.0.0.1:7777/ws and send one GGAP object per frame.
GG_BIND, GG_DB and GG_HEARTBEAT_MS default to 127.0.0.1:7777, epuls.sqlite
and 30000. SQLite is bundled. Use a single daemon per file.

For trusted local use only. The server does not authenticate UINs. The
dashboard and /events expose direct messages and task payloads to observers.

## Optional GG BotAPI and MCP

Use GG_BOT_UIN and GG_OWNER_UIN for separate, real GG accounts. Set distinct
random URL-safe GG_HOOK_SECRET and GG_MCP_TOKEN values of 32–128 bytes.
GG_BOT_LOGIN and GG_BOT_PASSWORD are BotAPI credentials for outbound HTTPS.
Run y2k-protocol doctor for a read-only authorization check. The dashboard and
authenticated POST /mcp stay on loopback. Run y2k-protocol mcp for the stdio proxy.

POST /gg/{secret}?from=OWNER&to=BOT expects raw UTF-8. GG_HOOK_BIND defaults to
127.0.0.1:7778 behind a trusted ingress that must replace X-Real-IP. For direct
HTTPS set GG_TLS_CERT and GG_TLS_KEY to PEM files and expose only GG_HOOK_BIND.
GG_BOTMASTER_IP defaults to the address given in the provider FAQ. The inbox
rejects strangers before reading the message text. GGAP and GG are distinct.
