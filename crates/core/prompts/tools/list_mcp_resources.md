Lists the documents, called resources, that the user's MCP servers offer: files, database schemas, tickets and the like. Of each document it gives the URI, by which `{read}` reads it, and what the server says about it. A long list comes in pages; the answer then says how to get the next one.

## server

Only the documents of this server. Without it, those of all.

## cursor

The next page of one server, as the answer before gave it. Needs `server`.
