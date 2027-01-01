"""Run with uv run --with 'mcp>=1.20,<2' smoke.py. Reads public IANA and Python docs."""
import asyncio
import json
from pathlib import Path
import subprocess
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

EXE = Path(__file__).resolve().parent / "target/release/livy-agent.exe"
URL = "https://www.iana.org/help/example-domains"


async def main():
    params = StdioServerParameters(command=str(EXE), args=["mcp"])
    async with stdio_client(params) as (reader, writer):
        async with ClientSession(reader, writer) as session:
            await session.initialize()
            assert [t.name for t in (await session.list_tools()).tools] == ["livy_read"]
            for invalid in ["file:///C:/test", "https://localhost/", "https://127.0.0.1/"]:
                assert (await session.call_tool("livy_read", {"url": invalid})).isError
            result = await session.call_tool("livy_read", {"url": URL, "focus": "registration"})
            assert not result.isError
            page = json.loads(result.content[0].text)
            assert "not available for registration" in page["untrusted_text"]
            assert page["url"] == URL
            print("MCP initialize, list, local URL rejection and live read passed")
    run = subprocess.run([EXE, "read", "--markdown", "--jobs", "2", "--limit", "120",
                          URL, "file:///test", "https://docs.python.org/3/library/json.html"],
                         capture_output=True, timeout=40)
    assert run.returncode == 1
    a, b, c = map(json.loads, run.stdout.splitlines())
    assert a["url"] == URL and a["next_offset"] == 120 and "](" in a["untrusted_text"]
    assert b["index"] == 2 and "error" in b
    assert c["url"].startswith("https://docs.python.org/")
    print("CLI Markdown, pagination, parallel order and partial failure passed")


if __name__ == "__main__":
    asyncio.run(main())
