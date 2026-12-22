import asyncio, json, os, sys
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

async def main(cmd, args):
    env = dict(os.environ, ANONYMIZED_TELEMETRY="false")
    async with stdio_client(StdioServerParameters(command=cmd, args=args, env=env)) as (r, w):
        async with ClientSession(r, w) as s:
            info = await s.initialize()
            print(info.server_info.name, info.server_info.version)
            tools = await s.list_tools()
            for t in tools.tools:
                print("-", t.name, json.dumps(t.input_schema.get("properties", {}))[:300])

asyncio.run(main(sys.argv[1], sys.argv[2:]))
