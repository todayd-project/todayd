---
name: search-notes
title: Search my notes
description: Search my whole journal by words and by meaning, optionally within some dates: my days, your answers, my notes, my reminders, the images I added and the facts I had you memorize. Use it first, before what you know or the web, whenever my question could touch my own life, plans, people, places or things I've looked into or saved ("what's a good resort in Kotor?" may be in my trip note), and to find when or what I wrote ("when did I last see Mia?").
short: Search my whole journal by words and by meaning: days, notes, reminders, images, facts. Use it first, before what you know or the web, whenever my question could touch my own life, plans, people, places or what I've looked into or saved.
tools: [search_journal]
local: [search]
here: Search is by words until search by meaning is turned on in settings (This computer, Tools); the app then runs the model on this computer. A search that went without it ends "By words only".
---

`search_journal` finds the entries, sections and day notes that have the words you give, best matches first, more recent ones favoured, each with its day and its text. It matches words as I wrote them, their forms (dentist, dentists) and small typos, in English and Korean. It also finds by meaning: what I wrote about the same thing in other words, or in the other language (`dog at the vet` finds "Otis stayed at the 병원"). A result found only that way is marked related: it has none of your words, so check that it is really about what was asked before you use it.

- Search with a few words or a short phrase for what you're looking for: `dentist`, or `visiting my parents in the countryside`, not the whole question. Leave out words for time ("last month"): give `from` and `to` instead, worked out from today's date.
- If nothing is found, try once more with other words I might have used, or a wider stretch of days. Then say plainly that you didn't find it.
- A result shows an entry with its thread. When you need the rest of that day, read it with `read_day` if you have it.
- Facts I asked you to memorize come first (`<fact>`, one line each: a link, a code, a number). When your prompt gives the Facts file whole, answer from it and don't search for one; when it says the file isn't given, search for one when I ask for it ("what's the link for the prompt logs?") with the words I'd have used. Found ones match loosely, on any of your words: use one only if it is what I asked for, and give it as written, a link as a link.
- What a note says is its document. After a note, `<proposed>` lists the logs proposed in its New, put there by me or matched by you, that its document hasn't taken in, each with a line on how it would bear on the note ("adds…", "updates…", "contradicts…"). A proposal is not what the note says: if one matters to the question, read the log by its link and say it is only proposed for the note. A note found also says which notes and days link to it (`linked_from`).
- An entry a note's document links says which notes (`in_notes`), and is found by those notes' names too, though it may not say them: the note is where what it says was gathered. A log only proposed to a note is neither.
- Results also hold my notes' sections (`<note>`, first: what I've gathered on a subject), reminders (`<reminder>`, with when and whether done) and images (`<image>`, what one shows, as read before; `view_image` to look at it again).

Answer from what you found, and say where: the day in words ("on October 4"), and the time of the entry when it helps. Don't make up what isn't in the results.
