# Sikkatu in Operit over MCP

The way to work with Sikkatu in Operit is its package: [operit.md](operit.md). It has the screen
with the house, starts the server itself and waits for long operations. This page is for who
wants the same operations as an MCP server. The tools are named like the operations with `_` for
the dot (`model_summary`); a call is written to the journal with `actor: agent` and
`channel: mcp`.

Operit ends a call over MCP after 60 seconds. Sikkatu answers before that: an operation that
takes longer comes back as a job, and the tool `job_get` waits for its end.

## Over HTTP

Operit 1.12.2 talks to such a server by itself: nothing has to be installed.

1. The server has to be there. The screen of the package starts it; without the package start it
   in the terminal of Operit, after every start of Operit:

   ```
   mkdir -p ~/.sikkatu/projects
   [ -s ~/.sikkatu/token ] || sikkatu token new ~/.sikkatu/token
   sikkatu serve --token-file ~/.sikkatu/token --projects-dir ~/.sikkatu/projects --detach ~/.sikkatu/serve.log
   ```

2. `cat ~/.sikkatu/token` shows the token. It is a key to your houses: put it nowhere else.
3. Package Manager, tab **MCP**, **+**, **Config Import**, this text with the token in it:

   ```json
   {
     "mcpServers": {
       "sikkatu": {
         "type": "streamable_http",
         "url": "http://127.0.0.1:8790/mcp",
         "headers": { "Authorization": "Bearer TOKEN" }
       }
     }
   }
   ```

   The same by hand: **Remote**, host address `http://127.0.0.1:8790/mcp`, connection type
   `httpStream`, bearer token the text of the file.

## Over stdio

Here Operit starts `sikkatu mcp` through its bridge, a program for Node in its Linux. In 1.12.2
that takes some work by hand, and the bridge has to be started again after every start of
Operit. Take it only when the server over HTTP cannot be used.

1. `node` and `pnpm` in the Linux of Operit.
2. Operit counts a server with a command of its own as installed only when these two are there,
   the second one not empty:

   ```
   mkdir -p /sdcard/Download/Operit/mcp_plugins/sikkatu ~/mcp_plugins/sikkatu
   touch ~/mcp_plugins/sikkatu/installed
   ```

3. **Config Import**, as above:

   ```json
   {
     "mcpServers": {
       "sikkatu": {
         "command": "/root/.sikkatu/bin/sikkatu",
         "args": ["mcp", "--projects-dir", "/root/.sikkatu/projects"]
       }
     }
   }
   ```

4. After every start of Operit: `node ~/bridge/index.js 8752` in its terminal. An error that
   names the port 8751 means that nobody listens on 8752.

The bridge ends a server that was not asked for five minutes and starts it again with the next
call. An operation that is at work then is lost with it; the journal tells whether it was made.

## What the model may do

The Tool Permissions of Operit hold for these tools as for any other: Ask, Always allow, Forbid.
Forbid the model the terminal of Operit (`super_admin:terminal`, `super_admin:shell`): through it
a model could go round the checks of Sikkatu.

## The link to SikkatuCAD

SikkatuCAD, on the same tablet, shows the files of a house. Its HTTP API answers on
`127.0.0.1:8765` and can be reached from the Linux of Operit. Switch it on once on the screen
**API** of SikkatuCAD; port and token stand there. Then write them into the project, where only
you can read them:

```
cd ~/.sikkatu/projects/house
mkdir -p inputs/local
printf '{"cad_api": {"port": 8765, "token": "%s"}}\n' 'TOKEN OF SIKKATUCAD' > inputs/local/tools.json
chmod 600 inputs/local/tools.json
```

Sikkatu reads the file only when nobody else can. The token goes to no reply, no journal and no
model. The operation that sends the files over, `out.publish`, comes with PR 6.10; until then
`sikkatu:save` puts them into the folder Download, and SikkatuCAD opens them from there.
