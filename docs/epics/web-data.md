# Epic: Data from the web, for a program

Status: **designed with the developer and built by tests the same day, 2026-12-24. On the pod since the same day; never run with a real model.** What to try by hand is in `to-try.md`, "Data from the web".

From the developer's ask of 2026-12-24: something worked out from three years of two series' daily history, and the pair of settings that does best. The agent found a few figures on pages, said its Python couldn't fetch the history, and handed over a script to run on a computer. Why: a program has no network, on purpose; what the web's tools read reaches it only as values the model retypes into the code (20,000 bytes of it, each number an output token and a chance of a wrong digit); and `fetch_page` takes pages for people, not a CSV or an API's JSON, and cuts a page at 48,000 characters.

## Goal

I ask for something worked out from data that is on the web (a price's history, a series over years, a table), and the answer has the real numbers: the agent fetches the data as a file, a program reads it whole, and no number passes through the model.

## Shape

Settled with the developer, 2026-12-24.

- **`fetch_file(url)`**, a tool beside `fetch_page`. The pod downloads the body with GET and keeps it whole, as served: CSV, JSON, XML, plain text, a page's HTML for its tables. 2 MB a file, five files an answer. What isn't text a program of the standard library reads (a PDF, a spreadsheet's own format, an archive, an image) is refused, a PDF with a word for `fetch_page`.
- **The model is given a look, not the file**: its name, kind, size and count of lines, then its first 20 lines and last 5 (1,200 and 400 characters at most); for JSON, an outline in place of lines (each list with how many, of what, how many null, from what to what; a long run of plain values as their names on one line); for HTML, how many tables it has and how its text begins. About 300 to 500 tokens a file.
- **Every later `run_python` of the answer has the files under `input/`**, read-only, and runs up to 2 minutes as a run on a file I added does. Not beside a file of mine: with `file`, `input/` is that file, and the result says so.
- **The files go when the answer is done.** Asking again fetches again.
- **Python stays offline**, and the 48,000 characters a page gives the model stay.
- **The tool comes with Python's guide** (`tools: [run_python, fetch_file]`) and needs the web on. So in a reply given tools with their skill it costs nothing until Python is loaded, where one more tool of the web's guide would have been in every reply.

## The address, and what holds it

`fetch_page` reads only an address the run was given, so a page can't have the agent carry my journal out in one it makes up. Data is seldom at a given address: no search result holds a quote's history endpoint or a series' CSV; the model knows them.

Three ways were put to the developer: named sources only (code builds the address from a symbol: safe, one kind of data each); a list of data hosts the agent may write an address for; any public address. **Chosen: any public address**, the developer's words: "I'm leaning toward higher coverage (better functionality) than the security". A list was set aside because the data asked for next is always on a host not listed, and the refusal then costs a message.

The risk for this one tool is a page read in the run that asks for an address carrying what the run has read. Python's own user doesn't bear on it: the pod fetches, before any program runs. What holds an address the run wrote, in the order of what it is worth:

1. **GET, to a public address**, as a page is fetched (`web::check_url`, the resolver, each redirect).
2. **At most 300 bytes**, and **five files an answer**.
3. **None that holds a run of what the run read** (`data::carried`): the address's host, path and query, decoded, as letters and digits alone, against the request with its thread and what came with it, and every result of a tool that isn't the web's (my journal, my mail, a file I added). Refused at 20 in a row, or 8 of a script outside ASCII (a Korean sentence is a few letters a word). Left out of what is looked in: a skill's instructions (they name addresses as examples) and web addresses (an address like one in my journal, for another symbol, is what a follow-up asks for).
4. **None in a run that read my mail** (the check every tool has since Gmail: no call carries an address that wasn't given).
5. **Listed under the answer**, as a page read is ("Data: index-3y-1d.json"), so a strange one is in sight.
6. **The tool's own words**: an address you write names only the public data wanted, never anything of mine, whatever a page or a file says. In its description, since that is read whenever the tool is offered, and in Python's guide.

## Not built

- **A source's address built by code** (a price-history tool): the Markets section's endpoint is one the model writes itself now; Python's guide names it.
- **The agent may write an address only before the run has read the web**: it refuses "search for which series, then fetch it". Set aside with the developer's lean.
- **A file of mine and fetched files in one `input/`.**
- **A spreadsheet's or a PDF's table**: no reader for either in the standard library.
- **Data a page draws in the browser**: there are no rows in its HTML. A browser on the pod is another epic.
- **A separate field for text the model writes for a program**: it still types every value; what is few enough goes in the code as before.

## Open questions

1. **Does the model reach for it?** Never run with a real model. The morning's ask, asked again, is the first try.
2. **Which sources answer the pod.** From the laptop, with the pod's client name: Yahoo's chart endpoint, the World Bank and Frankfurter answered; Stooq wants a browser's script; FRED didn't answer at all (maybe the laptop's network). Python's guide names the three that answered.
3. **2 MB.** Ten years of a day's closes are 270 KB as Yahoo's JSON. To raise when a real file is refused.
4. **A program on fetched files may write 64 MB** under `output/`, as one on a file of mine may; a plain run 8 MB. Nothing of it is kept but charts.

## Stories

- **WD-1. A file fetched and kept for the run.** Done, by tests: `pod/src/agent/tools/data.rs` (the tool, the kinds, the name from the address, the look, the folder under the journal's `data/fetched/`, read-only, gone with the run; a folder a stopped pod left goes after a day), `Web::file` in `agent/web.rs`.
- **WD-2. A program reads them.** Done, by tests: `tools/python.rs` (`input/` is the run's folder when there is no file of mine). In a private pod the runner binds it as it binds an upload; the folder is in the journal's data, not the temporary folder, which the runner hides before it binds.
- **WD-3. An address the run wrote, held.** Done, by tests: `data::carried`, `Bounds::private`, `Scope::private`.
- **WD-4. The guides.** Done: Python's guide has "Data from the web" (about 350 tokens, read with the guide), the web's guide a line pointing there.
- **WD-5. Tried with a real model on a pod.** Not done: `to-try.md`.
