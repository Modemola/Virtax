"""`already mcp` with the official MCP client, and somebody in the person's place. Needs no cluster.

    pip install mcp==2.4.1; ALREADY=... python3 tests/mcp_test.py
"""
import asyncio, json, os, socket, tempfile, threading, time

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

state = tempfile.mkdtemp(); os.makedirs(f"{state}/already")
server = StdioServerParameters(command=os.environ["ALREADY"], args=["mcp", "my/shop"], env={"XDG_STATE_HOME": state})


async def main():
    async with stdio_client(server) as (read, write), ClientSession(read, write) as session:
        assert (await session.initialize()).server_info.name == "already"
        assert [tool.name for tool in (await session.list_tools()).tools] == ["run"]
        nobody = await session.call_tool("run", {"command": "ls", "why": "to see"})
        assert nobody.is_error and "already ask my/shop" in nobody.content[0].text
        listener = socket.socket(socket.AF_UNIX); listener.bind(f"{state}/already/my_shop.ask"); listener.listen()
        asked = []
        def person():
            for number in range(3):
                at, _ = listener.accept()
                asked.append(json.loads(at.makefile().readline()))
                def reply(at=at, number=number):
                    time.sleep([12, 0.5, 0][number])  # they may answer in another order
                    if number < 2: at.sendall((json.dumps({"text": f"{number}: \u00e9\n", "failed": number == 1}) + "\n").encode())
                    at.close()
                threading.Thread(target=reply).start()
        threading.Thread(target=person, daemon=True).start()
        progress = []
        async def saw(*said): progress.append(said)
        calls = []
        for number in range(3):
            calls.append(asyncio.create_task(session.call_tool("run", {"command": f"a\nb {number}", "why": "w"}, progress_callback=saw)))
            while len(asked) <= number: await asyncio.sleep(0.01)
        slow, fast, closed = await asyncio.gather(*calls)
        assert asked[0] == {"command": "a\nb 0", "why": "w"}, asked
        assert (slow.content[0].text, slow.is_error) == ("0: \u00e9\n", False) and (fast.content[0].text, fast.is_error) == ("1: \u00e9\n", True)
        assert closed.is_error and "it has not run" in closed.content[0].text
        assert progress, "a client is kept from giving up"
    print("OK: the official client agrees")


asyncio.run(asyncio.wait_for(main(), 40))
