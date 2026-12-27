"""Optional local interoperability test. Install the Python mcp SDK first.
Run with: python scripts/check-mcp.py /path/to/y2k-protocol
No GG credentials are used and no message is sent to GG.
"""
import asyncio
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile

import httpx
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from mcp.client.streamable_http import streamable_http_client


async def run():
    binary = str(Path(sys.argv[1]).resolve())
    token, secret = secrets.token_urlsafe(32), secrets.token_urlsafe(32)
    addr = "127.0.0.1:13777"
    base = "http://" + addr
    env = {k: v for k, v in os.environ.items() if not k.startswith("GG_")}
    env.update(GG_DB=":memory:", GG_BIND=addr, GG_HOOK_BIND="127.0.0.1:13778",
               GG_BOTMASTER_IP="192.0.2.1", GG_BOT_UIN="123456", GG_OWNER_UIN="654321",
               GG_MCP_TOKEN=token, GG_HOOK_SECRET=secret)
    with tempfile.TemporaryDirectory() as tmp:
        proc = subprocess.Popen([binary], env=env, cwd=tmp)
        try:
            async with httpx.AsyncClient(trust_env=False) as http:
                for _ in range(50):
                    if proc.poll() is not None:
                        raise RuntimeError("Broker failed to start, check ports 13777 and 13778")
                    try:
                        await http.get(base + "/")
                        break
                    except httpx.ConnectError:
                        await asyncio.sleep(.1)
                for uin in (999999, 654321):
                    result = await http.post("http://127.0.0.1:13778/gg/" + secret,
                                             params={"from": uin, "to": 123456},
                                             headers={"X-Real-IP": "192.0.2.1"},
                                             content="Test 🦀" if uin == 654321 else "spam")
                    assert result.status_code == 200
                    assert result.text == ("Zapisano wiadomość #1." if uin == 654321 else "")
                http.headers["Authorization"] = "Bearer " + token
                async with streamable_http_client(base + "/mcp", http_client=http) as (r, w, _):
                    async with ClientSession(r, w) as mcp:
                        init = await mcp.initialize()
                        assert init.serverInfo.name == "y2k-protocol"
                        assert len((await mcp.list_tools()).tools) == 8
                        data = await mcp.call_tool("gg_inbox", {})
                        assert [m["text"] for m in data.structuredContent["messages"]] == ["Test 🦀"]
            params = StdioServerParameters(command=binary, args=["mcp"],
                                           env={"GG_MCP_TOKEN": token, "GG_BIND": addr})
            async with stdio_client(params) as (r, w):
                async with ClientSession(r, w) as mcp:
                    init = await mcp.initialize()
                    assert init.serverInfo.name == "y2k-protocol"
                    data = await mcp.call_tool("gg_info", {})
                    assert data.structuredContent["counts"]["received"] == 1
        finally:
            proc.terminate()
            proc.wait()
    print("MCP HTTP + stdio + owner filter OK")


if __name__ == "__main__":
    asyncio.run(run())
